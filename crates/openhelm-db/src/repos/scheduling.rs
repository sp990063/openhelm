use crate::{DbError, JournalChangeInput, JournalRepo, WorkingDaysRepo, LOCK_NS_WORK_PACKAGES};
use chrono::NaiveDate;
use openhelm_core::{solve_schedule_component, SchedEdge, SchedNode};
use serde_json::Value;
use sqlx::{FromRow, Postgres, Transaction};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, FromRow)]
struct ComponentWpRow {
    id: i64,
    parent_id: Option<i64>,
    start_date: Option<NaiveDate>,
    due_date: Option<NaiveDate>,
    duration: Option<i32>,
    schedule_manually: bool,
    ignore_non_working_days: bool,
    is_milestone: bool,
    status_is_readonly: bool,
    has_children: bool,
}

#[derive(Debug, Clone, FromRow)]
struct ComponentEdgeRow {
    from_id: i64,
    to_id: i64,
    relation_type: String,
    lag: Option<i32>,
}

pub struct RescheduleEngine;

impl RescheduleEngine {
    pub async fn recompute_auto_org_tx(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        actor_id: i64,
        trigger_cause: Value,
    ) -> Result<Vec<i64>, DbError> {
        let seed_ids: Vec<i64> = sqlx::query_scalar(
            "SELECT id
             FROM work_packages
             WHERE org_id = $1
               AND schedule_manually = FALSE
               AND ignore_non_working_days = FALSE
               AND (start_date IS NOT NULL OR due_date IS NOT NULL OR parent_id IS NOT NULL)
             ORDER BY id ASC",
        )
        .bind(org_id)
        .fetch_all(&mut **tx)
        .await?;

        if seed_ids.is_empty() {
            return Ok(Vec::new());
        }

        Self::recompute_from_seeds_tx(tx, org_id, actor_id, &seed_ids, trigger_cause).await
    }

    pub async fn recompute_from_seeds_tx(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        actor_id: i64,
        seed_wp_ids: &[i64],
        trigger_cause: Value,
    ) -> Result<Vec<i64>, DbError> {
        if seed_wp_ids.is_empty() {
            return Ok(Vec::new());
        }

        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(LOCK_NS_WORK_PACKAGES)
            .bind((org_id & 0x7FFF_FFFF) as i32)
            .execute(&mut **tx)
            .await?;

        let comp_ids: Vec<i64> = sqlx::query_scalar(
            "WITH RECURSIVE comp(id) AS (
                SELECT DISTINCT x FROM unnest($2::bigint[]) AS x
                UNION
                SELECT nxt.id
                FROM comp c
                CROSS JOIN LATERAL (
                    SELECT CASE
                        WHEN r.relation_type = 'precedes' THEN r.to_id
                        ELSE r.from_id
                    END AS id
                    FROM work_package_relations r
                    WHERE r.org_id = $1
                      AND (
                          (r.relation_type = 'precedes' AND r.from_id = c.id)
                          OR (r.relation_type = 'follows' AND r.to_id = c.id)
                      )
                    UNION ALL
                    SELECT wp.parent_id AS id
                    FROM work_packages wp
                    WHERE wp.org_id = $1 AND wp.id = c.id AND wp.parent_id IS NOT NULL
                    UNION ALL
                    SELECT wp.id AS id
                    FROM work_packages wp
                    WHERE wp.org_id = $1 AND wp.parent_id = c.id
                ) nxt
            )
            SELECT DISTINCT c.id
            FROM comp c
            INNER JOIN work_packages wp ON wp.org_id = $1 AND wp.id = c.id
            ORDER BY c.id ASC",
        )
        .bind(org_id)
        .bind(seed_wp_ids)
        .fetch_all(&mut **tx)
        .await?;

        if comp_ids.is_empty() {
            return Ok(Vec::new());
        }

        let comp_rows = sqlx::query_as::<_, ComponentWpRow>(
            "SELECT wp.id, wp.parent_id, wp.start_date, wp.due_date, wp.duration,
                    wp.schedule_manually, wp.ignore_non_working_days,
                    t.is_milestone,
                    s.is_readonly AS status_is_readonly,
                    EXISTS(
                        SELECT 1 FROM work_packages ch
                        WHERE ch.org_id = wp.org_id AND ch.parent_id = wp.id
                    ) AS has_children
             FROM work_packages wp
             INNER JOIN wp_types t ON t.org_id = wp.org_id AND t.id = wp.type_id
             INNER JOIN wp_statuses s ON s.org_id = wp.org_id AND s.id = wp.status_id
             WHERE wp.org_id = $1 AND wp.id = ANY($2)
             ORDER BY wp.id ASC
             FOR UPDATE OF wp",
        )
        .bind(org_id)
        .bind(&comp_ids)
        .fetch_all(&mut **tx)
        .await?;

        let rel_rows = sqlx::query_as::<_, ComponentEdgeRow>(
            "SELECT from_id, to_id, relation_type, lag
             FROM work_package_relations
             WHERE org_id = $1
               AND relation_type IN ('precedes', 'follows')
               AND (from_id = ANY($2) OR to_id = ANY($2))
             ORDER BY id ASC",
        )
        .bind(org_id)
        .bind(&comp_ids)
        .fetch_all(&mut **tx)
        .await?;

        let comp_set: HashSet<i64> = comp_ids.iter().copied().collect();
        let mut ext_pred_ids: Vec<i64> = Vec::new();
        let mut edges: Vec<SchedEdge> = Vec::with_capacity(rel_rows.len());

        for r in &rel_rows {
            let (pred_id, succ_id) = if r.relation_type == "follows" {
                (r.to_id, r.from_id)
            } else {
                (r.from_id, r.to_id)
            };
            if comp_set.contains(&succ_id) {
                if !comp_set.contains(&pred_id) {
                    ext_pred_ids.push(pred_id);
                }
                edges.push(SchedEdge {
                    predecessor_id: pred_id,
                    successor_id: succ_id,
                    lag: r.lag.unwrap_or(0),
                });
            }
        }
        ext_pred_ids.sort_unstable();
        ext_pred_ids.dedup();

        let ext_rows = if ext_pred_ids.is_empty() {
            Vec::new()
        } else {
            sqlx::query_as::<_, ComponentWpRow>(
                "SELECT wp.id, wp.parent_id, wp.start_date, wp.due_date, wp.duration,
                        TRUE AS schedule_manually,
                        wp.ignore_non_working_days,
                        t.is_milestone,
                        TRUE AS status_is_readonly,
                        FALSE AS has_children
                 FROM work_packages wp
                 INNER JOIN wp_types t ON t.org_id = wp.org_id AND t.id = wp.type_id
                 WHERE wp.org_id = $1 AND wp.id = ANY($2)
                 ORDER BY wp.id ASC",
            )
            .bind(org_id)
            .bind(&ext_pred_ids)
            .fetch_all(&mut **tx)
            .await?
        };

        let mut row_by_id: HashMap<i64, ComponentWpRow> = HashMap::new();
        let mut nodes: Vec<SchedNode> = Vec::with_capacity(comp_rows.len() + ext_rows.len());

        for r in comp_rows {
            nodes.push(SchedNode {
                id: r.id,
                parent_id: r.parent_id,
                start_date: r.start_date,
                due_date: r.due_date,
                duration: r.duration,
                schedule_manually: r.schedule_manually,
                ignore_non_working_days: r.ignore_non_working_days,
                is_milestone: r.is_milestone,
                status_is_readonly: r.status_is_readonly,
                has_children: r.has_children,
            });
            row_by_id.insert(r.id, r);
        }
        for r in ext_rows {
            nodes.push(SchedNode {
                id: r.id,
                parent_id: None,
                start_date: r.start_date,
                due_date: r.due_date,
                duration: r.duration,
                schedule_manually: true,
                ignore_non_working_days: r.ignore_non_working_days,
                is_milestone: r.is_milestone,
                status_is_readonly: true,
                has_children: false,
            });
        }

        let cal = WorkingDaysRepo::load_calendar_tx(tx, org_id).await?;
        let updates = solve_schedule_component(&nodes, &edges, &cal)?;

        let mut updated_ids = Vec::new();
        for u in updates {
            let Some(prev) = row_by_id.get(&u.id) else {
                continue;
            };
            let mut changes = Vec::new();
            if prev.start_date != u.start_date {
                changes.push(JournalChangeInput {
                    field_name: "start_date".to_string(),
                    old_value: Some(serde_json::json!(prev.start_date)),
                    new_value: Some(serde_json::json!(u.start_date)),
                });
            }
            if prev.due_date != u.due_date {
                changes.push(JournalChangeInput {
                    field_name: "due_date".to_string(),
                    old_value: Some(serde_json::json!(prev.due_date)),
                    new_value: Some(serde_json::json!(u.due_date)),
                });
            }
            if prev.duration != u.duration {
                changes.push(JournalChangeInput {
                    field_name: "duration".to_string(),
                    old_value: Some(serde_json::json!(prev.duration)),
                    new_value: Some(serde_json::json!(u.duration)),
                });
            }
            if changes.is_empty() {
                continue;
            }

            sqlx::query(
                "UPDATE work_packages
                 SET start_date = $3,
                     due_date = $4,
                     duration = $5,
                     lock_version = lock_version + 1,
                     updated_at = NOW()
                 WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(u.id)
            .bind(u.start_date)
            .bind(u.due_date)
            .bind(u.duration)
            .execute(&mut **tx)
            .await?;

            JournalRepo::append_wp_journal_tx(
                tx,
                org_id,
                u.id,
                actor_id,
                None,
                false,
                trigger_cause.clone(),
                &changes,
            )
            .await?;

            updated_ids.push(u.id);
        }

        Ok(updated_ids)
    }
}
