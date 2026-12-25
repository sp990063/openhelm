use crate::{DbError, PageParams, PagedResult, LOCK_NS_ORG_MEMBERSHIPS};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use std::collections::HashSet;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct GroupRow {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub organizational_unit: bool,
    pub parent_id: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct GroupWithCountRow {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub organizational_unit: bool,
    pub parent_id: Option<i64>,
    pub member_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct GroupMemberUserRow {
    pub user_id: i64,
    pub org_id: i64,
    pub group_id: i64,
    pub login: String,
    pub firstname: String,
    pub lastname: String,
    pub mail: String,
    pub added_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreateGroup {
    pub name: String,
    pub description: Option<String>,
    pub organizational_unit: bool,
    pub parent_id: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateGroup {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub organizational_unit: Option<bool>,
    pub parent_id: Option<Option<i64>>,
}

pub struct GroupRepo;

impl GroupRepo {
    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        search: Option<&str>,
        page: PageParams,
    ) -> Result<PagedResult<GroupWithCountRow>, DbError> {
        let (page_num, page_size, offset) = page.normalized();
        let q = search.map(str::trim).filter(|s| !s.is_empty());

        let total: i64 = if let Some(term) = q {
            let pat = format!("%{term}%");
            sqlx::query_scalar(
                "SELECT COUNT(*) FROM groups WHERE org_id = $1 AND name ILIKE $2",
            )
            .bind(org_id)
            .bind(pat)
            .fetch_one(pool)
            .await?
        } else {
            sqlx::query_scalar("SELECT COUNT(*) FROM groups WHERE org_id = $1")
                .bind(org_id)
                .fetch_one(pool)
                .await?
        };

        let items = if let Some(term) = q {
            let pat = format!("%{term}%");
            sqlx::query_as::<_, GroupWithCountRow>(
                "SELECT g.id, g.org_id, g.name, g.description, g.organizational_unit, g.parent_id,
                        COUNT(gm.id) AS member_count, g.created_at, g.updated_at
                 FROM groups g
                 LEFT JOIN group_members gm ON gm.org_id = g.org_id AND gm.group_id = g.id
                 WHERE g.org_id = $1 AND g.name ILIKE $2
                 GROUP BY g.id
                 ORDER BY g.id ASC
                 LIMIT $3 OFFSET $4",
            )
            .bind(org_id)
            .bind(pat)
            .bind(page_size)
            .bind(offset)
            .fetch_all(pool)
            .await?
        } else {
            sqlx::query_as::<_, GroupWithCountRow>(
                "SELECT g.id, g.org_id, g.name, g.description, g.organizational_unit, g.parent_id,
                        COUNT(gm.id) AS member_count, g.created_at, g.updated_at
                 FROM groups g
                 LEFT JOIN group_members gm ON gm.org_id = g.org_id AND gm.group_id = g.id
                 WHERE g.org_id = $1
                 GROUP BY g.id
                 ORDER BY g.id ASC
                 LIMIT $2 OFFSET $3",
            )
            .bind(org_id)
            .bind(page_size)
            .bind(offset)
            .fetch_all(pool)
            .await?
        };

        Ok(PagedResult {
            items,
            total,
            page: page_num,
            page_size,
        })
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        group_id: i64,
    ) -> Result<Option<GroupRow>, DbError> {
        let row = sqlx::query_as::<_, GroupRow>(
            "SELECT id, org_id, name, description, organizational_unit, parent_id, created_at, updated_at
             FROM groups WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(group_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        input: CreateGroup,
    ) -> Result<GroupRow, DbError> {
        let row = sqlx::query_as::<_, GroupRow>(
            "INSERT INTO groups (org_id, name, description, organizational_unit, parent_id)
             VALUES ($1, $2, $3, $4, $5)
             RETURNING id, org_id, name, description, organizational_unit, parent_id, created_at, updated_at",
        )
        .bind(org_id)
        .bind(input.name.trim())
        .bind(input.description)
        .bind(input.organizational_unit)
        .bind(input.parent_id)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        group_id: i64,
        input: UpdateGroup,
    ) -> Result<GroupRow, DbError> {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(LOCK_NS_ORG_MEMBERSHIPS)
            .bind((org_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        let existing = sqlx::query_as::<_, GroupRow>(
            "SELECT id, org_id, name, description, organizational_unit, parent_id, created_at, updated_at
             FROM groups
             WHERE org_id = $1 AND id = $2
             FOR UPDATE",
        )
        .bind(org_id)
        .bind(group_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DbError::NotFound("Group"))?;

        let name = input.name.unwrap_or(existing.name);
        let description = input.description.unwrap_or(existing.description);
        let organizational_unit = input
            .organizational_unit
            .unwrap_or(existing.organizational_unit);
        let parent_id = input.parent_id.unwrap_or(existing.parent_id);

        if parent_id == Some(group_id) {
            return Err(DbError::Validation("Group cannot be its own parent".into()));
        }

        if let Some(pid) = parent_id {
            let mut visited = HashSet::new();
            visited.insert(group_id);
            let mut cur_opt = Some(pid);
            while let Some(cur) = cur_opt {
                if !visited.insert(cur) {
                    return Err(DbError::Validation("Group hierarchy cycle detected".into()));
                }
                let next_parent: Option<Option<i64>> = sqlx::query_scalar(
                    "SELECT parent_id FROM groups WHERE org_id = $1 AND id = $2",
                )
                .bind(org_id)
                .bind(cur)
                .fetch_optional(&mut *tx)
                .await?;
                let Some(next) = next_parent else {
                    return Err(DbError::Validation("Parent group does not exist".into()));
                };
                cur_opt = next;
            }
        }

        let row = sqlx::query_as::<_, GroupRow>(
            "UPDATE groups
             SET name = $3, description = $4, organizational_unit = $5, parent_id = $6, updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, name, description, organizational_unit, parent_id, created_at, updated_at",
        )
        .bind(org_id)
        .bind(group_id)
        .bind(name.trim())
        .bind(description)
        .bind(organizational_unit)
        .bind(parent_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DbError::NotFound("Group"))?;
        tx.commit().await?;
        Ok(row)
    }

    pub async fn delete(pool: &PgPool, org_id: i64, group_id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM groups WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(group_id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("Group"));
        }
        Ok(())
    }
}

pub struct GroupMemberRepo;

impl GroupMemberRepo {
    pub async fn list_members(
        pool: &PgPool,
        org_id: i64,
        group_id: i64,
    ) -> Result<Vec<GroupMemberUserRow>, DbError> {
        if GroupRepo::get_by_id(pool, org_id, group_id).await?.is_none() {
            return Err(DbError::NotFound("Group"));
        }
        let rows = sqlx::query_as::<_, GroupMemberUserRow>(
            "SELECT gm.user_id, gm.org_id, gm.group_id, u.login, u.firstname, u.lastname, u.mail, gm.created_at AS added_at
             FROM group_members gm
             INNER JOIN users u ON u.org_id = gm.org_id AND u.id = gm.user_id
             WHERE gm.org_id = $1 AND gm.group_id = $2
             ORDER BY u.id ASC",
        )
        .bind(org_id)
        .bind(group_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn add_members(
        pool: &PgPool,
        org_id: i64,
        group_id: i64,
        user_ids: &[i64],
    ) -> Result<Vec<GroupMemberUserRow>, DbError> {
        if GroupRepo::get_by_id(pool, org_id, group_id).await?.is_none() {
            return Err(DbError::NotFound("Group"));
        }
        if !user_ids.is_empty() {
            let valid_count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM users WHERE org_id = $1 AND id = ANY($2)",
            )
            .bind(org_id)
            .bind(user_ids)
            .fetch_one(pool)
            .await?;
            let unique_count = {
                let mut v = user_ids.to_vec();
                v.sort_unstable();
                v.dedup();
                v.len() as i64
            };
            if valid_count != unique_count {
                return Err(DbError::Validation(
                    "One or more user_ids do not exist in this organization".into(),
                ));
            }

            let mut tx = pool.begin().await?;
            for &uid in user_ids {
                sqlx::query(
                    "INSERT INTO group_members (org_id, group_id, user_id)
                     VALUES ($1, $2, $3)
                     ON CONFLICT (group_id, user_id) DO NOTHING",
                )
                .bind(org_id)
                .bind(group_id)
                .bind(uid)
                .execute(&mut *tx)
                .await?;
            }
            tx.commit().await?;
        }
        Self::list_members(pool, org_id, group_id).await
    }

    pub async fn remove_member(
        pool: &PgPool,
        org_id: i64,
        group_id: i64,
        user_id: i64,
    ) -> Result<(), DbError> {
        let res = sqlx::query(
            "DELETE FROM group_members WHERE org_id = $1 AND group_id = $2 AND user_id = $3",
        )
        .bind(org_id)
        .bind(group_id)
        .bind(user_id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("GroupMember"));
        }
        Ok(())
    }

    pub async fn list_group_ids_for_user(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
    ) -> Result<Vec<i64>, DbError> {
        let ids = sqlx::query_scalar(
            "SELECT group_id FROM group_members WHERE org_id = $1 AND user_id = $2 ORDER BY group_id ASC",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_all(pool)
        .await?;
        Ok(ids)
    }
}
