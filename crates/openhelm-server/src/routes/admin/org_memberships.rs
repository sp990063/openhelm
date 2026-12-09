use crate::error::{ApiError, ApiResult};
use crate::extractors::AdminUser;
use crate::state::AppState;
use axum::body::Bytes;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header::CONTENT_TYPE, HeaderMap, StatusCode};
use axum::Json;
use chrono::{DateTime, Utc};
use openhelm_core::CoreError;
use openhelm_db::{
    detect_supervisor_cycle, ApprovalDelegationRepo, ApprovalDelegationRow,
    ApprovalDelegationViewRow, BatchOrgMembershipResult, CreateApprovalDelegation,
    OrgMembershipFilter, OrgMembershipRepo, OrgMembershipViewRow, PageParams, UpsertOrgMembership,
    UserRepo,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct OrgMembershipDto {
    pub id: Option<i64>,
    pub org_id: i64,
    pub user_id: i64,
    pub login: String,
    pub firstname: String,
    pub lastname: String,
    pub email: String,
    pub department: Option<String>,
    pub job_title: Option<String>,
    pub employee_code: Option<String>,
    pub supervisor_user_id: Option<i64>,
    pub supervisor_login: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl From<OrgMembershipViewRow> for OrgMembershipDto {
    fn from(r: OrgMembershipViewRow) -> Self {
        Self {
            id: r.id,
            org_id: r.org_id,
            user_id: r.user_id,
            login: r.login,
            firstname: r.firstname,
            lastname: r.lastname,
            email: r.mail,
            department: r.department,
            job_title: r.job_title,
            employee_code: r.employee_code,
            supervisor_user_id: r.supervisor_user_id,
            supervisor_login: r.supervisor_login,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PagedOrgMembershipsDto {
    pub items: Vec<OrgMembershipDto>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Deserialize)]
pub struct ListOrgMembershipsQuery {
    pub department: Option<String>,
    pub q: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct OrgMembershipItemRequest {
    pub user_id: i64,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub supervisor_user_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub department: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub job_title: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub employee_code: Option<Option<String>>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(untagged)]
pub enum UpsertOrgMembershipsRequest {
    Batch { items: Vec<OrgMembershipItemRequest> },
    Single(OrgMembershipItemRequest),
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BatchOrgMembershipResultDto {
    pub total_rows: usize,
    pub created: usize,
    pub updated: usize,
    pub errors: Vec<CsvRowErrorDto>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CsvRowErrorDto {
    pub row: usize,
    pub column: String,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ApprovalDelegationDto {
    pub id: i64,
    pub org_id: i64,
    pub delegator_id: i64,
    pub delegator_login: Option<String>,
    pub delegate_id: i64,
    pub delegate_login: Option<String>,
    pub project_id: Option<i64>,
    pub valid_from: DateTime<Utc>,
    pub valid_until: DateTime<Utc>,
    pub reason: Option<String>,
    pub active: bool,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
}

impl From<ApprovalDelegationViewRow> for ApprovalDelegationDto {
    fn from(r: ApprovalDelegationViewRow) -> Self {
        Self {
            id: r.id,
            org_id: r.org_id,
            delegator_id: r.delegator_id,
            delegator_login: Some(r.delegator_login),
            delegate_id: r.delegate_id,
            delegate_login: Some(r.delegate_login),
            project_id: r.project_id,
            valid_from: r.valid_from,
            valid_until: r.valid_until,
            reason: r.reason,
            active: r.active,
            created_by: r.created_by,
            created_at: r.created_at,
        }
    }
}

impl From<ApprovalDelegationRow> for ApprovalDelegationDto {
    fn from(r: ApprovalDelegationRow) -> Self {
        Self {
            id: r.id,
            org_id: r.org_id,
            delegator_id: r.delegator_id,
            delegator_login: None,
            delegate_id: r.delegate_id,
            delegate_login: None,
            project_id: r.project_id,
            valid_from: r.valid_from,
            valid_until: r.valid_until,
            reason: r.reason,
            active: r.active,
            created_by: r.created_by,
            created_at: r.created_at,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ListDelegationsQuery {
    pub delegator_id: Option<i64>,
    pub active_only: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateApprovalDelegationRequest {
    pub delegator_id: i64,
    pub delegate_id: i64,
    pub project_id: Option<i64>,
    pub valid_from: DateTime<Utc>,
    pub valid_until: DateTime<Utc>,
    pub reason: Option<String>,
}

#[utoipa::path(
    get,
    path = "/org-memberships",
    tag = "admin-org",
    security(("bearer_auth" = [])),
    responses((status = 200, body = PagedOrgMembershipsDto))
)]
pub async fn list_org_memberships(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Query(query): Query<ListOrgMembershipsQuery>,
) -> ApiResult<Json<PagedOrgMembershipsDto>> {
    let res = OrgMembershipRepo::list(
        &state.0.pool,
        admin.org_id,
        OrgMembershipFilter {
            department: query.department,
            q: query.q,
        },
        PageParams {
            page: query.page.unwrap_or(1),
            page_size: query.page_size.unwrap_or(50),
        },
    )
    .await?;

    Ok(Json(PagedOrgMembershipsDto {
        items: res.items.into_iter().map(OrgMembershipDto::from).collect(),
        total: res.total,
        page: res.page,
        page_size: res.page_size,
    }))
}

async fn apply_org_membership_upsert(
    state: &AppState,
    org_id: i64,
    req: UpsertOrgMembershipsRequest,
) -> ApiResult<Json<BatchOrgMembershipResultDto>> {
    let items: Vec<UpsertOrgMembership> = match req {
        UpsertOrgMembershipsRequest::Batch { items } => items,
        UpsertOrgMembershipsRequest::Single(one) => vec![one],
    }
    .into_iter()
    .map(|i| UpsertOrgMembership {
        user_id: i.user_id,
        supervisor_user_id: i.supervisor_user_id,
        department: i.department,
        job_title: i.job_title,
        employee_code: i.employee_code,
    })
    .collect();

    let BatchOrgMembershipResult {
        total_rows,
        created,
        updated,
    } = OrgMembershipRepo::batch_upsert_tx(&state.0.pool, org_id, &items).await?;

    Ok(Json(BatchOrgMembershipResultDto {
        total_rows,
        created,
        updated,
        errors: vec![],
    }))
}

#[utoipa::path(
    put,
    path = "/org-memberships",
    tag = "admin-org",
    security(("bearer_auth" = [])),
    request_body = UpsertOrgMembershipsRequest,
    responses(
        (status = 200, body = BatchOrgMembershipResultDto),
        (status = 422, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn put_org_memberships(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<UpsertOrgMembershipsRequest>,
) -> ApiResult<Json<BatchOrgMembershipResultDto>> {
    apply_org_membership_upsert(&state, admin.org_id, req).await
}

#[utoipa::path(
    post,
    path = "/org-memberships",
    tag = "admin-org",
    security(("bearer_auth" = [])),
    request_body = UpsertOrgMembershipsRequest,
    responses(
        (status = 200, body = BatchOrgMembershipResultDto),
        (status = 422, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn post_org_memberships(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<UpsertOrgMembershipsRequest>,
) -> ApiResult<Json<BatchOrgMembershipResultDto>> {
    apply_org_membership_upsert(&state, admin.org_id, req).await
}

#[utoipa::path(
    post,
    path = "/org-memberships/import-csv",
    tag = "admin-org",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, body = BatchOrgMembershipResultDto),
        (status = 422, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn import_org_memberships_csv(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    headers: HeaderMap,
    request: axum::extract::Request,
) -> ApiResult<Json<BatchOrgMembershipResultDto>> {
    let ct = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let raw_bytes: Vec<u8> = if ct.starts_with("multipart/form-data") {
        let mut multipart =
            <Multipart as axum::extract::FromRequest<()>>::from_request(request, &())
                .await
                .map_err(|e| ApiError(CoreError::BadRequest(format!("Invalid multipart body: {e}"))))?;
        let mut found: Option<Vec<u8>> = None;
        while let Some(field) = multipart
            .next_field()
            .await
            .map_err(|e| ApiError(CoreError::BadRequest(format!("Multipart read failed: {e}"))))?
        {
            let is_file = field.name() == Some("file");
            if is_file || found.is_none() {
                let data = field
                    .bytes()
                    .await
                    .map_err(|e| ApiError(CoreError::BadRequest(format!("Field read failed: {e}"))))?;
                found = Some(data.to_vec());
                if is_file {
                    break;
                }
            }
        }
        found.ok_or_else(|| ApiError(CoreError::validation("Missing CSV file field")))?
    } else {
        let bytes = <Bytes as axum::extract::FromRequest<()>>::from_request(request, &())
            .await
            .map_err(|e| ApiError(CoreError::BadRequest(format!("Invalid request body: {e}"))))?;
        bytes.to_vec()
    };

    let text = std::str::from_utf8(&raw_bytes)
        .map_err(|_| ApiError(CoreError::validation("CSV payload must be valid UTF-8")))?
        .trim_start_matches('\u{feff}');

    if text.trim().is_empty() {
        return Err(ApiError(CoreError::validation("CSV payload is empty")));
    }

    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .flexible(false)
        .from_reader(text.as_bytes());

    let headers_rec = reader
        .headers()
        .map_err(|e| ApiError(CoreError::validation(format!("Invalid CSV headers: {e}"))))?
        .clone();

    let col_idx = |names: &[&str]| -> Option<usize> {
        headers_rec
            .iter()
            .position(|h| names.iter().any(|n| h.trim().eq_ignore_ascii_case(n)))
    };

    let idx_user_id = col_idx(&["user_id"]);
    let idx_login = col_idx(&["login", "user_login"]);
    let idx_email = col_idx(&["email", "mail", "user_email"]);
    let idx_dept = col_idx(&["department"]);
    let idx_title = col_idx(&["job_title"]);
    let idx_emp_code = col_idx(&["employee_code"]);
    let idx_sup_id = col_idx(&["supervisor_user_id"]);
    let idx_sup_login = col_idx(&["supervisor_login"]);
    let idx_sup_email = col_idx(&["supervisor_email"]);

    if idx_user_id.is_none() && idx_login.is_none() && idx_email.is_none() {
        return Err(ApiError(CoreError::validation(
            "CSV must include at least one identity column: login, email, or user_id",
        )));
    }

    let (by_login, by_email, id_to_login) =
        UserRepo::resolve_ids_by_logins_or_emails(&state.0.pool, admin.org_id).await?;

    let mut errors: Vec<openhelm_core::ValidationFieldError> = Vec::new();
    let mut parsed_items: Vec<UpsertOrgMembership> = Vec::new();

    for (i, rec_res) in reader.records().enumerate() {
        let row_num = i + 2; // 1-based including header
        let rec = match rec_res {
            Ok(r) => r,
            Err(e) => {
                errors.push(openhelm_core::ValidationFieldError {
                    field: format!("row_{row_num}"),
                    message: format!("CSV parse error: {e}"),
                });
                continue;
            }
        };

        let get_col = |idx: Option<usize>| -> Option<String> {
            idx.and_then(|c| rec.get(c))
                .map(|s| s.trim().to_string())
        };

        let resolved_user_id = if let Some(uid_str) = get_col(idx_user_id).filter(|s| !s.is_empty()) {
            match uid_str.parse::<i64>() {
                Ok(uid) if id_to_login.contains_key(&uid) => Some(uid),
                _ => {
                    errors.push(openhelm_core::ValidationFieldError {
                        field: format!("row_{row_num}.user_id"),
                        message: format!("User ID '{uid_str}' not found in organization"),
                    });
                    None
                }
            }
        } else if let Some(login_val) = get_col(idx_login).filter(|s| !s.is_empty()) {
            match by_login.get(&login_val.to_lowercase()) {
                Some(&uid) => Some(uid),
                None => {
                    errors.push(openhelm_core::ValidationFieldError {
                        field: format!("row_{row_num}.login"),
                        message: format!("User login '{login_val}' not found in organization"),
                    });
                    None
                }
            }
        } else if let Some(mail_val) = get_col(idx_email).filter(|s| !s.is_empty()) {
            match by_email.get(&mail_val.to_lowercase()) {
                Some(&uid) => Some(uid),
                None => {
                    errors.push(openhelm_core::ValidationFieldError {
                        field: format!("row_{row_num}.email"),
                        message: format!("User email '{mail_val}' not found in organization"),
                    });
                    None
                }
            }
        } else {
            errors.push(openhelm_core::ValidationFieldError {
                field: format!("row_{row_num}"),
                message: "Missing user identifier".into(),
            });
            None
        };

        let has_sup_col = idx_sup_id.is_some() || idx_sup_login.is_some() || idx_sup_email.is_some();
        let supervisor_user_id: Option<Option<i64>> = if !has_sup_col {
            None
        } else if let Some(sid_str) = get_col(idx_sup_id).filter(|s| !s.is_empty()) {
            match sid_str.parse::<i64>() {
                Ok(sid) if id_to_login.contains_key(&sid) => Some(Some(sid)),
                _ => {
                    errors.push(openhelm_core::ValidationFieldError {
                        field: format!("row_{row_num}.supervisor_user_id"),
                        message: format!(
                            "Supervisor ID '{sid_str}' not found in organization"
                        ),
                    });
                    None
                }
            }
        } else if let Some(slogin) = get_col(idx_sup_login).filter(|s| !s.is_empty()) {
            match by_login.get(&slogin.to_lowercase()) {
                Some(&sid) => Some(Some(sid)),
                None => {
                    errors.push(openhelm_core::ValidationFieldError {
                        field: format!("row_{row_num}.supervisor_login"),
                        message: format!(
                            "Supervisor login '{slogin}' not found in organization"
                        ),
                    });
                    None
                }
            }
        } else if let Some(smail) = get_col(idx_sup_email).filter(|s| !s.is_empty()) {
            match by_email.get(&smail.to_lowercase()) {
                Some(&sid) => Some(Some(sid)),
                None => {
                    errors.push(openhelm_core::ValidationFieldError {
                        field: format!("row_{row_num}.supervisor_email"),
                        message: format!(
                            "Supervisor email '{smail}' not found in organization"
                        ),
                    });
                    None
                }
            }
        } else {
            Some(None)
        };

        if let Some(uid) = resolved_user_id {
            if let Some(Some(sid)) = supervisor_user_id {
                if sid == uid {
                    errors.push(openhelm_core::ValidationFieldError {
                        field: format!("row_{row_num}.supervisor"),
                        message: "User cannot supervise themselves".into(),
                    });
                }
            }

            parsed_items.push(UpsertOrgMembership {
                user_id: uid,
                supervisor_user_id,
                department: idx_dept.map(|c| {
                    let v = rec.get(c).unwrap_or("").trim().to_string();
                    if v.is_empty() { None } else { Some(v) }
                }),
                job_title: idx_title.map(|c| {
                    let v = rec.get(c).unwrap_or("").trim().to_string();
                    if v.is_empty() { None } else { Some(v) }
                }),
                employee_code: idx_emp_code.map(|c| {
                    let v = rec.get(c).unwrap_or("").trim().to_string();
                    if v.is_empty() { None } else { Some(v) }
                }),
            });
        }
    }

    if !errors.is_empty() {
        return Err(ApiError(CoreError::validation_with_details(
            "CSV validation failed",
            errors,
        )));
    }

    // Cycle check across existing + CSV edges before DB transaction
    let existing_edges =
        OrgMembershipRepo::list_all_supervisor_edges(&state.0.pool, admin.org_id).await?;
    let mut graph: HashMap<i64, Option<i64>> = existing_edges.into_iter().collect();
    for item in &parsed_items {
        if let Some(sup) = item.supervisor_user_id {
            graph.insert(item.user_id, sup);
        }
    }
    if let Some(cycle) = detect_supervisor_cycle(&graph) {
        let names = cycle
            .iter()
            .map(|id| id_to_login.get(id).cloned().unwrap_or_else(|| id.to_string()))
            .collect::<Vec<_>>()
            .join(" -> ");
        return Err(ApiError(CoreError::validation_with_details(
            format!("Supervisor hierarchy cycle detected: {names}"),
            vec![openhelm_core::ValidationFieldError {
                field: "supervisor".into(),
                message: format!("Cycle detected: {names}"),
            }],
        )));
    }

    let res = OrgMembershipRepo::batch_upsert_tx(&state.0.pool, admin.org_id, &parsed_items).await?;
    Ok(Json(BatchOrgMembershipResultDto {
        total_rows: res.total_rows,
        created: res.created,
        updated: res.updated,
        errors: vec![],
    }))
}

#[utoipa::path(
    get,
    path = "/approval-delegations",
    tag = "admin-org",
    security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<ApprovalDelegationDto>))
)]
pub async fn list_approval_delegations(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Query(query): Query<ListDelegationsQuery>,
) -> ApiResult<Json<Vec<ApprovalDelegationDto>>> {
    let rows = ApprovalDelegationRepo::list(
        &state.0.pool,
        admin.org_id,
        query.delegator_id,
        query.active_only.unwrap_or(false),
    )
    .await?;
    Ok(Json(
        rows.into_iter().map(ApprovalDelegationDto::from).collect(),
    ))
}

#[utoipa::path(
    post,
    path = "/approval-delegations",
    tag = "admin-org",
    security(("bearer_auth" = [])),
    request_body = CreateApprovalDelegationRequest,
    responses(
        (status = 201, body = ApprovalDelegationDto),
        (status = 422, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn create_approval_delegation(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<CreateApprovalDelegationRequest>,
) -> ApiResult<(StatusCode, Json<ApprovalDelegationDto>)> {
    let row = ApprovalDelegationRepo::create(
        &state.0.pool,
        admin.org_id,
        CreateApprovalDelegation {
            delegator_id: req.delegator_id,
            delegate_id: req.delegate_id,
            project_id: req.project_id,
            valid_from: req.valid_from,
            valid_until: req.valid_until,
            reason: req.reason,
            created_by: Some(admin.user_id),
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(ApprovalDelegationDto::from(row))))
}

#[utoipa::path(
    delete,
    path = "/approval-delegations/{id}",
    tag = "admin-org",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Delegation ID")),
    responses(
        (status = 204, description = "Delegation deleted"),
        (status = 404, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn delete_approval_delegation(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    ApprovalDelegationRepo::delete(&state.0.pool, admin.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(
            list_org_memberships,
            put_org_memberships,
            post_org_memberships
        ))
        .routes(routes!(import_org_memberships_csv))
        .routes(routes!(list_approval_delegations, create_approval_delegation))
        .routes(routes!(delete_approval_delegation))
}
