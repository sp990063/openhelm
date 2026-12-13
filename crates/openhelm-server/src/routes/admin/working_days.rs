use crate::error::{ApiError, ApiResult};
use crate::extractors::{AdminUser, AuthUser};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, NaiveDate, Utc};
use openhelm_core::{validate_pg_date, CoreError, ValidationFieldError};
use openhelm_db::{NonWorkingDayRow, WorkingDaysRepo, WorkingDaysRow};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct WeekDayDto {
    pub day: u8,
    pub name: &'static str,
    pub working: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkingDaysDto {
    pub working_days: Vec<u8>,
    pub days: Vec<WeekDayDto>,
}

fn build_days_list(row: &WorkingDaysRow) -> Vec<WeekDayDto> {
    vec![
        WeekDayDto {
            day: 1,
            name: "monday",
            working: row.monday,
        },
        WeekDayDto {
            day: 2,
            name: "tuesday",
            working: row.tuesday,
        },
        WeekDayDto {
            day: 3,
            name: "wednesday",
            working: row.wednesday,
        },
        WeekDayDto {
            day: 4,
            name: "thursday",
            working: row.thursday,
        },
        WeekDayDto {
            day: 5,
            name: "friday",
            working: row.friday,
        },
        WeekDayDto {
            day: 6,
            name: "saturday",
            working: row.saturday,
        },
        WeekDayDto {
            day: 7,
            name: "sunday",
            working: row.sunday,
        },
    ]
}

impl From<WorkingDaysRow> for WorkingDaysDto {
    fn from(row: WorkingDaysRow) -> Self {
        let working_days = row.to_iso_weekdays();
        let days = build_days_list(&row);
        Self { working_days, days }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateWorkingDaysRequest {
    pub working_days: Vec<u8>,
    pub reschedule_affected: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UpdateWorkingDaysResponse {
    #[serde(flatten)]
    pub config: WorkingDaysDto,
    pub rescheduled_work_package_ids: Vec<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NonWorkingDayDto {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub date: NaiveDate,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<NonWorkingDayRow> for NonWorkingDayDto {
    fn from(r: NonWorkingDayRow) -> Self {
        Self {
            id: r.id,
            org_id: r.org_id,
            name: r.name,
            date: r.date,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateNonWorkingDayRequest {
    pub date: NaiveDate,
    pub name: String,
    pub reschedule_affected: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NonWorkingDayMutationResponse {
    #[serde(flatten)]
    pub day: NonWorkingDayDto,
    pub rescheduled_work_package_ids: Vec<i64>,
}

#[derive(Debug, Deserialize)]
pub struct ListNonWorkingDaysQuery {
    pub year: Option<i32>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
}

fn resolve_non_working_day_range(
    q: &ListNonWorkingDaysQuery,
) -> ApiResult<(Option<NaiveDate>, Option<NaiveDate>)> {
    if let Some(d) = q.from {
        validate_pg_date(d, "from")?;
    }
    if let Some(d) = q.to {
        validate_pg_date(d, "to")?;
    }
    let (year_from, year_to) = match q.year {
        Some(y) => {
            let start = NaiveDate::from_ymd_opt(y, 1, 1).ok_or_else(|| {
                ApiError(CoreError::validation_with_details(
                    "year is out of range",
                    vec![ValidationFieldError {
                        field: "year".to_string(),
                        message: "year is out of valid date range".to_string(),
                    }],
                ))
            })?;
            let end = NaiveDate::from_ymd_opt(y, 12, 31).ok_or_else(|| {
                ApiError(CoreError::validation_with_details(
                    "year is out of range",
                    vec![ValidationFieldError {
                        field: "year".to_string(),
                        message: "year is out of valid date range".to_string(),
                    }],
                ))
            })?;
            validate_pg_date(start, "year")?;
            validate_pg_date(end, "year")?;
            (Some(start), Some(end))
        }
        None => (None, None),
    };
    Ok((q.from.or(year_from), q.to.or(year_to)))
}

#[derive(Debug, Deserialize)]
pub struct DeleteNonWorkingDayQuery {
    pub reschedule_affected: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkingCalendarConfigDto {
    pub working_days: Vec<u8>,
    pub days: Vec<WeekDayDto>,
    pub non_working_days: Vec<NonWorkingDayDto>,
}

#[utoipa::path(
    get, path = "/working-days", tag = "admin-working-days", security(("bearer_auth" = [])),
    responses((status = 200, body = WorkingDaysDto))
)]
pub async fn get_admin_working_days(
    State(state): State<AppState>,
    AdminUser(auth): AdminUser,
) -> ApiResult<Json<WorkingDaysDto>> {
    let row = WorkingDaysRepo::get_working_days(&state.0.pool, auth.org_id).await?;
    Ok(Json(WorkingDaysDto::from(row)))
}

#[utoipa::path(
    put, path = "/working-days", tag = "admin-working-days", security(("bearer_auth" = [])),
    request_body = UpdateWorkingDaysRequest,
    responses((status = 200, body = UpdateWorkingDaysResponse), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn update_admin_working_days(
    State(state): State<AppState>,
    AdminUser(auth): AdminUser,
    Json(req): Json<UpdateWorkingDaysRequest>,
) -> ApiResult<Json<UpdateWorkingDaysResponse>> {
    let (row, rescheduled) = WorkingDaysRepo::update_working_days(
        &state.0.pool,
        auth.org_id,
        auth.user_id,
        &req.working_days,
        req.reschedule_affected.unwrap_or(true),
    )
    .await?;
    Ok(Json(UpdateWorkingDaysResponse {
        config: WorkingDaysDto::from(row),
        rescheduled_work_package_ids: rescheduled,
    }))
}

#[utoipa::path(
    get, path = "/non-working-days", tag = "admin-working-days", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<NonWorkingDayDto>))
)]
pub async fn list_admin_non_working_days(
    State(state): State<AppState>,
    AdminUser(auth): AdminUser,
    Query(q): Query<ListNonWorkingDaysQuery>,
) -> ApiResult<Json<Vec<NonWorkingDayDto>>> {
    let (from, to) = resolve_non_working_day_range(&q)?;
    let rows = WorkingDaysRepo::list_non_working_days(&state.0.pool, auth.org_id, from, to).await?;
    Ok(Json(rows.into_iter().map(NonWorkingDayDto::from).collect()))
}

#[utoipa::path(
    post, path = "/non-working-days", tag = "admin-working-days", security(("bearer_auth" = [])),
    request_body = CreateNonWorkingDayRequest,
    responses((status = 201, body = NonWorkingDayMutationResponse), (status = 409, body = openhelm_core::ErrorResponse), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn create_admin_non_working_day(
    State(state): State<AppState>,
    AdminUser(auth): AdminUser,
    Json(req): Json<CreateNonWorkingDayRequest>,
) -> ApiResult<(StatusCode, Json<NonWorkingDayMutationResponse>)> {
    validate_pg_date(req.date, "date")?;
    let (row, rescheduled) = WorkingDaysRepo::create_non_working_day(
        &state.0.pool,
        auth.org_id,
        auth.user_id,
        &req.name,
        req.date,
        req.reschedule_affected.unwrap_or(true),
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(NonWorkingDayMutationResponse {
            day: NonWorkingDayDto::from(row),
            rescheduled_work_package_ids: rescheduled,
        }),
    ))
}

#[utoipa::path(
    delete, path = "/non-working-days/{id}", tag = "admin-working-days", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Non-working day ID")),
    responses((status = 204), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn delete_admin_non_working_day(
    State(state): State<AppState>,
    AdminUser(auth): AdminUser,
    Path(id): Path<i64>,
    Query(q): Query<DeleteNonWorkingDayQuery>,
) -> ApiResult<StatusCode> {
    WorkingDaysRepo::delete_non_working_day(
        &state.0.pool,
        auth.org_id,
        auth.user_id,
        id,
        q.reschedule_affected.unwrap_or(true),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/working-days", tag = "working-days", security(("bearer_auth" = [])),
    responses((status = 200, body = WorkingCalendarConfigDto))
)]
pub async fn get_org_working_calendar(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ListNonWorkingDaysQuery>,
) -> ApiResult<Json<WorkingCalendarConfigDto>> {
    let (from, to) = resolve_non_working_day_range(&q)?;
    let wd = WorkingDaysRepo::get_working_days(&state.0.pool, auth.org_id).await?;
    let holidays =
        WorkingDaysRepo::list_non_working_days(&state.0.pool, auth.org_id, from, to).await?;
    let dto = WorkingDaysDto::from(wd);
    Ok(Json(WorkingCalendarConfigDto {
        working_days: dto.working_days,
        days: dto.days,
        non_working_days: holidays.into_iter().map(NonWorkingDayDto::from).collect(),
    }))
}

pub fn admin_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_admin_working_days, update_admin_working_days))
        .routes(routes!(
            list_admin_non_working_days,
            create_admin_non_working_day
        ))
        .routes(routes!(delete_admin_non_working_day))
}

pub fn public_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(get_org_working_calendar))
}
