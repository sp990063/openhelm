use crate::DbError;
use chrono::{DateTime, Utc};
use openhelm_core::rbac::Permission;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use std::collections::HashMap;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct RoleRow {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub role_type: String,
    pub builtin: i32,
    pub position: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoleWithPermissions {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub role_type: String,
    pub builtin: i32,
    pub position: i32,
    pub permissions: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreateRole {
    pub name: String,
    pub role_type: String,
    pub position: i32,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateRole {
    pub name: Option<String>,
    pub position: Option<i32>,
}

pub fn validate_permissions(permissions: &[String]) -> Result<(), DbError> {
    for p in permissions {
        if Permission::from_str_opt(p).is_none() {
            return Err(DbError::Validation(format!("Unknown permission: {p}")));
        }
    }
    Ok(())
}

pub struct RoleRepo;

impl RoleRepo {
    pub async fn list(pool: &PgPool, org_id: i64) -> Result<Vec<RoleWithPermissions>, DbError> {
        let roles = sqlx::query_as::<_, RoleRow>(
            "SELECT id, org_id, name, role_type, builtin, position, created_at, updated_at
             FROM roles WHERE org_id = $1 ORDER BY position ASC, id ASC",
        )
        .bind(org_id)
        .fetch_all(pool)
        .await?;

        let perms: Vec<(i64, String)> = sqlx::query_as(
            "SELECT role_id, permission FROM role_permissions WHERE org_id = $1 ORDER BY permission ASC",
        )
        .bind(org_id)
        .fetch_all(pool)
        .await?;

        let mut perm_map: HashMap<i64, Vec<String>> = HashMap::new();
        for (role_id, perm) in perms {
            perm_map.entry(role_id).or_default().push(perm);
        }

        Ok(roles
            .into_iter()
            .map(|r| {
                let permissions = perm_map.remove(&r.id).unwrap_or_default();
                RoleWithPermissions {
                    id: r.id,
                    org_id: r.org_id,
                    name: r.name,
                    role_type: r.role_type,
                    builtin: r.builtin,
                    position: r.position,
                    permissions,
                    created_at: r.created_at,
                    updated_at: r.updated_at,
                }
            })
            .collect())
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        role_id: i64,
    ) -> Result<Option<RoleWithPermissions>, DbError> {
        let role = sqlx::query_as::<_, RoleRow>(
            "SELECT id, org_id, name, role_type, builtin, position, created_at, updated_at
             FROM roles WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(role_id)
        .fetch_optional(pool)
        .await?;

        let Some(r) = role else {
            return Ok(None);
        };
        let permissions = RolePermissionRepo::list_for_role(pool, org_id, role_id).await?;
        Ok(Some(RoleWithPermissions {
            id: r.id,
            org_id: r.org_id,
            name: r.name,
            role_type: r.role_type,
            builtin: r.builtin,
            position: r.position,
            permissions,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }))
    }

    pub async fn create_with_permissions(
        pool: &PgPool,
        org_id: i64,
        input: CreateRole,
        permissions: &[String],
    ) -> Result<RoleWithPermissions, DbError> {
        validate_permissions(permissions)?;
        let mut tx = pool.begin().await?;

        let r = sqlx::query_as::<_, RoleRow>(
            "INSERT INTO roles (org_id, name, role_type, builtin, position)
             VALUES ($1, $2, $3, 0, $4)
             RETURNING id, org_id, name, role_type, builtin, position, created_at, updated_at",
        )
        .bind(org_id)
        .bind(input.name.trim())
        .bind(input.role_type)
        .bind(input.position)
        .fetch_one(&mut *tx)
        .await?;

        let perms = RolePermissionRepo::replace_for_role(&mut tx, org_id, r.id, permissions).await?;
        tx.commit().await?;

        Ok(RoleWithPermissions {
            id: r.id,
            org_id: r.org_id,
            name: r.name,
            role_type: r.role_type,
            builtin: r.builtin,
            position: r.position,
            permissions: perms,
            created_at: r.created_at,
            updated_at: r.updated_at,
        })
    }

    pub async fn update_with_permissions(
        pool: &PgPool,
        org_id: i64,
        role_id: i64,
        input: UpdateRole,
        permissions: Option<&[String]>,
    ) -> Result<RoleWithPermissions, DbError> {
        if let Some(p) = permissions {
            validate_permissions(p)?;
        }
        let mut tx = pool.begin().await?;
        let r = sqlx::query_as::<_, RoleRow>(
            "UPDATE roles
             SET name = COALESCE($3, name),
                 position = COALESCE($4, position),
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, name, role_type, builtin, position, created_at, updated_at",
        )
        .bind(org_id)
        .bind(role_id)
        .bind(input.name)
        .bind(input.position)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DbError::NotFound("Role"))?;

        let perms = if let Some(p) = permissions {
            RolePermissionRepo::replace_for_role(&mut tx, org_id, role_id, p).await?
        } else {
            sqlx::query_scalar(
                "SELECT permission FROM role_permissions WHERE org_id = $1 AND role_id = $2 ORDER BY permission ASC",
            )
            .bind(org_id)
            .bind(role_id)
            .fetch_all(&mut *tx)
            .await?
        };
        tx.commit().await?;

        Ok(RoleWithPermissions {
            id: r.id,
            org_id: r.org_id,
            name: r.name,
            role_type: r.role_type,
            builtin: r.builtin,
            position: r.position,
            permissions: perms,
            created_at: r.created_at,
            updated_at: r.updated_at,
        })
    }

    pub async fn delete(pool: &PgPool, org_id: i64, role_id: i64) -> Result<(), DbError> {
        let builtin: Option<i32> =
            sqlx::query_scalar("SELECT builtin FROM roles WHERE org_id = $1 AND id = $2")
                .bind(org_id)
                .bind(role_id)
                .fetch_optional(pool)
                .await?;
        let Some(b) = builtin else {
            return Err(DbError::NotFound("Role"));
        };
        if b != 0 {
            return Err(DbError::Conflict("Cannot delete built-in role".into()));
        }
        sqlx::query("DELETE FROM roles WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(role_id)
            .execute(pool)
            .await?;
        Ok(())
    }
}

pub struct RolePermissionRepo;

impl RolePermissionRepo {
    pub async fn list_for_role(
        pool: &PgPool,
        org_id: i64,
        role_id: i64,
    ) -> Result<Vec<String>, DbError> {
        let perms = sqlx::query_scalar(
            "SELECT permission FROM role_permissions WHERE org_id = $1 AND role_id = $2 ORDER BY permission ASC",
        )
        .bind(org_id)
        .bind(role_id)
        .fetch_all(pool)
        .await?;
        Ok(perms)
    }

    pub async fn replace_for_role(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        role_id: i64,
        permissions: &[String],
    ) -> Result<Vec<String>, DbError> {
        sqlx::query("DELETE FROM role_permissions WHERE org_id = $1 AND role_id = $2")
            .bind(org_id)
            .bind(role_id)
            .execute(&mut **tx)
            .await?;

        let mut deduped = permissions.to_vec();
        deduped.sort();
        deduped.dedup();

        for perm in &deduped {
            sqlx::query(
                "INSERT INTO role_permissions (org_id, role_id, permission) VALUES ($1, $2, $3)",
            )
            .bind(org_id)
            .bind(role_id)
            .bind(perm)
            .execute(&mut **tx)
            .await?;
        }
        Ok(deduped)
    }
}
