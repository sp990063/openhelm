use crate::{DbError, PageParams, PagedResult};
use chrono::{DateTime, Utc};
use openhelm_core::validate_pg_timestamptz;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct OrgMembershipRow {
    pub id: i64,
    pub org_id: i64,
    pub user_id: i64,
    pub supervisor_user_id: Option<i64>,
    pub department: Option<String>,
    pub job_title: Option<String>,
    pub employee_code: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct OrgMembershipViewRow {
    pub id: Option<i64>,
    pub org_id: i64,
    pub user_id: i64,
    pub login: String,
    pub firstname: String,
    pub lastname: String,
    pub mail: String,
    pub department: Option<String>,
    pub job_title: Option<String>,
    pub employee_code: Option<String>,
    pub supervisor_user_id: Option<i64>,
    pub supervisor_login: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default)]
pub struct OrgMembershipFilter {
    pub department: Option<String>,
    pub q: Option<String>,
}

#[derive(Debug, Clone)]
pub struct UpsertOrgMembership {
    pub user_id: i64,
    pub supervisor_user_id: Option<Option<i64>>,
    pub department: Option<Option<String>>,
    pub job_title: Option<Option<String>>,
    pub employee_code: Option<Option<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchOrgMembershipResult {
    pub total_rows: usize,
    pub created: usize,
    pub updated: usize,
}

pub fn detect_supervisor_cycle(
    edges: &HashMap<i64, Option<i64>>,
) -> Option<Vec<i64>> {
    // 0 = unvisited, 1 = visiting, 2 = visited
    let mut state: HashMap<i64, u8> = HashMap::new();
    let mut path: Vec<i64> = Vec::new();

    for &start in edges.keys() {
        if state.get(&start).copied().unwrap_or(0) != 0 {
            continue;
        }
        let mut curr = Some(start);
        path.clear();
        while let Some(node) = curr {
            let st = state.get(&node).copied().unwrap_or(0);
            if st == 2 {
                break;
            }
            if st == 1 {
                if let Some(pos) = path.iter().position(|&x| x == node) {
                    let mut cycle = path[pos..].to_vec();
                    cycle.push(node);
                    return Some(cycle);
                }
                return Some(vec![node, node]);
            }
            state.insert(node, 1);
            path.push(node);
            curr = edges.get(&node).copied().flatten();
        }
        for &n in &path {
            state.insert(n, 2);
        }
    }
    None
}

pub struct OrgMembershipRepo;

impl OrgMembershipRepo {
    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        filter: OrgMembershipFilter,
        page: PageParams,
    ) -> Result<PagedResult<OrgMembershipViewRow>, DbError> {
        let (page_num, page_size, offset) = page.normalized();
        let dept = filter.department.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let q = filter.q.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| format!("%{s}%"));

        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)
             FROM users u
             LEFT JOIN org_memberships om ON om.org_id = u.org_id AND om.user_id = u.id
             WHERE u.org_id = $1
               AND u.status <> 'deleted'
               AND ($2::text IS NULL OR om.department = $2)
               AND ($3::text IS NULL OR u.login ILIKE $3 OR u.mail ILIKE $3 OR u.firstname ILIKE $3 OR u.lastname ILIKE $3)",
        )
        .bind(org_id)
        .bind(dept)
        .bind(q.as_deref())
        .fetch_one(pool)
        .await?;

        let items = sqlx::query_as::<_, OrgMembershipViewRow>(
            "SELECT om.id, u.org_id, u.id AS user_id, u.login, u.firstname, u.lastname, u.mail,
                    om.department, om.job_title, om.employee_code, om.supervisor_user_id,
                    sup.login AS supervisor_login, om.updated_at
             FROM users u
             LEFT JOIN org_memberships om ON om.org_id = u.org_id AND om.user_id = u.id
             LEFT JOIN users sup ON sup.org_id = om.org_id AND sup.id = om.supervisor_user_id
             WHERE u.org_id = $1
               AND u.status <> 'deleted'
               AND ($2::text IS NULL OR om.department = $2)
               AND ($3::text IS NULL OR u.login ILIKE $3 OR u.mail ILIKE $3 OR u.firstname ILIKE $3 OR u.lastname ILIKE $3)
             ORDER BY u.id ASC
             LIMIT $4 OFFSET $5",
        )
        .bind(org_id)
        .bind(dept)
        .bind(q.as_deref())
        .bind(page_size)
        .bind(offset)
        .fetch_all(pool)
        .await?;

        Ok(PagedResult {
            items,
            total,
            page: page_num,
            page_size,
        })
    }

    pub async fn get_by_user_id(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
    ) -> Result<Option<OrgMembershipRow>, DbError> {
        let row = sqlx::query_as::<_, OrgMembershipRow>(
            "SELECT id, org_id, user_id, supervisor_user_id, department, job_title, employee_code, created_at, updated_at
             FROM org_memberships WHERE org_id = $1 AND user_id = $2",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn list_all_supervisor_edges(
        pool: &PgPool,
        org_id: i64,
    ) -> Result<Vec<(i64, Option<i64>)>, DbError> {
        let rows: Vec<(i64, Option<i64>)> = sqlx::query_as(
            "SELECT user_id, supervisor_user_id FROM org_memberships WHERE org_id = $1",
        )
        .bind(org_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn batch_upsert_tx(
        pool: &PgPool,
        org_id: i64,
        items: &[UpsertOrgMembership],
    ) -> Result<BatchOrgMembershipResult, DbError> {
        if items.is_empty() {
            return Ok(BatchOrgMembershipResult {
                total_rows: 0,
                created: 0,
                updated: 0,
            });
        }

        let mut referenced_ids: HashSet<i64> = HashSet::new();
        for item in items {
            referenced_ids.insert(item.user_id);
            if let Some(Some(sup_id)) = item.supervisor_user_id {
                if sup_id == item.user_id {
                    return Err(DbError::Validation(format!(
                        "User {} cannot supervise themselves",
                        item.user_id
                    )));
                }
                referenced_ids.insert(sup_id);
            }
        }
        let id_vec: Vec<i64> = referenced_ids.iter().copied().collect();
        let valid_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM users WHERE org_id = $1 AND id = ANY($2) AND status <> 'deleted'",
        )
        .bind(org_id)
        .bind(&id_vec)
        .fetch_one(pool)
        .await?;
        if valid_count != id_vec.len() as i64 {
            return Err(DbError::Validation(
                "One or more users or supervisors do not exist in this organization".into(),
            ));
        }

        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(crate::LOCK_NS_ORG_MEMBERSHIPS)
            .bind((org_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        let existing_rows = sqlx::query_as::<_, OrgMembershipRow>(
            "SELECT id, org_id, user_id, supervisor_user_id, department, job_title, employee_code, created_at, updated_at
             FROM org_memberships WHERE org_id = $1",
        )
        .bind(org_id)
        .fetch_all(&mut *tx)
        .await?;

        let mut existing_map: HashMap<i64, OrgMembershipRow> = existing_rows
            .into_iter()
            .map(|r| (r.user_id, r))
            .collect();

        let mut graph: HashMap<i64, Option<i64>> = existing_map
            .iter()
            .map(|(&uid, row)| (uid, row.supervisor_user_id))
            .collect();

        for item in items {
            let next_sup = match item.supervisor_user_id {
                Some(sup) => sup,
                None => existing_map
                    .get(&item.user_id)
                    .and_then(|r| r.supervisor_user_id),
            };
            graph.insert(item.user_id, next_sup);
        }

        if let Some(cycle) = detect_supervisor_cycle(&graph) {
            let cycle_str = cycle
                .iter()
                .map(|id| id.to_string())
                .collect::<Vec<_>>()
                .join(" -> ");
            return Err(DbError::Validation(format!(
                "Supervisor hierarchy cycle detected: {cycle_str}"
            )));
        }

        let mut created = 0usize;
        let mut updated = 0usize;

        for item in items {
            let existing = existing_map.get(&item.user_id).cloned();
            let supervisor_user_id = match item.supervisor_user_id {
                Some(v) => v,
                None => existing.as_ref().and_then(|r| r.supervisor_user_id),
            };
            let department = match &item.department {
                Some(v) => v.clone(),
                None => existing.as_ref().and_then(|r| r.department.clone()),
            };
            let job_title = match &item.job_title {
                Some(v) => v.clone(),
                None => existing.as_ref().and_then(|r| r.job_title.clone()),
            };
            let employee_code = match &item.employee_code {
                Some(v) => v.clone(),
                None => existing.as_ref().and_then(|r| r.employee_code.clone()),
            };

            let row = sqlx::query_as::<_, OrgMembershipRow>(
                "INSERT INTO org_memberships (org_id, user_id, supervisor_user_id, department, job_title, employee_code)
                 VALUES ($1, $2, $3, $4, $5, $6)
                 ON CONFLICT (org_id, user_id)
                 DO UPDATE SET supervisor_user_id = EXCLUDED.supervisor_user_id,
                               department = EXCLUDED.department,
                               job_title = EXCLUDED.job_title,
                               employee_code = EXCLUDED.employee_code,
                               updated_at = NOW()
                 RETURNING id, org_id, user_id, supervisor_user_id, department, job_title, employee_code, created_at, updated_at",
            )
            .bind(org_id)
            .bind(item.user_id)
            .bind(supervisor_user_id)
            .bind(department)
            .bind(job_title)
            .bind(employee_code)
            .fetch_one(&mut *tx)
            .await?;

            if existing_map.insert(item.user_id, row).is_none() {
                created += 1;
            } else {
                updated += 1;
            }
        }

        tx.commit().await?;
        Ok(BatchOrgMembershipResult {
            total_rows: items.len(),
            created,
            updated,
        })
    }
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct ApprovalDelegationViewRow {
    pub id: i64,
    pub org_id: i64,
    pub delegator_id: i64,
    pub delegator_login: String,
    pub delegate_id: i64,
    pub delegate_login: String,
    pub project_id: Option<i64>,
    pub valid_from: DateTime<Utc>,
    pub valid_until: DateTime<Utc>,
    pub reason: Option<String>,
    pub active: bool,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct ApprovalDelegationRow {
    pub id: i64,
    pub org_id: i64,
    pub delegator_id: i64,
    pub delegate_id: i64,
    pub project_id: Option<i64>,
    pub valid_from: DateTime<Utc>,
    pub valid_until: DateTime<Utc>,
    pub reason: Option<String>,
    pub active: bool,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreateApprovalDelegation {
    pub delegator_id: i64,
    pub delegate_id: i64,
    pub project_id: Option<i64>,
    pub valid_from: DateTime<Utc>,
    pub valid_until: DateTime<Utc>,
    pub reason: Option<String>,
    pub created_by: Option<i64>,
}

#[derive(Debug, Clone, FromRow)]
pub struct DelegationEdge {
    pub delegator_id: i64,
    pub delegate_id: i64,
    pub project_id: Option<i64>,
    pub valid_from: DateTime<Utc>,
    pub valid_until: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct DelegationVisitState {
    user_id: i64,
    project_id: Option<i64>,
    valid_from: DateTime<Utc>,
    valid_until: DateTime<Utc>,
}

fn project_scopes_intersect(a: Option<i64>, b: Option<i64>) -> Option<Option<i64>> {
    match (a, b) {
        (None, other) | (other, None) => Some(other),
        (Some(pa), Some(pb)) if pa == pb => Some(Some(pa)),
        (Some(_), Some(_)) => None,
    }
}

pub fn would_create_delegation_cycle(
    existing: &[DelegationEdge],
    new_edge: &DelegationEdge,
) -> bool {
    if new_edge.delegator_id == new_edge.delegate_id {
        return true;
    }
    let mut adj: HashMap<i64, Vec<&DelegationEdge>> = HashMap::new();
    for edge in existing {
        adj.entry(edge.delegator_id).or_default().push(edge);
    }

    let mut queue = VecDeque::new();
    let mut visited: HashSet<DelegationVisitState> = HashSet::new();
    let init_state = DelegationVisitState {
        user_id: new_edge.delegate_id,
        project_id: new_edge.project_id,
        valid_from: new_edge.valid_from,
        valid_until: new_edge.valid_until,
    };
    visited.insert(init_state);
    queue.push_back(init_state);

    while let Some(curr) = queue.pop_front() {
        let Some(edges) = adj.get(&curr.user_id) else {
            continue;
        };
        for edge in edges {
            let next_from = curr.valid_from.max(edge.valid_from);
            let next_until = curr.valid_until.min(edge.valid_until);
            if next_from > next_until {
                continue;
            }
            let Some(next_proj) = project_scopes_intersect(curr.project_id, edge.project_id) else {
                continue;
            };
            if edge.delegate_id == new_edge.delegator_id {
                return true;
            }
            let next_state = DelegationVisitState {
                user_id: edge.delegate_id,
                project_id: next_proj,
                valid_from: next_from,
                valid_until: next_until,
            };
            if visited.insert(next_state) {
                queue.push_back(next_state);
            }
        }
    }
    false
}

pub struct ApprovalDelegationRepo;

impl ApprovalDelegationRepo {
    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        delegator_id: Option<i64>,
        active_only: bool,
    ) -> Result<Vec<ApprovalDelegationViewRow>, DbError> {
        let rows = sqlx::query_as::<_, ApprovalDelegationViewRow>(
            "SELECT d.id, d.org_id, d.delegator_id, u1.login AS delegator_login,
                    d.delegate_id, u2.login AS delegate_login,
                    d.project_id, d.valid_from, d.valid_until, d.reason, d.active, d.created_by, d.created_at
             FROM approval_delegations d
             INNER JOIN users u1 ON u1.org_id = d.org_id AND u1.id = d.delegator_id
             INNER JOIN users u2 ON u2.org_id = d.org_id AND u2.id = d.delegate_id
             WHERE d.org_id = $1
               AND ($2::bigint IS NULL OR d.delegator_id = $2)
               AND ($3::boolean = FALSE OR (d.active = TRUE AND d.valid_until > NOW()))
             ORDER BY d.id DESC",
        )
        .bind(org_id)
        .bind(delegator_id)
        .bind(active_only)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        input: CreateApprovalDelegation,
    ) -> Result<ApprovalDelegationRow, DbError> {
        validate_pg_timestamptz(input.valid_from, "valid_from")?;
        validate_pg_timestamptz(input.valid_until, "valid_until")?;
        if input.delegator_id == input.delegate_id {
            return Err(DbError::Validation(
                "Delegator and delegate must be different users".into(),
            ));
        }
        if input.valid_until <= input.valid_from {
            return Err(DbError::Validation(
                "valid_until must be after valid_from".into(),
            ));
        }
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(crate::LOCK_NS_ORG_MEMBERSHIPS)
            .bind((org_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        let user_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM users WHERE org_id = $1 AND id = ANY($2)",
        )
        .bind(org_id)
        .bind(&[input.delegator_id, input.delegate_id][..])
        .fetch_one(&mut *tx)
        .await?;
        if user_count != 2 {
            return Err(DbError::Validation(
                "Delegator and delegate must belong to this organization".into(),
            ));
        }

        let existing_edges = sqlx::query_as::<_, DelegationEdge>(
            "SELECT delegator_id, delegate_id, project_id, valid_from, valid_until
             FROM approval_delegations
             WHERE org_id = $1
               AND active = TRUE
               AND valid_from <= $2
               AND valid_until >= $3
               AND ($4::bigint IS NULL OR project_id IS NULL OR project_id = $4)",
        )
        .bind(org_id)
        .bind(input.valid_until)
        .bind(input.valid_from)
        .bind(input.project_id)
        .fetch_all(&mut *tx)
        .await?;
        let candidate_edge = DelegationEdge {
            delegator_id: input.delegator_id,
            delegate_id: input.delegate_id,
            project_id: input.project_id,
            valid_from: input.valid_from,
            valid_until: input.valid_until,
        };
        if would_create_delegation_cycle(&existing_edges, &candidate_edge) {
            return Err(DbError::Validation(
                "Approval delegation cycle detected".into(),
            ));
        }

        let row = sqlx::query_as::<_, ApprovalDelegationRow>(
            "INSERT INTO approval_delegations (org_id, delegator_id, delegate_id, project_id, valid_from, valid_until, reason, created_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             RETURNING id, org_id, delegator_id, delegate_id, project_id, valid_from, valid_until, reason, active, created_by, created_at, updated_at",
        )
        .bind(org_id)
        .bind(input.delegator_id)
        .bind(input.delegate_id)
        .bind(input.project_id)
        .bind(input.valid_from)
        .bind(input.valid_until)
        .bind(input.reason)
        .bind(input.created_by)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(row)
    }

    pub async fn delete(pool: &PgPool, org_id: i64, delegation_id: i64) -> Result<(), DbError> {
        let res = sqlx::query(
            "DELETE FROM approval_delegations WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(delegation_id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("ApprovalDelegation"));
        }
        Ok(())
    }

    pub async fn find_active_for_project<'e, E: sqlx::PgExecutor<'e>>(
        exec: E,
        org_id: i64,
        project_id: i64,
        now: DateTime<Utc>,
    ) -> Result<Vec<ApprovalDelegationRow>, DbError> {
        let rows = sqlx::query_as::<_, ApprovalDelegationRow>(
            "SELECT id, org_id, delegator_id, delegate_id, project_id,
                    valid_from, valid_until, reason, active, created_by, created_at, updated_at
             FROM approval_delegations
             WHERE org_id = $1
               AND active = TRUE
               AND valid_from <= $2
               AND valid_until >= $2
               AND (project_id IS NULL OR project_id = $3)
             ORDER BY id ASC",
        )
        .bind(org_id)
        .bind(now)
        .bind(project_id)
        .fetch_all(exec)
        .await?;
        Ok(rows)
    }
}
