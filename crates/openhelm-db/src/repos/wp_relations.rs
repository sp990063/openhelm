use crate::{DbError, LOCK_NS_WP_RELATIONS};
use chrono::{DateTime, Utc};
use openhelm_core::{CoreError, RelationDagGroup, RelationType};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WorkPackageRelationRow {
    pub id: i64,
    pub org_id: i64,
    pub from_id: i64,
    pub to_id: i64,
    pub relation_type: String,
    pub lag: Option<i32>,
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreateWorkPackageRelation {
    pub from_id: i64,
    pub to_id: i64,
    pub relation_type: String,
    pub lag: Option<i32>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, FromRow)]
struct WpPathRow {
    #[allow(dead_code)]
    id: i64,
    hierarchy_path: String,
}

#[derive(Debug, Clone, FromRow)]
struct EdgeRow {
    from_id: i64,
    to_id: i64,
    relation_type: String,
}

pub struct WorkPackageRelationRepo;

impl WorkPackageRelationRepo {
    pub async fn list_for_wp(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
    ) -> Result<Vec<WorkPackageRelationRow>, DbError> {
        let rows = sqlx::query_as::<_, WorkPackageRelationRow>(
            "SELECT id, org_id, from_id, to_id, relation_type, lag, description, created_at
             FROM work_package_relations
             WHERE org_id = $1 AND (from_id = $2 OR to_id = $2)
             ORDER BY id ASC",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        input: CreateWorkPackageRelation,
    ) -> Result<WorkPackageRelationRow, DbError> {
        let rel_type = RelationType::try_from(input.relation_type.as_str())?;
        rel_type.validate_lag(input.lag)?;

        if input.from_id == input.to_id {
            return Err(DbError::Core(CoreError::validation(
                "A work package cannot have a relation with itself",
            )));
        }

        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(LOCK_NS_WP_RELATIONS)
            .bind((org_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        let wp_rows = sqlx::query_as::<_, WpPathRow>(
            "SELECT id, hierarchy_path::text AS hierarchy_path
             FROM work_packages
             WHERE org_id = $1 AND id = ANY($2)",
        )
        .bind(org_id)
        .bind(&[input.from_id, input.to_id][..])
        .fetch_all(&mut *tx)
        .await?;
        if wp_rows.len() != 2 {
            return Err(DbError::NotFound("WorkPackage"));
        }

        // Exact duplicate check -> 409
        let dup_exists: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM work_package_relations
             WHERE org_id = $1 AND from_id = $2 AND to_id = $3 AND relation_type = $4",
        )
        .bind(org_id)
        .bind(input.from_id)
        .bind(input.to_id)
        .bind(rel_type.as_str())
        .fetch_optional(&mut *tx)
        .await?;
        if dup_exists.is_some() {
            return Err(DbError::Conflict("Relation already exists".into()));
        }

        // Inverse / symmetric conflict check -> 409
        if let Some(inv) = rel_type.inverse_conflict_type() {
            let inv_exists: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM work_package_relations
                 WHERE org_id = $1 AND from_id = $2 AND to_id = $3 AND relation_type = $4",
            )
            .bind(org_id)
            .bind(input.to_id)
            .bind(input.from_id)
            .bind(inv.as_str())
            .fetch_optional(&mut *tx)
            .await?;
            if inv_exists.is_some() {
                return Err(DbError::Conflict(format!(
                    "Conflicting inverse/symmetric relation ({}) already exists between #{} and #{}",
                    inv.as_str(),
                    input.to_id,
                    input.from_id
                )));
            }
        }

        // Ancestor/descendant check for precedes/follows
        if matches!(rel_type, RelationType::Precedes | RelationType::Follows) {
            let p1 = &wp_rows[0].hierarchy_path;
            let p2 = &wp_rows[1].hierarchy_path;
            let is_anc_desc: bool = sqlx::query_scalar(
                "SELECT ($1::text::ltree <@ $2::text::ltree) OR ($2::text::ltree <@ $1::text::ltree)",
            )
            .bind(p1)
            .bind(p2)
            .fetch_one(&mut *tx)
            .await?;
            if is_anc_desc {
                return Err(DbError::Core(CoreError::validation(
                    "Cannot create precedes/follows relation between ancestor and descendant work packages",
                )));
            }
        }

        // Directed DAG cycle check
        let group = rel_type.dag_group();
        if group != RelationDagGroup::None {
            let relevant_types: &[&str] = match group {
                RelationDagGroup::Dependency => &["blocks", "precedes", "follows"],
                RelationDagGroup::Containment => &["partof", "includes"],
                RelationDagGroup::Requirement => &["requires"],
                RelationDagGroup::None => &[],
            };

            let existing_edges = sqlx::query_as::<_, EdgeRow>(
                "SELECT from_id, to_id, relation_type
                 FROM work_package_relations
                 WHERE org_id = $1 AND relation_type = ANY($2)",
            )
            .bind(org_id)
            .bind(relevant_types)
            .fetch_all(&mut *tx)
            .await?;

            let mut adj: HashMap<i64, Vec<i64>> = HashMap::new();
            for e in existing_edges {
                let (u, v) = normalize_directed_edge(e.from_id, e.to_id, e.relation_type.as_str());
                adj.entry(u).or_default().push(v);
            }

            let (new_u, new_v) = normalize_directed_edge(input.from_id, input.to_id, rel_type.as_str());
            if has_path(&adj, new_v, new_u) {
                return Err(DbError::Core(CoreError::validation(format!(
                    "Adding {} relation between #{} and #{} would create a cycle",
                    rel_type.as_str(),
                    input.from_id,
                    input.to_id
                ))));
            }
        }

        let created = sqlx::query_as::<_, WorkPackageRelationRow>(
            "INSERT INTO work_package_relations (org_id, from_id, to_id, relation_type, lag, description)
             VALUES ($1, $2, $3, $4, $5, $6)
             RETURNING id, org_id, from_id, to_id, relation_type, lag, description, created_at",
        )
        .bind(org_id)
        .bind(input.from_id)
        .bind(input.to_id)
        .bind(rel_type.as_str())
        .bind(input.lag)
        .bind(input.description)
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(created)
    }

    pub async fn delete(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
        relation_id: i64,
    ) -> Result<(), DbError> {
        let res = sqlx::query(
            "DELETE FROM work_package_relations
             WHERE org_id = $1 AND id = $2 AND (from_id = $3 OR to_id = $3)",
        )
        .bind(org_id)
        .bind(relation_id)
        .bind(wp_id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("WorkPackageRelation"));
        }
        Ok(())
    }
}

fn normalize_directed_edge(from_id: i64, to_id: i64, rel_type: &str) -> (i64, i64) {
    match rel_type {
        "follows" | "includes" => (to_id, from_id),
        _ => (from_id, to_id),
    }
}

fn has_path(adj: &HashMap<i64, Vec<i64>>, start: i64, target: i64) -> bool {
    if start == target {
        return true;
    }
    let mut visited: HashSet<i64> = HashSet::new();
    let mut queue: VecDeque<i64> = VecDeque::new();
    visited.insert(start);
    queue.push_back(start);

    while let Some(curr) = queue.pop_front() {
        if let Some(neighbors) = adj.get(&curr) {
            for &next in neighbors {
                if next == target {
                    return true;
                }
                if visited.insert(next) {
                    queue.push_back(next);
                }
            }
        }
    }
    false
}
