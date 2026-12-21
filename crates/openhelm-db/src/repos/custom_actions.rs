use crate::{
    DbError, ProjectRbacRepo, UpdateWorkPackage, UpdateWorkPackageOutcome, WorkPackageRepo,
    WorkPackageRow,
};
use chrono::{DateTime, Utc};
use openhelm_core::{
    CoreError, CustomActionActions, CustomActionConditions, EnabledModule, Permission,
};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct CustomActionRow {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub position: i32,
    pub conditions: serde_json::Value,
    pub actions: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl CustomActionRow {
    pub fn parsed_conditions(&self) -> CustomActionConditions {
        serde_json::from_value(self.conditions.clone()).unwrap_or_default()
    }

    pub fn parsed_actions(&self) -> Result<CustomActionActions, CoreError> {
        CustomActionActions::from_json_value(&self.actions)
    }
}

#[derive(Debug, Clone)]
pub struct CreateCustomAction {
    pub name: String,
    pub description: Option<String>,
    pub position: i32,
    pub conditions: CustomActionConditions,
    pub actions: CustomActionActions,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateCustomAction {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub position: Option<i32>,
    pub conditions: Option<CustomActionConditions>,
    pub actions: Option<CustomActionActions>,
}

pub struct CustomActionRepo;

impl CustomActionRepo {
    pub async fn list(pool: &PgPool, org_id: i64) -> Result<Vec<CustomActionRow>, DbError> {
        let rows = sqlx::query_as::<_, CustomActionRow>(
            "SELECT id, org_id, name, description, position, conditions, actions, created_at, updated_at
             FROM custom_actions
             WHERE org_id = $1
             ORDER BY position ASC, id ASC",
        )
        .bind(org_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        action_id: i64,
    ) -> Result<Option<CustomActionRow>, DbError> {
        let row = sqlx::query_as::<_, CustomActionRow>(
            "SELECT id, org_id, name, description, position, conditions, actions, created_at, updated_at
             FROM custom_actions
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(action_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        input: CreateCustomAction,
    ) -> Result<CustomActionRow, DbError> {
        let name = input.name.trim();
        if name.is_empty() || name.len() > 255 {
            return Err(DbError::Validation(
                "Custom action name must be between 1 and 255 characters".into(),
            ));
        }
        let cond_json = serde_json::to_value(&input.conditions)
            .map_err(|e| DbError::Internal(e.to_string()))?;
        let act_json = input.actions.to_normalized_value();

        let row = sqlx::query_as::<_, CustomActionRow>(
            "INSERT INTO custom_actions (org_id, name, description, position, conditions, actions)
             VALUES ($1, $2, $3, $4, $5, $6)
             RETURNING id, org_id, name, description, position, conditions, actions, created_at, updated_at",
        )
        .bind(org_id)
        .bind(name)
        .bind(input.description)
        .bind(input.position)
        .bind(cond_json)
        .bind(act_json)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        action_id: i64,
        input: UpdateCustomAction,
    ) -> Result<CustomActionRow, DbError> {
        let existing = Self::get_by_id(pool, org_id, action_id)
            .await?
            .ok_or(DbError::NotFound("CustomAction"))?;

        let name = match input.name {
            Some(n) => {
                let t = n.trim().to_string();
                if t.is_empty() || t.len() > 255 {
                    return Err(DbError::Validation(
                        "Custom action name must be between 1 and 255 characters".into(),
                    ));
                }
                t
            }
            None => existing.name,
        };
        let description = input.description.unwrap_or(existing.description);
        let position = input.position.unwrap_or(existing.position);
        let conditions = match input.conditions {
            Some(c) => serde_json::to_value(&c).map_err(|e| DbError::Internal(e.to_string()))?,
            None => existing.conditions,
        };
        let actions = match input.actions {
            Some(a) => a.to_normalized_value(),
            None => existing.actions,
        };

        let row = sqlx::query_as::<_, CustomActionRow>(
            "UPDATE custom_actions
             SET name = $3,
                 description = $4,
                 position = $5,
                 conditions = $6,
                 actions = $7,
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, name, description, position, conditions, actions, created_at, updated_at",
        )
        .bind(org_id)
        .bind(action_id)
        .bind(name)
        .bind(description)
        .bind(position)
        .bind(conditions)
        .bind(actions)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("CustomAction"))?;
        Ok(row)
    }

    pub async fn delete(pool: &PgPool, org_id: i64, action_id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM custom_actions WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(action_id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("CustomAction"));
        }
        Ok(())
    }

    pub async fn list_matching_for_wp(
        pool: &PgPool,
        org_id: i64,
        wp: &WorkPackageRow,
        user_role_ids: &[i64],
        is_admin: bool,
    ) -> Result<Vec<CustomActionRow>, DbError> {
        let all = Self::list(pool, org_id).await?;
        Ok(all
            .into_iter()
            .filter(|ca| {
                ca.parsed_conditions().matches(
                    wp.project_id,
                    wp.type_id,
                    wp.status_id,
                    user_role_ids,
                    is_admin,
                )
            })
            .collect())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn execute_for_wp(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
        action_id: i64,
        actor_id: i64,
        is_admin: bool,
        lock_version: Option<i32>,
        initiate_approval: Option<bool>,
    ) -> Result<UpdateWorkPackageOutcome, DbError> {
        let mut tx = pool.begin().await?;

        let action_row = sqlx::query_as::<_, CustomActionRow>(
            "SELECT id, org_id, name, description, position, conditions, actions, created_at, updated_at
             FROM custom_actions
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(action_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DbError::NotFound("CustomAction"))?;

        let wp_info: Option<(i64, i64, i64, Option<i64>)> = sqlx::query_as(
            "SELECT project_id, type_id, status_id, assigned_to_id
             FROM work_packages
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((project_id, type_id, status_id, current_assignee)) = wp_info else {
            return Err(DbError::NotFound("WorkPackage"));
        };

        let proj_info: Option<(bool, Vec<String>)> = sqlx::query_as(
            "SELECT public, enabled_modules FROM projects WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((project_public, enabled_modules)) = proj_info else {
            return Err(DbError::NotFound("Project"));
        };
        if !enabled_modules
            .iter()
            .any(|m| m == EnabledModule::WorkPackageTracking.as_str())
        {
            return Err(DbError::Core(CoreError::Forbidden(
                "Module 'work_package_tracking' is disabled for project".into(),
            )));
        }

        let actions = action_row.parsed_actions()?;
        let conditions = action_row.parsed_conditions();

        if !is_admin {
            let perms = ProjectRbacRepo::effective_permissions_conn(
                &mut tx,
                org_id,
                project_id,
                project_public,
                actor_id,
            )
            .await?;
            if !perms.contains(Permission::EditWorkPackages) {
                return Err(DbError::Core(CoreError::Forbidden(
                    "Missing required permission: edit_work_packages".into(),
                )));
            }
            if let Some(new_assignee) = actions.assigned_to_id {
                if new_assignee != current_assignee
                    && !perms.contains(Permission::AssignWorkPackages)
                {
                    return Err(DbError::Core(CoreError::Forbidden(
                        "Missing required permission: assign_work_packages".into(),
                    )));
                }
            }
            if actions
                .comment
                .as_deref()
                .is_some_and(|c| !c.trim().is_empty())
            {
                let need_perm = if actions.is_internal.unwrap_or(false) {
                    Permission::AddInternalComments
                } else {
                    Permission::AddWorkPackageNotes
                };
                if !perms.contains(need_perm) {
                    return Err(DbError::Core(CoreError::Forbidden(format!(
                        "Missing required permission: {}",
                        need_perm.as_str()
                    ))));
                }
            }
        }

        let role_ids = ProjectRbacRepo::effective_role_ids_with_public_fallback_conn(
            &mut tx,
            org_id,
            project_id,
            project_public,
            actor_id,
        )
        .await?;

        if !conditions.matches(project_id, type_id, status_id, &role_ids, is_admin) {
            return Err(DbError::Validation(
                "Custom action conditions do not match this work package or role".into(),
            ));
        }

        let wp_update = UpdateWorkPackage {
            lock_version,
            type_id: actions.type_id,
            status_id: actions.status_id,
            initiate_approval: Some(initiate_approval.unwrap_or(false)),
            priority_id: actions.priority_id,
            category_id: actions.category_id,
            version_id: actions.version_id,
            assigned_to_id: actions.assigned_to_id,
            responsible_id: actions.responsible_id,
            subject: actions.subject,
            description: actions.description,
            start_date: actions.start_date,
            due_date: actions.due_date,
            done_ratio: actions.done_ratio,
            custom_data: actions.custom_data,
            comment: actions.comment,
            comment_is_internal: actions.is_internal.unwrap_or(false),
            ..Default::default()
        };

        let outcome = WorkPackageRepo::update_tx(
            &mut tx,
            org_id,
            wp_id,
            actor_id,
            is_admin,
            &role_ids,
            wp_update,
        )
        .await?;

        tx.commit().await?;
        Ok(outcome)
    }
}
