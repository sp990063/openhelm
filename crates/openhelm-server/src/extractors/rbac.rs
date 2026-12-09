use crate::error::{ApiError, ApiResult};
use crate::extractors::auth::AuthUser;
use openhelm_core::{CoreError, EnabledModule, Permission, PermissionSet, RbacEvaluator};
use openhelm_db::{ProjectRbacRepo, ProjectRepo, ProjectRow};
use sqlx::PgPool;

pub async fn authorize_project(
    pool: &PgPool,
    auth: &AuthUser,
    id_or_identifier: &str,
    required: Permission,
) -> ApiResult<(ProjectRow, PermissionSet)> {
    let project = ProjectRepo::get_by_id_or_identifier(pool, auth.org_id, id_or_identifier)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Project" }))?;
    authorize_loaded_project(pool, auth, project, required).await
}

pub async fn authorize_project_by_id(
    pool: &PgPool,
    auth: &AuthUser,
    project_id: i64,
    required: Permission,
) -> ApiResult<(ProjectRow, PermissionSet)> {
    let project = ProjectRepo::get_by_id(pool, auth.org_id, project_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Project" }))?;
    authorize_loaded_project(pool, auth, project, required).await
}

pub async fn authorize_loaded_project(
    pool: &PgPool,
    auth: &AuthUser,
    project: ProjectRow,
    required: Permission,
) -> ApiResult<(ProjectRow, PermissionSet)> {
    let perms = if auth.is_admin {
        PermissionSet::from_iter(Permission::all().iter().copied())
    } else {
        ProjectRbacRepo::effective_permissions(
            pool,
            auth.org_id,
            project.id,
            project.public,
            auth.user_id,
        )
        .await?
    };

    RbacEvaluator::require_project_permission(&auth.actor(), &perms, required).map_err(ApiError)?;
    Ok((project, perms))
}

pub fn require_module_enabled(project: &ProjectRow, module: EnabledModule) -> ApiResult<()> {
    if project
        .enabled_modules
        .iter()
        .any(|m| m == module.as_str())
    {
        Ok(())
    } else {
        Err(ApiError(CoreError::Forbidden(format!(
            "Module '{}' is disabled for this project",
            module.as_str()
        ))))
    }
}
