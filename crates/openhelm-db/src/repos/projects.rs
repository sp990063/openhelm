use crate::DbError;
use chrono::{DateTime, NaiveDate, Utc};
use openhelm_core::{
    validate_enabled_modules, validate_pg_date, Permission, PermissionSet, ProjectStatusCode,
    VersionSharing, VersionStatus,
};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgExecutor, PgPool};
use std::collections::HashMap;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct ProjectRow {
    pub id: i64,
    pub org_id: i64,
    pub identifier: String,
    pub name: String,
    pub description: Option<String>,
    pub public: bool,
    pub active: bool,
    pub parent_id: Option<i64>,
    pub path: String,
    pub status_code: Option<String>,
    pub status_explanation: Option<String>,
    pub enabled_modules: Vec<String>,
    pub custom_data: serde_json::Value,
    pub settings: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub struct ProjectListFilter {
    pub parent_id: Option<i64>,
    pub ancestor_id: Option<i64>,
    pub active: Option<bool>,
    pub q: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CreateProject {
    pub identifier: String,
    pub name: String,
    pub description: Option<String>,
    pub public: bool,
    pub active: bool,
    pub parent_id: Option<i64>,
    pub status_code: Option<String>,
    pub status_explanation: Option<String>,
    pub enabled_modules: Option<Vec<String>>,
    pub custom_data: serde_json::Value,
    pub settings: serde_json::Value,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateProject {
    pub identifier: Option<String>,
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub public: Option<bool>,
    pub active: Option<bool>,
    pub parent_id: Option<Option<i64>>,
    pub status_code: Option<Option<String>>,
    pub status_explanation: Option<Option<String>>,
    pub enabled_modules: Option<Vec<String>>,
    pub custom_data: Option<serde_json::Value>,
    pub settings: Option<serde_json::Value>,
}

const DEFAULT_MODULES: &[&str] = &[
    "work_package_tracking",
    "gantt",
    "boards",
    "backlogs",
    "calendar",
    "team_planner",
    "wiki",
    "time_and_costs",
];

fn validate_identifier(identifier: &str) -> Result<String, DbError> {
    let trimmed = identifier.trim().to_lowercase();
    if trimmed.is_empty() || trimmed.len() > 100 {
        return Err(DbError::Validation(
            "Project identifier must be 1..=100 characters".into(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(DbError::Validation(
            "Project identifier may only contain lowercase letters, digits, '-' or '_'".into(),
        ));
    }
    if trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Err(DbError::Validation(
            "Project identifier cannot be purely numeric".into(),
        ));
    }
    Ok(trimmed)
}

fn validate_status_code(status_code: Option<&str>) -> Result<Option<String>, DbError> {
    match status_code.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => {
            let parsed = ProjectStatusCode::try_from(s)
                .map_err(|e| DbError::Validation(e.to_string()))?;
            Ok(Some(parsed.as_str().to_string()))
        }
    }
}

pub struct ProjectRepo;

impl ProjectRepo {
    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
    ) -> Result<Option<ProjectRow>, DbError> {
        let row = sqlx::query_as::<_, ProjectRow>(
            "SELECT id, org_id, identifier, name, description, public, active, parent_id,
                    path::text AS path, status_code, status_explanation, enabled_modules,
                    custom_data, settings, created_at, updated_at
             FROM projects
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn get_by_id_or_identifier(
        pool: &PgPool,
        org_id: i64,
        id_or_identifier: &str,
    ) -> Result<Option<ProjectRow>, DbError> {
        let trimmed = id_or_identifier.trim();
        if let Ok(numeric_id) = trimmed.parse::<i64>() {
            return Self::get_by_id(pool, org_id, numeric_id).await;
        }
        let row = sqlx::query_as::<_, ProjectRow>(
            "SELECT id, org_id, identifier, name, description, public, active, parent_id,
                    path::text AS path, status_code, status_explanation, enabled_modules,
                    custom_data, settings, created_at, updated_at
             FROM projects
             WHERE org_id = $1 AND LOWER(identifier) = LOWER($2)",
        )
        .bind(org_id)
        .bind(trimmed)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        user_id: Option<i64>,
        is_admin: bool,
        filter: ProjectListFilter,
    ) -> Result<Vec<ProjectRow>, DbError> {
        let ancestor_path: Option<String> = if let Some(anc_id) = filter.ancestor_id {
            let anc = Self::get_by_id(pool, org_id, anc_id)
                .await?
                .ok_or(DbError::NotFound("Project"))?;
            Some(anc.path)
        } else {
            None
        };

        let q_pat = filter
            .q
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{s}%"));

        let rows = if is_admin || user_id.is_none() {
            sqlx::query_as::<_, ProjectRow>(
                "SELECT id, org_id, identifier, name, description, public, active, parent_id,
                        path::text AS path, status_code, status_explanation, enabled_modules,
                        custom_data, settings, created_at, updated_at
                 FROM projects
                 WHERE org_id = $1
                   AND ($2::bigint IS NULL OR parent_id = $2)
                   AND ($3::text IS NULL OR path <@ $3::text::ltree)
                   AND ($4::boolean IS NULL OR active = $4)
                   AND ($5::text IS NULL OR name ILIKE $5 OR identifier ILIKE $5)
                 ORDER BY string_to_array(path::text, '.')::bigint[] ASC",
            )
            .bind(org_id)
            .bind(filter.parent_id)
            .bind(ancestor_path.as_deref())
            .bind(filter.active)
            .bind(q_pat.as_deref())
            .fetch_all(pool)
            .await?
        } else {
            let uid = user_id.unwrap_or_default();
            sqlx::query_as::<_, ProjectRow>(
                "SELECT p.id, p.org_id, p.identifier, p.name, p.description, p.public, p.active, p.parent_id,
                        p.path::text AS path, p.status_code, p.status_explanation, p.enabled_modules,
                        p.custom_data, p.settings, p.created_at, p.updated_at
                 FROM projects p
                 WHERE p.org_id = $1
                   AND ($2::bigint IS NULL OR p.parent_id = $2)
                   AND ($3::text IS NULL OR p.path <@ $3::text::ltree)
                   AND ($4::boolean IS NULL OR p.active = $4)
                   AND ($5::text IS NULL OR p.name ILIKE $5 OR p.identifier ILIKE $5)
                   AND (
                       EXISTS (
                           SELECT 1
                           FROM project_memberships pm
                           INNER JOIN project_member_roles pmr
                               ON pmr.org_id = pm.org_id AND pmr.project_membership_id = pm.id
                           INNER JOIN role_permissions rp
                               ON rp.org_id = pmr.org_id AND rp.role_id = pmr.role_id
                           WHERE pm.org_id = p.org_id
                             AND pm.project_id = p.id
                             AND pm.entity_type IS NULL
                             AND rp.permission = 'view_project'
                             AND (
                                 pm.user_id = $6
                                 OR pm.group_id IN (
                                     SELECT gm.group_id FROM group_members gm
                                     WHERE gm.org_id = p.org_id AND gm.user_id = $6
                                 )
                             )
                       )
                       OR (
                           p.public = TRUE
                           AND NOT EXISTS (
                               SELECT 1 FROM project_memberships pm
                               WHERE pm.org_id = p.org_id
                                 AND pm.project_id = p.id
                                 AND pm.entity_type IS NULL
                                 AND (
                                     pm.user_id = $6
                                     OR pm.group_id IN (
                                         SELECT gm.group_id FROM group_members gm
                                         WHERE gm.org_id = p.org_id AND gm.user_id = $6
                                     )
                                 )
                           )
                           AND EXISTS (
                               SELECT 1
                               FROM roles r
                               INNER JOIN role_permissions rp
                                   ON rp.org_id = r.org_id AND rp.role_id = r.id
                               WHERE r.org_id = p.org_id
                                 AND r.builtin = 1
                                 AND rp.permission = 'view_project'
                           )
                       )
                   )
                 ORDER BY string_to_array(p.path::text, '.')::bigint[] ASC",
            )
            .bind(org_id)
            .bind(filter.parent_id)
            .bind(ancestor_path.as_deref())
            .bind(filter.active)
            .bind(q_pat.as_deref())
            .bind(uid)
            .fetch_all(pool)
            .await?
        };
        Ok(rows)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        input: CreateProject,
    ) -> Result<ProjectRow, DbError> {
        let identifier = validate_identifier(&input.identifier)?;
        let name = input.name.trim();
        if name.is_empty() {
            return Err(DbError::Validation("Project name cannot be empty".into()));
        }
        let status_code = validate_status_code(input.status_code.as_deref())?;
        let modules = match input.enabled_modules {
            Some(m) => validate_enabled_modules(&m).map_err(|e| DbError::Validation(e.to_string()))?,
            None => DEFAULT_MODULES.iter().map(|s| (*s).to_string()).collect(),
        };

        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(crate::LOCK_NS_PROJECTS)
            .bind((org_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        let parent_path: Option<String> = if let Some(pid) = input.parent_id {
            let p: Option<String> = sqlx::query_scalar(
                "SELECT path::text FROM projects WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(pid)
            .fetch_optional(&mut *tx)
            .await?;
            Some(p.ok_or(DbError::Validation(
                "parent_id does not exist in this organization".into(),
            ))?)
        } else {
            None
        };

        let next_id: i64 = sqlx::query_scalar(
            "SELECT nextval(pg_get_serial_sequence('projects', 'id'))",
        )
        .fetch_one(&mut *tx)
        .await?;

        let path = match parent_path {
            Some(pp) => format!("{pp}.{next_id}"),
            None => next_id.to_string(),
        };

        let row = sqlx::query_as::<_, ProjectRow>(
            "INSERT INTO projects (
                id, org_id, identifier, name, description, public, active,
                parent_id, path, status_code, status_explanation, enabled_modules,
                custom_data, settings
             )
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9::text::ltree, $10, $11, $12, $13, $14)
             RETURNING id, org_id, identifier, name, description, public, active, parent_id,
                       path::text AS path, status_code, status_explanation, enabled_modules,
                       custom_data, settings, created_at, updated_at",
        )
        .bind(next_id)
        .bind(org_id)
        .bind(identifier)
        .bind(name)
        .bind(input.description)
        .bind(input.public)
        .bind(input.active)
        .bind(input.parent_id)
        .bind(&path)
        .bind(status_code)
        .bind(input.status_explanation)
        .bind(&modules)
        .bind(input.custom_data)
        .bind(input.settings)
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(row)
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        input: UpdateProject,
    ) -> Result<ProjectRow, DbError> {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(crate::LOCK_NS_PROJECTS)
            .bind((org_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        let existing = sqlx::query_as::<_, ProjectRow>(
            "SELECT id, org_id, identifier, name, description, public, active, parent_id,
                    path::text AS path, status_code, status_explanation, enabled_modules,
                    custom_data, settings, created_at, updated_at
             FROM projects WHERE org_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DbError::NotFound("Project"))?;

        let identifier = match input.identifier {
            Some(ident) => validate_identifier(&ident)?,
            None => existing.identifier,
        };
        let name = match input.name {
            Some(n) => {
                let t = n.trim();
                if t.is_empty() {
                    return Err(DbError::Validation("Project name cannot be empty".into()));
                }
                t.to_string()
            }
            None => existing.name,
        };
        let status_code = match input.status_code {
            Some(sc) => validate_status_code(sc.as_deref())?,
            None => existing.status_code,
        };
        let enabled_modules = match input.enabled_modules {
            Some(m) => validate_enabled_modules(&m).map_err(|e| DbError::Validation(e.to_string()))?,
            None => existing.enabled_modules,
        };

        let mut new_parent_id = existing.parent_id;
        if let Some(requested_parent) = input.parent_id {
            if requested_parent != existing.parent_id {
                if requested_parent == Some(project_id) {
                    return Err(DbError::Validation(
                        "Project cannot be its own parent".into(),
                    ));
                }
                let old_path = existing.path.clone();
                match requested_parent {
                    Some(pid) => {
                        let parent_path: Option<String> = sqlx::query_scalar(
                            "SELECT path::text FROM projects WHERE org_id = $1 AND id = $2",
                        )
                        .bind(org_id)
                        .bind(pid)
                        .fetch_optional(&mut *tx)
                        .await?;
                        let parent_path = parent_path.ok_or(DbError::Validation(
                            "Target parent project does not exist in this organization".into(),
                        ))?;

                        let is_cycle: bool = sqlx::query_scalar(
                            "SELECT $1::text::ltree <@ $2::text::ltree",
                        )
                        .bind(&parent_path)
                        .bind(&old_path)
                        .fetch_one(&mut *tx)
                        .await?;
                        if is_cycle {
                            return Err(DbError::Validation(
                                "Project hierarchy cycle detected".into(),
                            ));
                        }

                        sqlx::query(
                            "UPDATE projects
                             SET path = $2::text::ltree || subpath(path, nlevel($3::text::ltree) - 1),
                                 updated_at = NOW()
                             WHERE org_id = $1 AND path <@ $3::text::ltree",
                        )
                        .bind(org_id)
                        .bind(&parent_path)
                        .bind(&old_path)
                        .execute(&mut *tx)
                        .await?;
                    }
                    None => {
                        sqlx::query(
                            "UPDATE projects
                             SET path = subpath(path, nlevel($2::text::ltree) - 1),
                                 updated_at = NOW()
                             WHERE org_id = $1 AND path <@ $2::text::ltree",
                        )
                        .bind(org_id)
                        .bind(&old_path)
                        .execute(&mut *tx)
                        .await?;
                    }
                }
                new_parent_id = requested_parent;
            }
        }

        let updated = sqlx::query_as::<_, ProjectRow>(
            "UPDATE projects
             SET identifier = $3,
                 name = $4,
                 description = $5,
                 public = $6,
                 active = $7,
                 parent_id = $8,
                 status_code = $9,
                 status_explanation = $10,
                 enabled_modules = $11,
                 custom_data = $12,
                 settings = $13,
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, identifier, name, description, public, active, parent_id,
                       path::text AS path, status_code, status_explanation, enabled_modules,
                       custom_data, settings, created_at, updated_at",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(identifier)
        .bind(name)
        .bind(input.description.unwrap_or(existing.description))
        .bind(input.public.unwrap_or(existing.public))
        .bind(input.active.unwrap_or(existing.active))
        .bind(new_parent_id)
        .bind(status_code)
        .bind(input.status_explanation.unwrap_or(existing.status_explanation))
        .bind(&enabled_modules)
        .bind(input.custom_data.unwrap_or(existing.custom_data))
        .bind(input.settings.unwrap_or(existing.settings))
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(updated)
    }

    pub async fn update_modules(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        modules: &[String],
    ) -> Result<ProjectRow, DbError> {
        let validated =
            validate_enabled_modules(modules).map_err(|e| DbError::Validation(e.to_string()))?;
        let row = sqlx::query_as::<_, ProjectRow>(
            "UPDATE projects
             SET enabled_modules = $3, updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, identifier, name, description, public, active, parent_id,
                       path::text AS path, status_code, status_explanation, enabled_modules,
                       custom_data, settings, created_at, updated_at",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(&validated)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("Project"))?;
        Ok(row)
    }

    pub async fn delete(pool: &PgPool, org_id: i64, project_id: i64) -> Result<(), DbError> {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(crate::LOCK_NS_PROJECTS)
            .bind((org_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        let existing = sqlx::query_as::<_, ProjectRow>(
            "SELECT id, org_id, identifier, name, description, public, active, parent_id,
                    path::text AS path, status_code, status_explanation, enabled_modules,
                    custom_data, settings, created_at, updated_at
             FROM projects WHERE org_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DbError::NotFound("Project"))?;

        let parent_path: Option<String> = if let Some(pid) = existing.parent_id {
            sqlx::query_scalar("SELECT path::text FROM projects WHERE org_id = $1 AND id = $2")
                .bind(org_id)
                .bind(pid)
                .fetch_optional(&mut *tx)
                .await?
        } else {
            None
        };

        // Promote direct children and strip the deleted node label from descendant subtrees
        sqlx::query(
            "UPDATE projects SET parent_id = $3, updated_at = NOW() WHERE org_id = $1 AND parent_id = $2",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(existing.parent_id)
        .execute(&mut *tx)
        .await?;

        if let Some(pp) = parent_path {
            sqlx::query(
                "UPDATE projects
                 SET path = $3::text::ltree || subpath(path, nlevel($2::text::ltree)),
                     updated_at = NOW()
                 WHERE org_id = $1 AND path <@ $2::text::ltree AND id <> $4",
            )
            .bind(org_id)
            .bind(&existing.path)
            .bind(&pp)
            .bind(project_id)
            .execute(&mut *tx)
            .await?;
        } else {
            sqlx::query(
                "UPDATE projects
                 SET path = subpath(path, nlevel($2::text::ltree)),
                     updated_at = NOW()
                 WHERE org_id = $1 AND path <@ $2::text::ltree AND id <> $3",
            )
            .bind(org_id)
            .bind(&existing.path)
            .bind(project_id)
            .execute(&mut *tx)
            .await?;
        }

        sqlx::query("DELETE FROM projects WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(project_id)
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;
        Ok(())
    }
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct ProjectMembershipRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: Option<i64>,
    pub user_id: Option<i64>,
    pub group_id: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectMembershipRoleSummary {
    pub role_id: i64,
    pub role_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectMembershipView {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub user_id: Option<i64>,
    pub user_login: Option<String>,
    pub user_name: Option<String>,
    pub group_id: Option<i64>,
    pub group_name: Option<String>,
    pub roles: Vec<ProjectMembershipRoleSummary>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
struct MembershipFlatRow {
    id: i64,
    org_id: i64,
    project_id: i64,
    user_id: Option<i64>,
    user_login: Option<String>,
    user_firstname: Option<String>,
    user_lastname: Option<String>,
    group_id: Option<i64>,
    group_name: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
struct MembershipRoleJoinRow {
    project_membership_id: i64,
    role_id: i64,
    role_name: String,
}

pub struct ProjectMembershipRepo;

impl ProjectMembershipRepo {
    pub async fn list_for_project(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
    ) -> Result<Vec<ProjectMembershipView>, DbError> {
        let rows = sqlx::query_as::<_, MembershipFlatRow>(
            "SELECT pm.id, pm.org_id, pm.project_id,
                    pm.user_id, u.login AS user_login, u.firstname AS user_firstname, u.lastname AS user_lastname,
                    pm.group_id, g.name AS group_name,
                    pm.created_at, pm.updated_at
             FROM project_memberships pm
             LEFT JOIN users u ON u.org_id = pm.org_id AND u.id = pm.user_id
             LEFT JOIN groups g ON g.org_id = pm.org_id AND g.id = pm.group_id
             WHERE pm.org_id = $1 AND pm.project_id = $2 AND pm.entity_type IS NULL
             ORDER BY pm.id ASC",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_all(pool)
        .await?;

        let role_rows = sqlx::query_as::<_, MembershipRoleJoinRow>(
            "SELECT pmr.project_membership_id, pmr.role_id, r.name AS role_name
             FROM project_member_roles pmr
             INNER JOIN project_memberships pm ON pm.org_id = pmr.org_id AND pm.id = pmr.project_membership_id
             INNER JOIN roles r ON r.org_id = pmr.org_id AND r.id = pmr.role_id
             WHERE pm.org_id = $1 AND pm.project_id = $2 AND pm.entity_type IS NULL
             ORDER BY r.position ASC, r.id ASC",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_all(pool)
        .await?;

        let mut role_map: HashMap<i64, Vec<ProjectMembershipRoleSummary>> = HashMap::new();
        for rr in role_rows {
            role_map
                .entry(rr.project_membership_id)
                .or_default()
                .push(ProjectMembershipRoleSummary {
                    role_id: rr.role_id,
                    role_name: rr.role_name,
                });
        }

        Ok(rows
            .into_iter()
            .map(|r| {
                let user_name = match (r.user_firstname, r.user_lastname) {
                    (Some(f), Some(l)) => Some(format!("{f} {l}").trim().to_string()),
                    _ => None,
                };
                let roles = role_map.remove(&r.id).unwrap_or_default();
                ProjectMembershipView {
                    id: r.id,
                    org_id: r.org_id,
                    project_id: r.project_id,
                    user_id: r.user_id,
                    user_login: r.user_login,
                    user_name,
                    group_id: r.group_id,
                    group_name: r.group_name,
                    roles,
                    created_at: r.created_at,
                    updated_at: r.updated_at,
                }
            })
            .collect())
    }

    pub async fn get_view_by_id(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        membership_id: i64,
    ) -> Result<Option<ProjectMembershipView>, DbError> {
        let all = Self::list_for_project(pool, org_id, project_id).await?;
        Ok(all.into_iter().find(|m| m.id == membership_id))
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        user_id: Option<i64>,
        group_id: Option<i64>,
        role_ids: &[i64],
    ) -> Result<ProjectMembershipView, DbError> {
        if user_id.is_some() == group_id.is_some() {
            return Err(DbError::Validation(
                "Exactly one of user_id or group_id must be specified".into(),
            ));
        }
        if role_ids.is_empty() {
            return Err(DbError::Validation(
                "At least one role_id must be specified".into(),
            ));
        }

        let mut dedup_roles = role_ids.to_vec();
        dedup_roles.sort_unstable();
        dedup_roles.dedup();

        let valid_roles: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM roles WHERE org_id = $1 AND id = ANY($2)",
        )
        .bind(org_id)
        .bind(&dedup_roles)
        .fetch_one(pool)
        .await?;
        if valid_roles != dedup_roles.len() as i64 {
            return Err(DbError::Validation(
                "One or more role_ids do not exist in this organization".into(),
            ));
        }

        if let Some(uid) = user_id {
            let exists: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM users WHERE org_id = $1 AND id = $2 AND status <> 'deleted'",
            )
            .bind(org_id)
            .bind(uid)
            .fetch_optional(pool)
            .await?;
            if exists.is_none() {
                return Err(DbError::Validation(
                    "user_id does not exist in this organization".into(),
                ));
            }
        }
        if let Some(gid) = group_id {
            let exists: Option<i64> =
                sqlx::query_scalar("SELECT id FROM groups WHERE org_id = $1 AND id = $2")
                    .bind(org_id)
                    .bind(gid)
                    .fetch_optional(pool)
                    .await?;
            if exists.is_none() {
                return Err(DbError::Validation(
                    "group_id does not exist in this organization".into(),
                ));
            }
        }

        let mut tx = pool.begin().await?;
        let membership = sqlx::query_as::<_, ProjectMembershipRow>(
            "INSERT INTO project_memberships (org_id, project_id, user_id, group_id)
             VALUES ($1, $2, $3, $4)
             RETURNING id, org_id, project_id, user_id, group_id, created_at, updated_at",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(user_id)
        .bind(group_id)
        .fetch_one(&mut *tx)
        .await?;

        for rid in &dedup_roles {
            sqlx::query(
                "INSERT INTO project_member_roles (org_id, project_membership_id, role_id)
                 VALUES ($1, $2, $3)",
            )
            .bind(org_id)
            .bind(membership.id)
            .bind(rid)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;

        Self::get_view_by_id(pool, org_id, project_id, membership.id)
            .await?
            .ok_or(DbError::NotFound("ProjectMembership"))
    }

    pub async fn update_roles(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        membership_id: i64,
        role_ids: &[i64],
    ) -> Result<ProjectMembershipView, DbError> {
        if role_ids.is_empty() {
            return Err(DbError::Validation(
                "At least one role_id must be specified".into(),
            ));
        }
        let mut dedup_roles = role_ids.to_vec();
        dedup_roles.sort_unstable();
        dedup_roles.dedup();

        let valid_roles: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM roles WHERE org_id = $1 AND id = ANY($2)",
        )
        .bind(org_id)
        .bind(&dedup_roles)
        .fetch_one(pool)
        .await?;
        if valid_roles != dedup_roles.len() as i64 {
            return Err(DbError::Validation(
                "One or more role_ids do not exist in this organization".into(),
            ));
        }

        let mut tx = pool.begin().await?;
        let exists: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM project_memberships
             WHERE org_id = $1 AND project_id = $2 AND id = $3 AND entity_type IS NULL
             FOR UPDATE",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(membership_id)
        .fetch_optional(&mut *tx)
        .await?;
        if exists.is_none() {
            return Err(DbError::NotFound("ProjectMembership"));
        }

        sqlx::query(
            "DELETE FROM project_member_roles WHERE org_id = $1 AND project_membership_id = $2",
        )
        .bind(org_id)
        .bind(membership_id)
        .execute(&mut *tx)
        .await?;

        for rid in &dedup_roles {
            sqlx::query(
                "INSERT INTO project_member_roles (org_id, project_membership_id, role_id)
                 VALUES ($1, $2, $3)",
            )
            .bind(org_id)
            .bind(membership_id)
            .bind(rid)
            .execute(&mut *tx)
            .await?;
        }

        sqlx::query(
            "UPDATE project_memberships SET updated_at = NOW() WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(membership_id)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Self::get_view_by_id(pool, org_id, project_id, membership_id)
            .await?
            .ok_or(DbError::NotFound("ProjectMembership"))
    }

    pub async fn delete(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        membership_id: i64,
    ) -> Result<(), DbError> {
        let res = sqlx::query(
            "DELETE FROM project_memberships
             WHERE org_id = $1 AND project_id = $2 AND id = $3 AND entity_type IS NULL",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(membership_id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("ProjectMembership"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct AssignableUserRow {
    pub id: i64,
    pub login: String,
    pub firstname: String,
    pub lastname: String,
    pub name: String,
}

pub struct ProjectRbacRepo;

impl ProjectRbacRepo {
    pub async fn effective_role_ids<'e, E: PgExecutor<'e>>(
        exec: E,
        org_id: i64,
        project_id: i64,
        _project_public: bool,
        user_id: i64,
    ) -> Result<Vec<i64>, DbError> {
        let direct_roles: Vec<i64> = sqlx::query_scalar(
            "SELECT DISTINCT pmr.role_id
             FROM project_memberships pm
             INNER JOIN project_member_roles pmr
                 ON pmr.org_id = pm.org_id AND pmr.project_membership_id = pm.id
             WHERE pm.org_id = $1
               AND pm.project_id = $2
               AND pm.entity_type IS NULL
               AND (
                   pm.user_id = $3
                   OR pm.group_id IN (
                       SELECT gm.group_id FROM group_members gm
                       WHERE gm.org_id = $1 AND gm.user_id = $3
                   )
               )
             ORDER BY pmr.role_id ASC",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(user_id)
        .fetch_all(exec)
        .await?;

        Ok(direct_roles)
    }

    pub async fn effective_role_ids_with_public_fallback(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        project_public: bool,
        user_id: i64,
    ) -> Result<Vec<i64>, DbError> {
        let mut conn = pool.acquire().await?;
        Self::effective_role_ids_with_public_fallback_conn(
            &mut conn,
            org_id,
            project_id,
            project_public,
            user_id,
        )
        .await
    }

    pub async fn effective_role_ids_with_public_fallback_conn(
        conn: &mut sqlx::PgConnection,
        org_id: i64,
        project_id: i64,
        project_public: bool,
        user_id: i64,
    ) -> Result<Vec<i64>, DbError> {
        let direct = Self::effective_role_ids(&mut *conn, org_id, project_id, project_public, user_id).await?;
        if !direct.is_empty() || !project_public {
            return Ok(direct);
        }
        let non_member: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM roles WHERE org_id = $1 AND builtin = 1 ORDER BY id ASC",
        )
        .bind(org_id)
        .fetch_all(&mut *conn)
        .await?;
        Ok(non_member)
    }

    pub async fn effective_permissions(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        project_public: bool,
        user_id: i64,
    ) -> Result<PermissionSet, DbError> {
        let mut conn = pool.acquire().await?;
        Self::effective_permissions_conn(&mut conn, org_id, project_id, project_public, user_id).await
    }

    pub async fn effective_permissions_conn(
        conn: &mut sqlx::PgConnection,
        org_id: i64,
        project_id: i64,
        project_public: bool,
        user_id: i64,
    ) -> Result<PermissionSet, DbError> {
        let role_ids = Self::effective_role_ids_with_public_fallback_conn(
            &mut *conn,
            org_id,
            project_id,
            project_public,
            user_id,
        )
        .await?;
        if role_ids.is_empty() {
            return Ok(PermissionSet::new());
        }
        let perms: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT permission
             FROM role_permissions
             WHERE org_id = $1 AND role_id = ANY($2)",
        )
        .bind(org_id)
        .bind(&role_ids)
        .fetch_all(&mut *conn)
        .await?;

        let mut set = PermissionSet::new();
        for p in perms {
            if let Some(parsed) = Permission::from_str_opt(&p) {
                set.insert(parsed);
            }
        }
        Ok(set)
    }

    pub async fn list_role_member_user_ids<'e, E: PgExecutor<'e>>(
        exec: E,
        org_id: i64,
        project_id: i64,
        role_id: i64,
    ) -> Result<Vec<i64>, DbError> {
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT DISTINCT target_uid
             FROM (
                 SELECT pm.user_id AS target_uid
                 FROM project_memberships pm
                 INNER JOIN project_member_roles pmr
                     ON pmr.org_id = pm.org_id AND pmr.project_membership_id = pm.id
                 INNER JOIN users u
                     ON u.org_id = pm.org_id AND u.id = pm.user_id
                 WHERE pm.org_id = $1
                   AND pm.project_id = $2
                   AND pm.entity_type IS NULL
                   AND pmr.role_id = $3
                   AND pm.user_id IS NOT NULL
                   AND u.status = 'active'
                 UNION
                 SELECT gm.user_id AS target_uid
                 FROM project_memberships pm
                 INNER JOIN project_member_roles pmr
                     ON pmr.org_id = pm.org_id AND pmr.project_membership_id = pm.id
                 INNER JOIN group_members gm
                     ON gm.org_id = pm.org_id AND gm.group_id = pm.group_id
                 INNER JOIN users u
                     ON u.org_id = gm.org_id AND u.id = gm.user_id
                 WHERE pm.org_id = $1
                   AND pm.project_id = $2
                   AND pm.entity_type IS NULL
                   AND pmr.role_id = $3
                   AND pm.group_id IS NOT NULL
                   AND u.status = 'active'
             ) t
             ORDER BY target_uid ASC",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(role_id)
        .fetch_all(exec)
        .await?;
        Ok(ids)
    }

    pub async fn list_visible_project_ids(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        is_admin: bool,
        required_permission: &str,
        required_module: Option<&str>,
    ) -> Result<Vec<i64>, DbError> {
        let ids: Vec<i64> = if is_admin {
            sqlx::query_scalar(
                "SELECT id FROM projects
                 WHERE org_id = $1
                   AND active = TRUE
                   AND ($2::text IS NULL OR $2 = ANY(enabled_modules))
                 ORDER BY id ASC",
            )
            .bind(org_id)
            .bind(required_module)
            .fetch_all(pool)
            .await?
        } else {
            sqlx::query_scalar(
                "SELECT p.id
                 FROM projects p
                 WHERE p.org_id = $1
                   AND p.active = TRUE
                   AND ($2::text IS NULL OR $2 = ANY(p.enabled_modules))
                   AND (
                       EXISTS (
                           SELECT 1
                           FROM project_memberships pm
                           INNER JOIN project_member_roles pmr
                               ON pmr.org_id = pm.org_id AND pmr.project_membership_id = pm.id
                           INNER JOIN role_permissions rp
                               ON rp.org_id = pmr.org_id AND rp.role_id = pmr.role_id
                           WHERE pm.org_id = p.org_id
                             AND pm.project_id = p.id
                             AND pm.entity_type IS NULL
                             AND rp.permission = $3
                             AND (
                                 pm.user_id = $4
                                 OR pm.group_id IN (
                                     SELECT gm.group_id FROM group_members gm
                                     WHERE gm.org_id = p.org_id AND gm.user_id = $4
                                 )
                             )
                       )
                       OR (
                           p.public = TRUE
                           AND NOT EXISTS (
                               SELECT 1 FROM project_memberships pm
                               WHERE pm.org_id = p.org_id
                                 AND pm.project_id = p.id
                                 AND pm.entity_type IS NULL
                                 AND (
                                     pm.user_id = $4
                                     OR pm.group_id IN (
                                         SELECT gm.group_id FROM group_members gm
                                         WHERE gm.org_id = p.org_id AND gm.user_id = $4
                                     )
                                 )
                           )
                           AND EXISTS (
                               SELECT 1
                               FROM roles r
                               INNER JOIN role_permissions rp
                                   ON rp.org_id = r.org_id AND rp.role_id = r.id
                               WHERE r.org_id = p.org_id
                                 AND r.builtin = 1
                                 AND rp.permission = $3
                           )
                       )
                   )
                 ORDER BY p.id ASC",
            )
            .bind(org_id)
            .bind(required_module)
            .bind(required_permission)
            .bind(user_id)
            .fetch_all(pool)
            .await?
        };
        Ok(ids)
    }

    pub async fn list_visible_project_ids_for_modules(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        is_admin: bool,
        required_permission: &str,
        required_modules: &[&str],
    ) -> Result<Vec<i64>, DbError> {
        let mods: Vec<String> = required_modules.iter().map(|s| (*s).to_string()).collect();
        let ids: Vec<i64> = if is_admin {
            sqlx::query_scalar(
                "SELECT id FROM projects
                 WHERE org_id = $1
                   AND active = TRUE
                   AND enabled_modules @> $2::text[]
                 ORDER BY id ASC",
            )
            .bind(org_id)
            .bind(&mods)
            .fetch_all(pool)
            .await?
        } else {
            sqlx::query_scalar(
                "SELECT p.id
                 FROM projects p
                 WHERE p.org_id = $1
                   AND p.active = TRUE
                   AND p.enabled_modules @> $2::text[]
                   AND (
                       EXISTS (
                           SELECT 1
                           FROM project_memberships pm
                           INNER JOIN project_member_roles pmr
                               ON pmr.org_id = pm.org_id AND pmr.project_membership_id = pm.id
                           INNER JOIN role_permissions rp
                               ON rp.org_id = pmr.org_id AND rp.role_id = pmr.role_id
                           WHERE pm.org_id = p.org_id
                             AND pm.project_id = p.id
                             AND pm.entity_type IS NULL
                             AND rp.permission = $3
                             AND (
                                 pm.user_id = $4
                                 OR pm.group_id IN (
                                     SELECT gm.group_id FROM group_members gm
                                     WHERE gm.org_id = p.org_id AND gm.user_id = $4
                                 )
                             )
                       )
                       OR (
                           p.public = TRUE
                           AND NOT EXISTS (
                               SELECT 1 FROM project_memberships pm
                               WHERE pm.org_id = p.org_id
                                 AND pm.project_id = p.id
                                 AND pm.entity_type IS NULL
                                 AND (
                                     pm.user_id = $4
                                     OR pm.group_id IN (
                                         SELECT gm.group_id FROM group_members gm
                                         WHERE gm.org_id = p.org_id AND gm.user_id = $4
                                     )
                                 )
                           )
                           AND EXISTS (
                               SELECT 1
                               FROM roles r
                               INNER JOIN role_permissions rp
                                   ON rp.org_id = r.org_id AND rp.role_id = r.id
                               WHERE r.org_id = p.org_id
                                 AND r.builtin = 1
                                 AND rp.permission = $3
                           )
                       )
                   )
                 ORDER BY p.id ASC",
            )
            .bind(org_id)
            .bind(&mods)
            .bind(required_permission)
            .bind(user_id)
            .fetch_all(pool)
            .await?
        };
        Ok(ids)
    }

    pub async fn list_assignable_users(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
    ) -> Result<Vec<AssignableUserRow>, DbError> {
        let rows = sqlx::query_as::<_, AssignableUserRow>(
            "SELECT DISTINCT u.id, u.login, u.firstname, u.lastname,
                    TRIM(CONCAT(u.firstname, ' ', u.lastname)) AS name
             FROM users u
             WHERE u.org_id = $1
               AND u.status = 'active'
               AND u.id IN (
                   SELECT pm.user_id
                   FROM project_memberships pm
                   WHERE pm.org_id = $1
                     AND pm.project_id = $2
                     AND pm.entity_type IS NULL
                     AND pm.user_id IS NOT NULL
                   UNION
                   SELECT gm.user_id
                   FROM project_memberships pm
                   INNER JOIN group_members gm
                       ON gm.org_id = pm.org_id AND gm.group_id = pm.group_id
                   WHERE pm.org_id = $1
                     AND pm.project_id = $2
                     AND pm.entity_type IS NULL
                     AND pm.group_id IS NOT NULL
               )
             ORDER BY u.firstname ASC, u.lastname ASC, u.login ASC",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn list_assignable_users_global(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        is_admin: bool,
        required_modules: &[&str],
    ) -> Result<Vec<AssignableUserRow>, DbError> {
        let visible_projects = Self::list_visible_project_ids_for_modules(
            pool,
            org_id,
            user_id,
            is_admin,
            "view_work_packages",
            required_modules,
        )
        .await?;
        if visible_projects.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query_as::<_, AssignableUserRow>(
            "SELECT DISTINCT u.id, u.login, u.firstname, u.lastname,
                    TRIM(CONCAT(u.firstname, ' ', u.lastname)) AS name
             FROM users u
             WHERE u.org_id = $1
               AND u.status = 'active'
               AND u.id IN (
                   SELECT pm.user_id
                   FROM project_memberships pm
                   WHERE pm.org_id = $1
                     AND pm.project_id = ANY($2)
                     AND pm.entity_type IS NULL
                     AND pm.user_id IS NOT NULL
                   UNION
                   SELECT gm.user_id
                   FROM project_memberships pm
                   INNER JOIN group_members gm
                       ON gm.org_id = pm.org_id AND gm.group_id = pm.group_id
                   WHERE pm.org_id = $1
                     AND pm.project_id = ANY($2)
                     AND pm.entity_type IS NULL
                     AND pm.group_id IS NOT NULL
               )
             ORDER BY u.firstname ASC, u.lastname ASC, u.login ASC",
        )
        .bind(org_id)
        .bind(&visible_projects)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct ProjectSupervisorOverrideViewRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub user_id: i64,
    pub user_login: String,
    pub supervisor_user_id: i64,
    pub supervisor_login: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub struct ProjectSupervisorOverrideRepo;

impl ProjectSupervisorOverrideRepo {
    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
    ) -> Result<Vec<ProjectSupervisorOverrideViewRow>, DbError> {
        let rows = sqlx::query_as::<_, ProjectSupervisorOverrideViewRow>(
            "SELECT o.id, o.org_id, o.project_id,
                    o.user_id, u1.login AS user_login,
                    o.supervisor_user_id, u2.login AS supervisor_login,
                    o.created_at, o.updated_at
             FROM project_supervisor_overrides o
             INNER JOIN users u1 ON u1.org_id = o.org_id AND u1.id = o.user_id
             INNER JOIN users u2 ON u2.org_id = o.org_id AND u2.id = o.supervisor_user_id
             WHERE o.org_id = $1 AND o.project_id = $2
             ORDER BY o.id ASC",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn upsert(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        user_id: i64,
        supervisor_user_id: i64,
    ) -> Result<ProjectSupervisorOverrideViewRow, DbError> {
        if user_id == supervisor_user_id {
            return Err(DbError::Validation(
                "user_id and supervisor_user_id must be different".into(),
            ));
        }
        let user_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM users WHERE org_id = $1 AND id = ANY($2) AND status <> 'deleted'",
        )
        .bind(org_id)
        .bind(&[user_id, supervisor_user_id][..])
        .fetch_one(pool)
        .await?;
        if user_count != 2 {
            return Err(DbError::Validation(
                "Both user_id and supervisor_user_id must exist in this organization".into(),
            ));
        }

        let id: i64 = sqlx::query_scalar(
            "INSERT INTO project_supervisor_overrides (org_id, project_id, user_id, supervisor_user_id)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (org_id, project_id, user_id)
             DO UPDATE SET supervisor_user_id = EXCLUDED.supervisor_user_id,
                           updated_at = NOW()
             RETURNING id",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(user_id)
        .bind(supervisor_user_id)
        .fetch_one(pool)
        .await?;

        let row = sqlx::query_as::<_, ProjectSupervisorOverrideViewRow>(
            "SELECT o.id, o.org_id, o.project_id,
                    o.user_id, u1.login AS user_login,
                    o.supervisor_user_id, u2.login AS supervisor_login,
                    o.created_at, o.updated_at
             FROM project_supervisor_overrides o
             INNER JOIN users u1 ON u1.org_id = o.org_id AND u1.id = o.user_id
             INNER JOIN users u2 ON u2.org_id = o.org_id AND u2.id = o.supervisor_user_id
             WHERE o.org_id = $1 AND o.id = $2",
        )
        .bind(org_id)
        .bind(id)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn delete_by_user(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        user_id: i64,
    ) -> Result<(), DbError> {
        let res = sqlx::query(
            "DELETE FROM project_supervisor_overrides
             WHERE org_id = $1 AND project_id = $2 AND user_id = $3",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(user_id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("ProjectSupervisorOverride"));
        }
        Ok(())
    }

    pub async fn get_supervisor_for_user<'e, E: PgExecutor<'e>>(
        exec: E,
        org_id: i64,
        project_id: i64,
        user_id: i64,
    ) -> Result<Option<i64>, DbError> {
        let sup: Option<i64> = sqlx::query_scalar(
            "SELECT supervisor_user_id
             FROM project_supervisor_overrides
             WHERE org_id = $1 AND project_id = $2 AND user_id = $3",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(user_id)
        .fetch_optional(exec)
        .await?;
        Ok(sup)
    }
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct VersionRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub effective_date: Option<NaiveDate>,
    pub status: String,
    pub sharing: String,
    pub wiki_page_title: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreateVersion {
    pub name: String,
    pub description: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub effective_date: Option<NaiveDate>,
    pub status: String,
    pub sharing: String,
    pub wiki_page_title: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateVersion {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub start_date: Option<Option<NaiveDate>>,
    pub effective_date: Option<Option<NaiveDate>>,
    pub status: Option<String>,
    pub sharing: Option<String>,
    pub wiki_page_title: Option<Option<String>>,
}

pub struct VersionRepo;

impl VersionRepo {
    pub async fn list_for_project(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
    ) -> Result<Vec<VersionRow>, DbError> {
        let rows = sqlx::query_as::<_, VersionRow>(
            "SELECT id, org_id, project_id, name, description, start_date, effective_date,
                    status, sharing, wiki_page_title, created_at, updated_at
             FROM versions
             WHERE org_id = $1 AND project_id = $2
             ORDER BY effective_date ASC NULLS LAST, id ASC",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        version_id: i64,
    ) -> Result<Option<VersionRow>, DbError> {
        let row = sqlx::query_as::<_, VersionRow>(
            "SELECT id, org_id, project_id, name, description, start_date, effective_date,
                    status, sharing, wiki_page_title, created_at, updated_at
             FROM versions
             WHERE org_id = $1 AND project_id = $2 AND id = $3",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(version_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        input: CreateVersion,
    ) -> Result<VersionRow, DbError> {
        if input.name.trim().is_empty() {
            return Err(DbError::Validation("Version name cannot be empty".into()));
        }
        VersionStatus::try_from(input.status.as_str())
            .map_err(|e| DbError::Validation(e.to_string()))?;
        VersionSharing::try_from(input.sharing.as_str())
            .map_err(|e| DbError::Validation(e.to_string()))?;
        if let Some(s) = input.start_date {
            validate_pg_date(s, "start_date")?;
        }
        if let Some(e) = input.effective_date {
            validate_pg_date(e, "effective_date")?;
        }
        if let (Some(s), Some(e)) = (input.start_date, input.effective_date) {
            if e < s {
                return Err(DbError::Validation(
                    "effective_date must be on or after start_date".into(),
                ));
            }
        }

        let row = sqlx::query_as::<_, VersionRow>(
            "INSERT INTO versions (org_id, project_id, name, description, start_date, effective_date, status, sharing, wiki_page_title)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             RETURNING id, org_id, project_id, name, description, start_date, effective_date,
                       status, sharing, wiki_page_title, created_at, updated_at",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(input.name.trim())
        .bind(input.description)
        .bind(input.start_date)
        .bind(input.effective_date)
        .bind(input.status.trim())
        .bind(input.sharing.trim())
        .bind(input.wiki_page_title)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        version_id: i64,
        input: UpdateVersion,
    ) -> Result<VersionRow, DbError> {
        let existing = Self::get_by_id(pool, org_id, project_id, version_id)
            .await?
            .ok_or(DbError::NotFound("Version"))?;

        let name = match input.name {
            Some(n) => {
                if n.trim().is_empty() {
                    return Err(DbError::Validation("Version name cannot be empty".into()));
                }
                n.trim().to_string()
            }
            None => existing.name,
        };
        let status = match input.status {
            Some(s) => {
                VersionStatus::try_from(s.as_str())
                    .map_err(|e| DbError::Validation(e.to_string()))?;
                s.trim().to_string()
            }
            None => existing.status,
        };
        let sharing = match input.sharing {
            Some(sh) => {
                VersionSharing::try_from(sh.as_str())
                    .map_err(|e| DbError::Validation(e.to_string()))?;
                sh.trim().to_string()
            }
            None => existing.sharing,
        };
        let start_date = input.start_date.unwrap_or(existing.start_date);
        let effective_date = input.effective_date.unwrap_or(existing.effective_date);
        if let Some(s) = start_date {
            validate_pg_date(s, "start_date")?;
        }
        if let Some(e) = effective_date {
            validate_pg_date(e, "effective_date")?;
        }
        if let (Some(s), Some(e)) = (start_date, effective_date) {
            if e < s {
                return Err(DbError::Validation(
                    "effective_date must be on or after start_date".into(),
                ));
            }
        }

        let row = sqlx::query_as::<_, VersionRow>(
            "UPDATE versions
             SET name = $4, description = $5, start_date = $6, effective_date = $7,
                 status = $8, sharing = $9, wiki_page_title = $10, updated_at = NOW()
             WHERE org_id = $1 AND project_id = $2 AND id = $3
             RETURNING id, org_id, project_id, name, description, start_date, effective_date,
                       status, sharing, wiki_page_title, created_at, updated_at",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(version_id)
        .bind(name)
        .bind(input.description.unwrap_or(existing.description))
        .bind(start_date)
        .bind(effective_date)
        .bind(status)
        .bind(sharing)
        .bind(input.wiki_page_title.unwrap_or(existing.wiki_page_title))
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn delete(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        version_id: i64,
    ) -> Result<(), DbError> {
        let res = sqlx::query(
            "DELETE FROM versions WHERE org_id = $1 AND project_id = $2 AND id = $3",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(version_id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("Version"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct CategoryRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub name: String,
    pub assigned_to_id: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub struct CategoryRepo;

impl CategoryRepo {
    pub async fn list_for_project(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
    ) -> Result<Vec<CategoryRow>, DbError> {
        let rows = sqlx::query_as::<_, CategoryRow>(
            "SELECT id, org_id, project_id, name, assigned_to_id, created_at, updated_at
             FROM categories
             WHERE org_id = $1 AND project_id = $2
             ORDER BY name ASC, id ASC",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        name: &str,
        assigned_to_id: Option<i64>,
    ) -> Result<CategoryRow, DbError> {
        if name.trim().is_empty() {
            return Err(DbError::Validation("Category name cannot be empty".into()));
        }
        if let Some(uid) = assigned_to_id {
            let exists: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM users WHERE org_id = $1 AND id = $2 AND status <> 'deleted'",
            )
            .bind(org_id)
            .bind(uid)
            .fetch_optional(pool)
            .await?;
            if exists.is_none() {
                return Err(DbError::Validation(
                    "assigned_to_id does not exist in this organization".into(),
                ));
            }
        }
        let row = sqlx::query_as::<_, CategoryRow>(
            "INSERT INTO categories (org_id, project_id, name, assigned_to_id)
             VALUES ($1, $2, $3, $4)
             RETURNING id, org_id, project_id, name, assigned_to_id, created_at, updated_at",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(name.trim())
        .bind(assigned_to_id)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        category_id: i64,
        name: Option<&str>,
        assigned_to_id: Option<Option<i64>>,
    ) -> Result<CategoryRow, DbError> {
        let existing = sqlx::query_as::<_, CategoryRow>(
            "SELECT id, org_id, project_id, name, assigned_to_id, created_at, updated_at
             FROM categories WHERE org_id = $1 AND project_id = $2 AND id = $3",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(category_id)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("Category"))?;

        let final_name = match name {
            Some(n) => {
                if n.trim().is_empty() {
                    return Err(DbError::Validation("Category name cannot be empty".into()));
                }
                n.trim().to_string()
            }
            None => existing.name,
        };
        let final_assignee = assigned_to_id.unwrap_or(existing.assigned_to_id);
        if let Some(uid) = final_assignee {
            let exists: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM users WHERE org_id = $1 AND id = $2 AND status <> 'deleted'",
            )
            .bind(org_id)
            .bind(uid)
            .fetch_optional(pool)
            .await?;
            if exists.is_none() {
                return Err(DbError::Validation(
                    "assigned_to_id does not exist in this organization".into(),
                ));
            }
        }

        let row = sqlx::query_as::<_, CategoryRow>(
            "UPDATE categories
             SET name = $4, assigned_to_id = $5, updated_at = NOW()
             WHERE org_id = $1 AND project_id = $2 AND id = $3
             RETURNING id, org_id, project_id, name, assigned_to_id, created_at, updated_at",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(category_id)
        .bind(final_name)
        .bind(final_assignee)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn delete(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        category_id: i64,
    ) -> Result<(), DbError> {
        let res = sqlx::query(
            "DELETE FROM categories WHERE org_id = $1 AND project_id = $2 AND id = $3",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(category_id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("Category"));
        }
        Ok(())
    }
}
