use crate::error::{ApiError, ApiResult};
use crate::extractors::{
    authorize_project, authorize_project_by_id, require_module_enabled, AuthUser,
};
use crate::routes::deserialize_double_option;
use crate::routes::work_packages::{
    prune_empty_upload_dir, resolve_safe_attachment_path, save_multipart_attachment, AttachmentDto,
};
use crate::state::AppState;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use openhelm_core::{
    compute_unified_diff, extract_wp_macro_ids, CoreError, EnabledModule, Permission,
    WikiDiffHunk,
};
use openhelm_db::{
    AttachmentRepo, CreateWikiPage, UpdateWikiPage, WikiPageDetailRow, WikiPageSummaryRow,
    WikiRepo, WikiRevisionRow,
};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use std::collections::{HashMap, HashSet};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct WikiPageSummaryDto {
    pub id: i64,
    pub org_id: i64,
    pub wiki_id: i64,
    pub project_id: i64,
    pub parent_id: Option<i64>,
    pub title: String,
    pub slug: String,
    pub protected: bool,
    pub position: i32,
    pub author_id: i64,
    pub author_login: String,
    pub author_name: String,
    pub lock_version: i32,
    pub version: i32,
    pub children_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<WikiPageSummaryRow> for WikiPageSummaryDto {
    fn from(r: WikiPageSummaryRow) -> Self {
        Self {
            id: r.id,
            org_id: r.org_id,
            wiki_id: r.wiki_id,
            project_id: r.project_id,
            parent_id: r.parent_id,
            title: r.title,
            slug: r.slug,
            protected: r.protected,
            position: r.position,
            author_id: r.author_id,
            author_login: r.author_login,
            author_name: r.author_name,
            lock_version: r.lock_version,
            version: r.version,
            children_count: r.children_count,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WikiMacroReferenceDto {
    pub id: i64,
    pub accessible: bool,
    pub project_id: Option<i64>,
    pub project_identifier: Option<String>,
    pub subject: Option<String>,
    pub type_name: Option<String>,
    pub type_color: Option<String>,
    pub status_name: Option<String>,
    pub status_color: Option<String>,
    pub is_closed: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WikiPageDetailDto {
    pub id: i64,
    pub org_id: i64,
    pub wiki_id: i64,
    pub project_id: i64,
    pub parent_id: Option<i64>,
    pub title: String,
    pub slug: String,
    pub protected: bool,
    pub position: i32,
    pub author_id: i64,
    pub author_login: String,
    pub author_name: String,
    pub lock_version: i32,
    pub version: i32,
    pub children_count: i64,
    pub content: String,
    pub comment: Option<String>,
    pub redirected_from: Option<String>,
    pub attachments: Vec<AttachmentDto>,
    pub work_package_refs: Vec<WikiMacroReferenceDto>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WikiRevisionDto {
    pub id: i64,
    pub page_id: i64,
    pub version: i32,
    pub content: String,
    pub comment: Option<String>,
    pub author_id: i64,
    pub author_login: String,
    pub author_name: String,
    pub created_at: DateTime<Utc>,
}

impl From<WikiRevisionRow> for WikiRevisionDto {
    fn from(r: WikiRevisionRow) -> Self {
        Self {
            id: r.id,
            page_id: r.page_id,
            version: r.version,
            content: r.text,
            comment: r.comments,
            author_id: r.author_id,
            author_login: r.author_login,
            author_name: r.author_name,
            created_at: r.created_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WikiDiffDto {
    pub page_id: i64,
    pub from_version: i32,
    pub to_version: i32,
    pub additions: usize,
    pub deletions: usize,
    pub unified_diff: String,
    pub hunks: Vec<WikiDiffHunk>,
    pub from_content: String,
    pub to_content: String,
}

#[derive(Debug, Deserialize)]
pub struct ListWikiPagesQuery {
    pub q: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateWikiPageRequest {
    pub title: String,
    pub slug: Option<String>,
    pub parent_id: Option<i64>,
    #[serde(default, alias = "text")]
    pub content: String,
    #[serde(default, alias = "comments")]
    pub comment: Option<String>,
    pub protected: Option<bool>,
    pub position: Option<i32>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateWikiPageRequest {
    pub title: Option<String>,
    pub slug: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub parent_id: Option<Option<i64>>,
    #[serde(default, alias = "text")]
    pub content: Option<String>,
    #[serde(
        default,
        alias = "comments",
        deserialize_with = "deserialize_double_option"
    )]
    pub comment: Option<Option<String>>,
    pub protected: Option<bool>,
    pub position: Option<i32>,
    pub lock_version: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct DiffQuery {
    pub from: Option<i32>,
    pub to: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct ResolveMacrosQuery {
    pub text: Option<String>,
}

#[derive(Debug, FromRow)]
struct MacroWpLookupRow {
    id: i64,
    project_id: i64,
    project_identifier: String,
    subject: String,
    type_name: String,
    type_color: String,
    status_name: String,
    status_color: String,
    is_closed: bool,
}

async fn resolve_wp_macros(
    pool: &PgPool,
    auth: &AuthUser,
    markdown: &str,
) -> ApiResult<Vec<WikiMacroReferenceDto>> {
    let ids = extract_wp_macro_ids(markdown);
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    let rows = sqlx::query_as::<_, MacroWpLookupRow>(
        "SELECT wp.id, wp.project_id, p.identifier AS project_identifier, wp.subject,
                t.name AS type_name, t.color AS type_color,
                s.name AS status_name, s.color AS status_color, s.is_closed
         FROM work_packages wp
         INNER JOIN projects p ON p.org_id = wp.org_id AND p.id = wp.project_id
         INNER JOIN wp_types t ON t.org_id = wp.org_id AND t.id = wp.type_id
         INNER JOIN wp_statuses s ON s.org_id = wp.org_id AND s.id = wp.status_id
         WHERE wp.org_id = $1 AND wp.id = ANY($2)",
    )
    .bind(auth.org_id)
    .bind(&ids)
    .fetch_all(pool)
    .await
    .map_err(openhelm_db::DbError::from)?;

    let mut distinct_projects: HashSet<i64> = HashSet::new();
    let mut row_by_id: HashMap<i64, MacroWpLookupRow> = HashMap::new();
    for r in rows {
        distinct_projects.insert(r.project_id);
        row_by_id.insert(r.id, r);
    }

    let mut allowed_projects: HashSet<i64> = HashSet::new();
    for pid in distinct_projects {
        if let Ok((proj, _)) =
            authorize_project_by_id(pool, auth, pid, Permission::ViewWorkPackages).await
        {
            if require_module_enabled(&proj, EnabledModule::WorkPackageTracking).is_ok() {
                allowed_projects.insert(pid);
            }
        }
    }

    let mut result = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(r) = row_by_id.get(&id) {
            if allowed_projects.contains(&r.project_id) {
                result.push(WikiMacroReferenceDto {
                    id,
                    accessible: true,
                    project_id: Some(r.project_id),
                    project_identifier: Some(r.project_identifier.clone()),
                    subject: Some(r.subject.clone()),
                    type_name: Some(r.type_name.clone()),
                    type_color: Some(r.type_color.clone()),
                    status_name: Some(r.status_name.clone()),
                    status_color: Some(r.status_color.clone()),
                    is_closed: Some(r.is_closed),
                });
                continue;
            }
        }
        result.push(WikiMacroReferenceDto {
            id,
            accessible: false,
            project_id: None,
            project_identifier: None,
            subject: None,
            type_name: None,
            type_color: None,
            status_name: None,
            status_color: None,
            is_closed: None,
        });
    }

    Ok(result)
}

async fn build_page_detail_dto(
    pool: &PgPool,
    auth: &AuthUser,
    row: WikiPageDetailRow,
) -> ApiResult<WikiPageDetailDto> {
    let attachments =
        AttachmentRepo::list_for_container(pool, auth.org_id, "WikiPage", row.id).await?;
    let wp_refs = resolve_wp_macros(pool, auth, &row.text).await?;
    Ok(WikiPageDetailDto {
        id: row.id,
        org_id: row.org_id,
        wiki_id: row.wiki_id,
        project_id: row.project_id,
        parent_id: row.parent_id,
        title: row.title,
        slug: row.slug,
        protected: row.protected,
        position: row.position,
        author_id: row.author_id,
        author_login: row.author_login,
        author_name: row.author_name,
        lock_version: row.lock_version,
        version: row.version,
        children_count: row.children_count,
        content: row.text,
        comment: row.comments,
        redirected_from: row.redirected_from,
        attachments: attachments.into_iter().map(AttachmentDto::from).collect(),
        work_package_refs: wp_refs,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

async fn authorize_wiki_page(
    pool: &PgPool,
    auth: &AuthUser,
    page_id: i64,
    required: Permission,
) -> ApiResult<(openhelm_db::ProjectRow, openhelm_core::PermissionSet, WikiPageDetailRow)> {
    let page = WikiRepo::get_page_by_id(pool, auth.org_id, page_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "WikiPage" }))?;
    let (project, perms) =
        authorize_project_by_id(pool, auth, page.project_id, required).await?;
    require_module_enabled(&project, EnabledModule::Wiki)?;
    Ok((project, perms, page))
}

#[utoipa::path(
    get, path = "/{id}/wiki/pages", tag = "wiki", security(("bearer_auth" = [])),
    params(
        ("id" = String, Path, description = "Project ID or identifier"),
        ("q" = Option<String>, Query, description = "Optional search term")
    ),
    responses((status = 200, body = Vec<WikiPageSummaryDto>))
)]
pub async fn list_project_wiki_pages(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Query(query): Query<ListWikiPagesQuery>,
) -> ApiResult<Json<Vec<WikiPageSummaryDto>>> {
    let (project, _) =
        authorize_project(&state.0.pool, &auth, &id, Permission::ViewWikiPages).await?;
    require_module_enabled(&project, EnabledModule::Wiki)?;
    let rows =
        WikiRepo::list_pages(&state.0.pool, auth.org_id, project.id, query.q.as_deref()).await?;
    Ok(Json(
        rows.into_iter().map(WikiPageSummaryDto::from).collect(),
    ))
}

#[utoipa::path(
    post, path = "/{id}/wiki/pages", tag = "wiki", security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Project ID or identifier")),
    request_body = CreateWikiPageRequest,
    responses((status = 201, body = WikiPageDetailDto))
)]
pub async fn create_project_wiki_page(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<CreateWikiPageRequest>,
) -> ApiResult<(StatusCode, Json<WikiPageDetailDto>)> {
    let (project, perms) =
        authorize_project(&state.0.pool, &auth, &id, Permission::EditWikiPages).await?;
    require_module_enabled(&project, EnabledModule::Wiki)?;
    let protected = req.protected.unwrap_or(false);
    if protected && !auth.is_admin && !perms.contains(Permission::ProtectWikiPages) {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: protect_wiki_pages".into(),
        )));
    }

    let row = WikiRepo::create_page(
        &state.0.pool,
        auth.org_id,
        project.id,
        auth.user_id,
        CreateWikiPage {
            title: req.title,
            slug: req.slug,
            parent_id: req.parent_id,
            text: req.content,
            comments: req.comment,
            protected,
            position: req.position.unwrap_or(0),
        },
    )
    .await?;
    let dto = build_page_detail_dto(&state.0.pool, &auth, row).await?;
    Ok((StatusCode::CREATED, Json(dto)))
}

#[utoipa::path(
    get, path = "/{id}/wiki/pages/{slug}", tag = "wiki", security(("bearer_auth" = [])),
    params(
        ("id" = String, Path, description = "Project ID or identifier"),
        ("slug" = String, Path, description = "Wiki page slug")
    ),
    responses((status = 200, body = WikiPageDetailDto))
)]
pub async fn get_project_wiki_page_by_slug(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, slug)): Path<(String, String)>,
) -> ApiResult<Json<WikiPageDetailDto>> {
    let (project, _) =
        authorize_project(&state.0.pool, &auth, &id, Permission::ViewWikiPages).await?;
    require_module_enabled(&project, EnabledModule::Wiki)?;

    let row = WikiRepo::get_page_by_slug_or_redirect(&state.0.pool, auth.org_id, project.id, &slug)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "WikiPage" }))?;
    let dto = build_page_detail_dto(&state.0.pool, &auth, row).await?;
    Ok(Json(dto))
}

#[utoipa::path(
    get, path = "/{id}/wiki/resolve-macros", tag = "wiki", security(("bearer_auth" = [])),
    params(
        ("id" = String, Path, description = "Project ID or identifier"),
        ("text" = Option<String>, Query, description = "Markdown text containing #1234 macros")
    ),
    responses((status = 200, body = Vec<WikiMacroReferenceDto>))
)]
pub async fn resolve_project_wiki_macros(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Query(query): Query<ResolveMacrosQuery>,
) -> ApiResult<Json<Vec<WikiMacroReferenceDto>>> {
    let (project, _) =
        authorize_project(&state.0.pool, &auth, &id, Permission::ViewWikiPages).await?;
    require_module_enabled(&project, EnabledModule::Wiki)?;
    let refs = resolve_wp_macros(&state.0.pool, &auth, query.text.as_deref().unwrap_or("")).await?;
    Ok(Json(refs))
}

#[utoipa::path(
    get, path = "/{id}", tag = "wiki", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Wiki Page ID")),
    responses((status = 200, body = WikiPageDetailDto))
)]
pub async fn get_wiki_page(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(page_id): Path<i64>,
) -> ApiResult<Json<WikiPageDetailDto>> {
    let (_, _, row) =
        authorize_wiki_page(&state.0.pool, &auth, page_id, Permission::ViewWikiPages).await?;
    let dto = build_page_detail_dto(&state.0.pool, &auth, row).await?;
    Ok(Json(dto))
}

#[utoipa::path(
    patch, path = "/{id}", tag = "wiki", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Wiki Page ID")),
    request_body = UpdateWikiPageRequest,
    responses((status = 200, body = WikiPageDetailDto))
)]
pub async fn update_wiki_page(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(page_id): Path<i64>,
    Json(req): Json<UpdateWikiPageRequest>,
) -> ApiResult<Json<WikiPageDetailDto>> {
    let (_, perms, page) =
        authorize_wiki_page(&state.0.pool, &auth, page_id, Permission::EditWikiPages).await?;
    if (page.protected || req.protected.is_some())
        && !auth.is_admin
        && !perms.contains(Permission::ProtectWikiPages)
    {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: protect_wiki_pages".into(),
        )));
    }

    let updated = WikiRepo::update_page(
        &state.0.pool,
        auth.org_id,
        page_id,
        auth.user_id,
        UpdateWikiPage {
            title: req.title,
            slug: req.slug,
            parent_id: req.parent_id,
            text: req.content,
            comments: req.comment,
            protected: req.protected,
            position: req.position,
            lock_version: req.lock_version,
        },
    )
    .await?;
    let dto = build_page_detail_dto(&state.0.pool, &auth, updated).await?;
    Ok(Json(dto))
}

#[utoipa::path(
    delete, path = "/{id}", tag = "wiki", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Wiki Page ID")),
    responses((status = 204))
)]
pub async fn delete_wiki_page(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(page_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let (_, perms, page) =
        authorize_wiki_page(&state.0.pool, &auth, page_id, Permission::DeleteWikiPages).await?;
    if page.protected && !auth.is_admin && !perms.contains(Permission::ProtectWikiPages) {
        return Err(ApiError(CoreError::Forbidden(
            "Cannot delete a protected wiki page without protect_wiki_pages permission".into(),
        )));
    }

    let disk_paths = WikiRepo::delete_page(&state.0.pool, auth.org_id, page_id).await?;
    for rel in disk_paths {
        if let Some(path) = resolve_safe_attachment_path(&state.0.config.files_dir, &rel) {
            let _ = tokio::fs::remove_file(&path).await;
            if let Some(parent) = path.parent() {
                prune_empty_upload_dir(parent).await;
            }
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/{id}/revisions", tag = "wiki", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Wiki Page ID")),
    responses((status = 200, body = Vec<WikiRevisionDto>))
)]
pub async fn list_wiki_revisions(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(page_id): Path<i64>,
) -> ApiResult<Json<Vec<WikiRevisionDto>>> {
    let _ = authorize_wiki_page(&state.0.pool, &auth, page_id, Permission::ViewWikiPages).await?;
    let rows = WikiRepo::list_revisions(&state.0.pool, auth.org_id, page_id).await?;
    Ok(Json(rows.into_iter().map(WikiRevisionDto::from).collect()))
}

#[utoipa::path(
    get, path = "/{id}/revisions/{version}", tag = "wiki", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Wiki Page ID"),
        ("version" = i32, Path, description = "Revision version number")
    ),
    responses((status = 200, body = WikiRevisionDto))
)]
pub async fn get_wiki_revision(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((page_id, version)): Path<(i64, i32)>,
) -> ApiResult<Json<WikiRevisionDto>> {
    let _ = authorize_wiki_page(&state.0.pool, &auth, page_id, Permission::ViewWikiPages).await?;
    let row = WikiRepo::get_revision(&state.0.pool, auth.org_id, page_id, version)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WikiRevision",
        }))?;
    Ok(Json(WikiRevisionDto::from(row)))
}

#[utoipa::path(
    get, path = "/{id}/diff", tag = "wiki", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Wiki Page ID"),
        ("from" = Option<i32>, Query, description = "Source version"),
        ("to" = Option<i32>, Query, description = "Target version")
    ),
    responses((status = 200, body = WikiDiffDto))
)]
pub async fn diff_wiki_revisions(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(page_id): Path<i64>,
    Query(query): Query<DiffQuery>,
) -> ApiResult<Json<WikiDiffDto>> {
    let (_, _, page) =
        authorize_wiki_page(&state.0.pool, &auth, page_id, Permission::ViewWikiPages).await?;

    let to_ver = query.to.unwrap_or(page.version);
    let from_ver = query.from.unwrap_or_else(|| (to_ver - 1).max(1));
    if from_ver < 1 || to_ver < 1 {
        return Err(ApiError(CoreError::validation(
            "Revision versions must be >= 1",
        )));
    }

    let from_rev = WikiRepo::get_revision(&state.0.pool, auth.org_id, page_id, from_ver)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WikiRevision",
        }))?;
    let to_rev = WikiRepo::get_revision(&state.0.pool, auth.org_id, page_id, to_ver)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WikiRevision",
        }))?;

    let diff = compute_unified_diff(&from_rev.text, &to_rev.text, 3);
    Ok(Json(WikiDiffDto {
        page_id,
        from_version: from_ver,
        to_version: to_ver,
        additions: diff.additions,
        deletions: diff.deletions,
        unified_diff: diff.unified_text,
        hunks: diff.hunks,
        from_content: from_rev.text,
        to_content: to_rev.text,
    }))
}

#[utoipa::path(
    get, path = "/{id}/attachments", tag = "wiki", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Wiki Page ID")),
    responses((status = 200, body = Vec<AttachmentDto>))
)]
pub async fn list_wiki_attachments(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(page_id): Path<i64>,
) -> ApiResult<Json<Vec<AttachmentDto>>> {
    let _ = authorize_wiki_page(&state.0.pool, &auth, page_id, Permission::ViewWikiPages).await?;
    let rows =
        AttachmentRepo::list_for_container(&state.0.pool, auth.org_id, "WikiPage", page_id).await?;
    Ok(Json(rows.into_iter().map(AttachmentDto::from).collect()))
}

#[utoipa::path(
    post, path = "/{id}/attachments", tag = "wiki", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Wiki Page ID")),
    responses((status = 201, body = AttachmentDto))
)]
pub async fn upload_wiki_attachment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(page_id): Path<i64>,
    multipart: Multipart,
) -> ApiResult<(StatusCode, Json<AttachmentDto>)> {
    let (_, perms, page) =
        authorize_wiki_page(&state.0.pool, &auth, page_id, Permission::EditWikiPages).await?;
    if !auth.is_admin && !perms.contains(Permission::AddAttachments) {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: add_attachments".into(),
        )));
    }
    if page.protected && !auth.is_admin && !perms.contains(Permission::ProtectWikiPages) {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: protect_wiki_pages".into(),
        )));
    }

    let created = save_multipart_attachment(
        &state,
        auth.org_id,
        auth.user_id,
        "WikiPage",
        page_id,
        "wiki",
        multipart,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(AttachmentDto::from(created))))
}

#[utoipa::path(
    delete, path = "/{id}/attachments/{attachment_id}", tag = "wiki", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Wiki Page ID"),
        ("attachment_id" = i64, Path, description = "Attachment ID")
    ),
    responses((status = 204))
)]
pub async fn delete_wiki_attachment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((page_id, attachment_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let (_, perms, page) =
        authorize_wiki_page(&state.0.pool, &auth, page_id, Permission::EditWikiPages).await?;
    if !auth.is_admin && !perms.contains(Permission::DeleteAttachments) {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: delete_attachments".into(),
        )));
    }
    if page.protected && !auth.is_admin && !perms.contains(Permission::ProtectWikiPages) {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: protect_wiki_pages".into(),
        )));
    }

    let deleted = AttachmentRepo::delete_for_container(
        &state.0.pool,
        auth.org_id,
        "WikiPage",
        page_id,
        attachment_id,
    )
    .await?;
    if let Some(path) = resolve_safe_attachment_path(&state.0.config.files_dir, &deleted.disk_path) {
        let _ = tokio::fs::remove_file(&path).await;
        if let Some(parent) = path.parent() {
            prune_empty_upload_dir(parent).await;
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

pub fn project_scoped_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_project_wiki_pages, create_project_wiki_page))
        .routes(routes!(get_project_wiki_page_by_slug))
        .routes(routes!(resolve_project_wiki_macros))
}

pub fn pages_router() -> OpenApiRouter<AppState> {
    let upload_router = OpenApiRouter::new()
        .routes(routes!(list_wiki_attachments, upload_wiki_attachment))
        .layer(DefaultBodyLimit::max(100 * 1024 * 1024));

    OpenApiRouter::new()
        .routes(routes!(get_wiki_page, update_wiki_page, delete_wiki_page))
        .routes(routes!(list_wiki_revisions))
        .routes(routes!(get_wiki_revision))
        .routes(routes!(diff_wiki_revisions))
        .merge(upload_router)
        .routes(routes!(delete_wiki_attachment))
}
