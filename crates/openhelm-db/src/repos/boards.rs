use crate::{
    CustomFieldRepo, DbError, ProjectRbacRepo, UpdateWorkPackage, WorkPackageHydratedRow,
    WorkPackageQueryEngine, WorkPackageRepo, WpFilterSpec, WpQueryParams, LOCK_NS_BOARDS,
};
use chrono::{DateTime, Utc};
use openhelm_core::{
    validate_board_mode_config, BoardMode, CoreError, CustomFieldFormat, Permission,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, PgPool};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct BoardRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub sprint_id: Option<i64>,
    pub name: String,
    pub board_mode: String,
    pub custom_field_id: Option<i64>,
    pub filters: Value,
    pub options: Value,
    pub position: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct BoardSummaryRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub project_identifier: String,
    pub project_name: String,
    pub sprint_id: Option<i64>,
    pub name: String,
    pub board_mode: String,
    pub custom_field_id: Option<i64>,
    pub custom_field_name: Option<String>,
    pub custom_field_key: Option<String>,
    pub filters: Value,
    pub options: Value,
    pub position: i32,
    pub column_count: i64,
    pub card_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct BoardColumnRow {
    pub id: i64,
    pub org_id: i64,
    pub board_id: i64,
    pub name: String,
    pub match_value: Option<Value>,
    pub color: Option<String>,
    pub position: i32,
    pub wip_limit: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct BoardCardRow {
    pub id: i64,
    pub org_id: i64,
    pub board_id: i64,
    pub column_id: Option<i64>,
    pub work_package_id: i64,
    pub position: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct BoardCardHydrated {
    pub work_package: WorkPackageHydratedRow,
    pub column_id: i64,
    pub position: i32,
    pub has_pending_approval: bool,
}

#[derive(Debug, Clone)]
pub struct BoardColumnHydrated {
    pub column: BoardColumnRow,
    pub cards: Vec<BoardCardHydrated>,
}

#[derive(Debug, Clone)]
pub struct BoardDetailHydrated {
    pub board: BoardSummaryRow,
    pub columns: Vec<BoardColumnHydrated>,
}

#[derive(Debug, Clone)]
pub struct CreateBoardColumn {
    pub name: String,
    pub match_value: Option<Value>,
    pub color: Option<String>,
    pub position: Option<i32>,
    pub wip_limit: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct CreateBoard {
    pub project_id: i64,
    pub sprint_id: Option<i64>,
    pub name: String,
    pub board_mode: BoardMode,
    pub custom_field_id: Option<i64>,
    pub filters: Value,
    pub options: Value,
    pub columns: Option<Vec<CreateBoardColumn>>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateBoard {
    pub name: Option<String>,
    pub sprint_id: Option<Option<i64>>,
    pub filters: Option<Value>,
    pub options: Option<Value>,
    pub position: Option<i32>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateBoardColumn {
    pub name: Option<String>,
    pub color: Option<Option<String>>,
    pub wip_limit: Option<Option<i32>>,
    pub position: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct MoveBoardCardInput {
    pub work_package_id: i64,
    pub target_column_id: i64,
    pub target_position: Option<i32>,
    pub lock_version: Option<i32>,
    pub initiate_approval: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct MoveBoardCardOutcome {
    pub board_id: i64,
    pub column_id: i64,
    pub position: i32,
    pub work_package: WorkPackageHydratedRow,
    pub approval_locked_initiated: bool,
}

async fn authorize_board_wp_scope(
    pool: &PgPool,
    org_id: i64,
    board: &BoardRow,
    wp_project_id: i64,
    actor_id: i64,
    is_admin: bool,
    required_wp_perm: Permission,
) -> Result<(), DbError> {
    if wp_project_id == board.project_id {
        return Ok(());
    }
    let include_subprojects = board.board_mode == BoardMode::Subproject.as_str()
        || board
            .options
            .get("include_subprojects")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

    let wp_proj = crate::ProjectRepo::get_by_id(pool, org_id, wp_project_id)
        .await?
        .ok_or(DbError::NotFound("Project"))?;
    if !wp_proj
        .enabled_modules
        .iter()
        .any(|m| m == "work_package_tracking")
    {
        return Err(DbError::Core(CoreError::Forbidden(
            "Module 'work_package_tracking' is disabled for work package project".into(),
        )));
    }
    if !is_admin {
        let wp_perms = ProjectRbacRepo::effective_permissions(
            pool,
            org_id,
            wp_proj.id,
            wp_proj.public,
            actor_id,
        )
        .await?;
        if !wp_perms.contains(required_wp_perm) {
            return Err(DbError::Core(CoreError::Forbidden(format!(
                "Missing required permission on work package project: {}",
                required_wp_perm.as_str()
            ))));
        }
    }
    if !include_subprojects {
        return Err(DbError::Validation(
            "Work package does not belong to board project".into(),
        ));
    }

    let is_descendant: bool = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM projects b
            INNER JOIN projects t ON t.org_id = b.org_id AND t.path <@ b.path
            WHERE b.org_id = $1 AND b.id = $2 AND t.id = $3
        )",
    )
    .bind(org_id)
    .bind(board.project_id)
    .bind(wp_project_id)
    .fetch_one(pool)
    .await?;
    if !is_descendant {
        return Err(DbError::Validation(
            "Work package is outside board project hierarchy".into(),
        ));
    }
    Ok(())
}

async fn normalize_cf_column_match_value(
    pool: &PgPool,
    org_id: i64,
    cf_id: i64,
    mv: Value,
) -> Result<Value, DbError> {
    if mv.is_null() {
        return Ok(Value::Null);
    }
    let cf = CustomFieldRepo::get_by_id(pool, org_id, cf_id)
        .await?
        .ok_or_else(|| DbError::Validation("Board custom field not found".into()))?;
    let fmt = CustomFieldFormat::try_from(cf.field.field_format.as_str())?;
    match fmt {
        CustomFieldFormat::List => {
            let s = mv.as_str().ok_or_else(|| {
                DbError::Validation("Expected string match_value for list custom field".into())
            })?;
            if !cf.options.is_empty() && !cf.options.iter().any(|o| o.value == s) {
                return Err(DbError::Validation(format!(
                    "Invalid list option '{s}' for custom field"
                )));
            }
            Ok(Value::String(s.to_string()))
        }
        CustomFieldFormat::Bool => {
            if let Some(b) = mv.as_bool() {
                Ok(Value::Bool(b))
            } else if let Some(s) = mv.as_str() {
                match s.trim().to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" => Ok(Value::Bool(true)),
                    "false" | "0" | "no" => Ok(Value::Bool(false)),
                    _ => Err(DbError::Validation(
                        "Expected boolean match_value for bool custom field".into(),
                    )),
                }
            } else {
                Err(DbError::Validation(
                    "Expected boolean match_value for bool custom field".into(),
                ))
            }
        }
        CustomFieldFormat::Int => {
            let n = mv
                .as_i64()
                .or_else(|| mv.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
                .ok_or_else(|| {
                    DbError::Validation("Expected integer match_value for int custom field".into())
                })?;
            Ok(json!(n))
        }
        CustomFieldFormat::User => {
            let uid = mv
                .as_i64()
                .or_else(|| mv.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
                .ok_or_else(|| {
                    DbError::Validation("Expected user ID match_value for user custom field".into())
                })?;
            let exists: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM users WHERE org_id = $1 AND id = $2 AND status <> 'deleted'",
            )
            .bind(org_id)
            .bind(uid)
            .fetch_optional(pool)
            .await?;
            if exists.is_none() {
                return Err(DbError::Validation(
                    "Invalid user id for custom field column".into(),
                ));
            }
            Ok(json!(uid))
        }
        CustomFieldFormat::Version => {
            let vid = mv
                .as_i64()
                .or_else(|| mv.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
                .ok_or_else(|| {
                    DbError::Validation(
                        "Expected version ID match_value for version custom field".into(),
                    )
                })?;
            let exists: Option<i64> =
                sqlx::query_scalar("SELECT id FROM versions WHERE org_id = $1 AND id = $2")
                    .bind(org_id)
                    .bind(vid)
                    .fetch_optional(pool)
                    .await?;
            if exists.is_none() {
                return Err(DbError::Validation(
                    "Invalid version id for custom field column".into(),
                ));
            }
            Ok(json!(vid))
        }
        CustomFieldFormat::String => {
            let s = mv.as_str().ok_or_else(|| {
                DbError::Validation("Expected string match_value for string custom field".into())
            })?;
            if s.trim().is_empty() {
                return Err(DbError::Validation(
                    "match_value string cannot be empty".into(),
                ));
            }
            Ok(Value::String(s.to_string()))
        }
        _ => Err(DbError::Validation(
            "Unsupported custom field format for board column".into(),
        )),
    }
}

fn match_value_to_json_str(v: Option<&Value>) -> Result<Option<String>, DbError> {
    match v {
        None => Ok(None),
        Some(val) => Ok(Some(serde_json::to_string(val).map_err(|e| {
            DbError::Validation(format!("Invalid match_value JSON: {e}"))
        })?)),
    }
}

fn parse_board_filters(raw: &Value) -> Vec<WpFilterSpec> {
    serde_json::from_value::<Vec<WpFilterSpec>>(raw.clone()).unwrap_or_default()
}

pub struct BoardRepo;

impl BoardRepo {
    pub async fn get_row_by_id(
        pool: &PgPool,
        org_id: i64,
        board_id: i64,
    ) -> Result<Option<BoardRow>, DbError> {
        let row = sqlx::query_as::<_, BoardRow>(
            "SELECT id, org_id, project_id, sprint_id, name, board_mode,
                    custom_field_id, filters, options, position, created_at, updated_at
             FROM boards
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(board_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn get_summary_by_id(
        pool: &PgPool,
        org_id: i64,
        board_id: i64,
    ) -> Result<Option<BoardSummaryRow>, DbError> {
        let row = sqlx::query_as::<_, BoardSummaryRow>(
            "SELECT b.id, b.org_id, b.project_id,
                    p.identifier AS project_identifier, p.name AS project_name,
                    b.sprint_id, b.name, b.board_mode,
                    b.custom_field_id, cf.name AS custom_field_name, cf.field_key AS custom_field_key,
                    b.filters, b.options, b.position,
                    (SELECT COUNT(*) FROM board_columns bc WHERE bc.org_id = b.org_id AND bc.board_id = b.id) AS column_count,
                    (SELECT COUNT(*) FROM board_cards bca WHERE bca.org_id = b.org_id AND bca.board_id = b.id) AS card_count,
                    b.created_at, b.updated_at
             FROM boards b
             INNER JOIN projects p ON p.org_id = b.org_id AND p.id = b.project_id
             LEFT JOIN custom_fields cf ON cf.org_id = b.org_id AND cf.id = b.custom_field_id
             WHERE b.org_id = $1 AND b.id = $2",
        )
        .bind(org_id)
        .bind(board_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn list_for_project(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
    ) -> Result<Vec<BoardSummaryRow>, DbError> {
        let rows = sqlx::query_as::<_, BoardSummaryRow>(
            "SELECT b.id, b.org_id, b.project_id,
                    p.identifier AS project_identifier, p.name AS project_name,
                    b.sprint_id, b.name, b.board_mode,
                    b.custom_field_id, cf.name AS custom_field_name, cf.field_key AS custom_field_key,
                    b.filters, b.options, b.position,
                    (SELECT COUNT(*) FROM board_columns bc WHERE bc.org_id = b.org_id AND bc.board_id = b.id) AS column_count,
                    (SELECT COUNT(*) FROM board_cards bca WHERE bca.org_id = b.org_id AND bca.board_id = b.id) AS card_count,
                    b.created_at, b.updated_at
             FROM boards b
             INNER JOIN projects p ON p.org_id = b.org_id AND p.id = b.project_id
             LEFT JOIN custom_fields cf ON cf.org_id = b.org_id AND cf.id = b.custom_field_id
             WHERE b.org_id = $1 AND b.project_id = $2
             ORDER BY b.position ASC, b.id ASC",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn list_visible_global(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        is_admin: bool,
    ) -> Result<Vec<BoardSummaryRow>, DbError> {
        let visible_projects = ProjectRbacRepo::list_visible_project_ids_for_modules(
            pool,
            org_id,
            user_id,
            is_admin,
            "view_work_packages",
            &["work_package_tracking", "boards"],
        )
        .await?;
        if visible_projects.is_empty() {
            return Ok(Vec::new());
        }

        let rows = sqlx::query_as::<_, BoardSummaryRow>(
            "SELECT b.id, b.org_id, b.project_id,
                    p.identifier AS project_identifier, p.name AS project_name,
                    b.sprint_id, b.name, b.board_mode,
                    b.custom_field_id, cf.name AS custom_field_name, cf.field_key AS custom_field_key,
                    b.filters, b.options, b.position,
                    (SELECT COUNT(*) FROM board_columns bc WHERE bc.org_id = b.org_id AND bc.board_id = b.id) AS column_count,
                    (SELECT COUNT(*) FROM board_cards bca WHERE bca.org_id = b.org_id AND bca.board_id = b.id) AS card_count,
                    b.created_at, b.updated_at
             FROM boards b
             INNER JOIN projects p ON p.org_id = b.org_id AND p.id = b.project_id
             LEFT JOIN custom_fields cf ON cf.org_id = b.org_id AND cf.id = b.custom_field_id
             WHERE b.org_id = $1 AND b.project_id = ANY($2)
             ORDER BY p.name ASC, b.position ASC, b.id ASC",
        )
        .bind(org_id)
        .bind(&visible_projects)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn list_columns(
        pool: &PgPool,
        org_id: i64,
        board_id: i64,
    ) -> Result<Vec<BoardColumnRow>, DbError> {
        let cols = sqlx::query_as::<_, BoardColumnRow>(
            "SELECT id, org_id, board_id, name, match_value, color, position, wip_limit, created_at, updated_at
             FROM board_columns
             WHERE org_id = $1 AND board_id = $2
             ORDER BY position ASC, id ASC",
        )
        .bind(org_id)
        .bind(board_id)
        .fetch_all(pool)
        .await?;
        Ok(cols)
    }

    pub async fn get_hydrated_by_id(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        is_admin: bool,
        board_id: i64,
    ) -> Result<Option<BoardDetailHydrated>, DbError> {
        let Some(mut summary) = Self::get_summary_by_id(pool, org_id, board_id).await? else {
            return Ok(None);
        };
        let columns = Self::list_columns(pool, org_id, board_id).await?;
        let board_cards = sqlx::query_as::<_, BoardCardRow>(
            "SELECT id, org_id, board_id, column_id, work_package_id, position, created_at, updated_at
             FROM board_cards
             WHERE org_id = $1 AND board_id = $2
             ORDER BY position ASC, id ASC",
        )
        .bind(org_id)
        .bind(board_id)
        .fetch_all(pool)
        .await?;

        let card_pos_map: HashMap<i64, (Option<i64>, i32)> = board_cards
            .iter()
            .map(|c| (c.work_package_id, (c.column_id, c.position)))
            .collect();

        let pending_wp_ids: HashSet<i64> = sqlx::query_scalar::<_, i64>(
            "SELECT DISTINCT work_package_id
             FROM work_package_approval_requests
             WHERE org_id = $1 AND status = 'pending'",
        )
        .bind(org_id)
        .fetch_all(pool)
        .await?
        .into_iter()
        .collect();

        let mode = BoardMode::try_from(summary.board_mode.as_str())?;
        let mut col_cards: HashMap<i64, Vec<BoardCardHydrated>> = HashMap::new();
        for c in &columns {
            col_cards.insert(c.id, Vec::new());
        }

        let mut total_cards = 0_i64;

        if mode == BoardMode::Free {
            let include_subprojects = summary
                .options
                .get("include_subprojects")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let visible_projects = ProjectRbacRepo::list_visible_project_ids_for_modules(
                pool,
                org_id,
                user_id,
                is_admin,
                "view_work_packages",
                &["work_package_tracking", "boards"],
            )
            .await?;

            let allowed_project_ids: HashSet<i64> = if visible_projects.is_empty() {
                HashSet::new()
            } else if include_subprojects {
                sqlx::query_scalar::<_, i64>(
                    "SELECT c.id
                     FROM projects p
                     INNER JOIN projects c ON c.org_id = p.org_id AND c.path <@ p.path
                     WHERE p.org_id = $1 AND p.id = $2 AND c.id = ANY($3)",
                )
                .bind(org_id)
                .bind(summary.project_id)
                .bind(&visible_projects)
                .fetch_all(pool)
                .await?
                .into_iter()
                .collect()
            } else if visible_projects.contains(&summary.project_id) {
                HashSet::from([summary.project_id])
            } else {
                HashSet::new()
            };

            let wp_ids: Vec<i64> = board_cards.iter().map(|c| c.work_package_id).collect();
            let wps = WorkPackageRepo::list_hydrated_by_ids(pool, org_id, &wp_ids).await?;
            let wp_map: HashMap<i64, WorkPackageHydratedRow> = wps
                .into_iter()
                .filter(|w| allowed_project_ids.contains(&w.project_id))
                .map(|w| (w.id, w))
                .collect();

            for bc in &board_cards {
                if let Some(cid) = bc.column_id {
                    if let (Some(wp), Some(list)) =
                        (wp_map.get(&bc.work_package_id), col_cards.get_mut(&cid))
                    {
                        let has_pending_approval = pending_wp_ids.contains(&wp.id);
                        list.push(BoardCardHydrated {
                            work_package: wp.clone(),
                            column_id: cid,
                            position: bc.position,
                            has_pending_approval,
                        });
                        total_cards += 1;
                    }
                }
            }
        } else {
            let mut filters = parse_board_filters(&summary.filters);
            if let Some(sid) = summary.sprint_id {
                filters.push(WpFilterSpec {
                    field: "sprint_id".to_string(),
                    operator: "=".to_string(),
                    values: vec![json!(sid)],
                });
            }
            let include_subprojects = mode == BoardMode::Subproject
                || summary
                    .options
                    .get("include_subprojects")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);

            let mut hydrated_items = Vec::new();
            let mut cursor: Option<String> = None;
            loop {
                let query_res = WorkPackageQueryEngine::execute(
                    pool,
                    org_id,
                    user_id,
                    is_admin,
                    WpQueryParams {
                        project_id: Some(summary.project_id),
                        include_subprojects,
                        module: Some("boards".to_string()),
                        filters: filters.clone(),
                        sort_by: vec![
                            ("position".to_string(), "asc".to_string()),
                            ("id".to_string(), "asc".to_string()),
                        ],
                        group_by: None,
                        show_hierarchies: false,
                        show_sums: false,
                        timestamps: Vec::new(),
                        cursor: cursor.clone(),
                        offset: None,
                        limit: 500,
                    },
                )
                .await?;
                let has_more = query_res.has_more;
                let next_cursor = query_res.next_cursor;
                hydrated_items.extend(query_res.items);
                if !has_more || next_cursor.is_none() || hydrated_items.len() >= 5_000 {
                    break;
                }
                cursor = next_cursor;
            }

            let cf_key = summary.custom_field_key.clone();
            for wp in hydrated_items {
                let target_col_id = columns.iter().find_map(|col| {
                    let mv = col.match_value.as_ref()?;
                    let matched = match mode {
                        BoardMode::Status => mv.as_i64() == Some(wp.status_id),
                        BoardMode::Assignee => match mv {
                            Value::Null => wp.assigned_to_id.is_none(),
                            Value::Number(n) => n.as_i64() == wp.assigned_to_id,
                            _ => false,
                        },
                        BoardMode::Version => match mv {
                            Value::Null => wp.version_id.is_none(),
                            Value::Number(n) => n.as_i64() == wp.version_id,
                            _ => false,
                        },
                        BoardMode::Subproject => mv.as_i64() == Some(wp.project_id),
                        BoardMode::ParentChild => match mv {
                            Value::Null => wp.parent_id.is_none(),
                            Value::Number(n) => n.as_i64() == wp.parent_id,
                            _ => false,
                        },
                        BoardMode::CustomField => {
                            let key = cf_key.as_ref()?;
                            let wp_val = wp.custom_data.get(key);
                            match mv {
                                Value::Null => wp_val.is_none() || wp_val == Some(&Value::Null),
                                other => wp_val == Some(other),
                            }
                        }
                        BoardMode::Free => false,
                    };
                    matched.then_some(col.id)
                });

                if let Some(cid) = target_col_id {
                    let pos = card_pos_map
                        .get(&wp.id)
                        .and_then(|(saved_cid, p)| (*saved_cid == Some(cid)).then_some(*p))
                        .unwrap_or(wp.position);
                    let has_pending_approval = pending_wp_ids.contains(&wp.id);
                    if let Some(list) = col_cards.get_mut(&cid) {
                        list.push(BoardCardHydrated {
                            work_package: wp,
                            column_id: cid,
                            position: pos,
                            has_pending_approval,
                        });
                        total_cards += 1;
                    }
                }
            }

            for list in col_cards.values_mut() {
                list.sort_by(|a, b| {
                    a.position
                        .cmp(&b.position)
                        .then_with(|| a.work_package.id.cmp(&b.work_package.id))
                });
            }
        }

        summary.card_count = total_cards;
        summary.column_count = columns.len() as i64;

        let hydrated_columns = columns
            .into_iter()
            .map(|col| {
                let cards = col_cards.remove(&col.id).unwrap_or_default();
                BoardColumnHydrated { column: col, cards }
            })
            .collect();

        Ok(Some(BoardDetailHydrated {
            board: summary,
            columns: hydrated_columns,
        }))
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        input: CreateBoard,
    ) -> Result<BoardSummaryRow, DbError> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(DbError::Validation("Board name cannot be empty".into()));
        }

        let cf_spec = if let Some(cf_id) = input.custom_field_id {
            let cf = CustomFieldRepo::get_by_id(pool, org_id, cf_id)
                .await?
                .ok_or(DbError::Validation("Invalid custom_field_id".into()))?;
            if cf.field.customized_type != "WorkPackage" {
                return Err(DbError::Validation(
                    "Board custom_field_id must be a WorkPackage custom field".into(),
                ));
            }
            let fmt = CustomFieldFormat::try_from(cf.field.field_format.as_str())?;
            Some((cf, fmt))
        } else {
            None
        };

        validate_board_mode_config(
            input.board_mode,
            input.custom_field_id,
            cf_spec.as_ref().map(|(c, f)| (*f, c.field.multi_value)),
        )?;

        if let Some(sid) = input.sprint_id {
            let exists: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM sprints WHERE org_id = $1 AND project_id = $2 AND id = $3",
            )
            .bind(org_id)
            .bind(input.project_id)
            .bind(sid)
            .fetch_optional(pool)
            .await?;
            if exists.is_none() {
                return Err(DbError::Validation(
                    "Invalid sprint_id for project".into(),
                ));
            }
        }

        let mut tx = pool.begin().await?;
        let next_pos: i32 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM boards WHERE org_id = $1 AND project_id = $2",
        )
        .bind(org_id)
        .bind(input.project_id)
        .fetch_one(&mut *tx)
        .await?;

        let eff_cf_id = if input.board_mode == BoardMode::CustomField {
            input.custom_field_id
        } else {
            None
        };

        let board_id: i64 = sqlx::query_scalar(
            "INSERT INTO boards (
                org_id, project_id, sprint_id, name, board_mode, custom_field_id,
                filters, options, position
             )
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             RETURNING id",
        )
        .bind(org_id)
        .bind(input.project_id)
        .bind(input.sprint_id)
        .bind(name)
        .bind(input.board_mode.as_str())
        .bind(eff_cf_id)
        .bind(&input.filters)
        .bind(&input.options)
        .bind(next_pos)
        .fetch_one(&mut *tx)
        .await?;

        let cols_to_create: Vec<CreateBoardColumn> = match input.columns {
            Some(cols) => cols,
            None => Self::default_columns_for_mode(&mut tx, org_id, input.project_id, input.board_mode, cf_spec.as_ref().map(|(c, _)| c)).await?,
        };

        for (idx, col) in cols_to_create.into_iter().enumerate() {
            let col_name = col.name.trim();
            if col_name.is_empty() {
                return Err(DbError::Validation(
                    "Board column name cannot be empty".into(),
                ));
            }
            let pos = col.position.unwrap_or(idx as i32);
            let mv_str = match_value_to_json_str(col.match_value.as_ref())?;
            sqlx::query(
                "INSERT INTO board_columns (org_id, board_id, name, match_value, color, position, wip_limit)
                 VALUES ($1, $2, $3, $4::jsonb, $5, $6, $7)",
            )
            .bind(org_id)
            .bind(board_id)
            .bind(col_name)
            .bind(mv_str)
            .bind(&col.color)
            .bind(pos)
            .bind(col.wip_limit)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Self::get_summary_by_id(pool, org_id, board_id)
            .await?
            .ok_or(DbError::NotFound("Board"))
    }

    async fn default_columns_for_mode(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        org_id: i64,
        project_id: i64,
        mode: BoardMode,
        cf_opt: Option<&crate::CustomFieldWithOptions>,
    ) -> Result<Vec<CreateBoardColumn>, DbError> {
        match mode {
            BoardMode::Free => Ok(vec![
                CreateBoardColumn {
                    name: "To Do".to_string(),
                    match_value: None,
                    color: Some("#64748B".to_string()),
                    position: Some(0),
                    wip_limit: None,
                },
                CreateBoardColumn {
                    name: "In Progress".to_string(),
                    match_value: None,
                    color: Some("#1A67A3".to_string()),
                    position: Some(1),
                    wip_limit: None,
                },
                CreateBoardColumn {
                    name: "Done".to_string(),
                    match_value: None,
                    color: Some("#16A34A".to_string()),
                    position: Some(2),
                    wip_limit: None,
                },
            ]),
            BoardMode::Status => {
                let rows: Vec<(i64, String, String)> = sqlx::query_as(
                    "SELECT id, name, color FROM wp_statuses WHERE org_id = $1 ORDER BY position ASC, id ASC",
                )
                .bind(org_id)
                .fetch_all(&mut **tx)
                .await?;
                Ok(rows
                    .into_iter()
                    .enumerate()
                    .map(|(idx, (id, name, color))| CreateBoardColumn {
                        name,
                        match_value: Some(json!(id)),
                        color: Some(color),
                        position: Some(idx as i32),
                        wip_limit: None,
                    })
                    .collect())
            }
            BoardMode::Assignee => {
                let mut cols = vec![CreateBoardColumn {
                    name: "Unassigned".to_string(),
                    match_value: Some(Value::Null),
                    color: None,
                    position: Some(0),
                    wip_limit: None,
                }];
                let members: Vec<(i64, String)> = sqlx::query_as(
                    "SELECT DISTINCT u.id, TRIM(CONCAT(u.firstname, ' ', u.lastname)) AS full_name
                     FROM project_memberships pm
                     INNER JOIN users u ON u.org_id = pm.org_id AND u.id = pm.user_id
                     WHERE pm.org_id = $1 AND pm.project_id = $2 AND u.status = 'active'
                     ORDER BY full_name ASC, u.id ASC
                     LIMIT 20",
                )
                .bind(org_id)
                .bind(project_id)
                .fetch_all(&mut **tx)
                .await?;
                for (i, (uid, name)) in members.into_iter().enumerate() {
                    cols.push(CreateBoardColumn {
                        name: if name.trim().is_empty() {
                            format!("User #{uid}")
                        } else {
                            name
                        },
                        match_value: Some(json!(uid)),
                        color: None,
                        position: Some((i + 1) as i32),
                        wip_limit: None,
                    });
                }
                Ok(cols)
            }
            BoardMode::Version => {
                let mut cols = vec![CreateBoardColumn {
                    name: "No version".to_string(),
                    match_value: Some(Value::Null),
                    color: None,
                    position: Some(0),
                    wip_limit: None,
                }];
                let versions: Vec<(i64, String)> = sqlx::query_as(
                    "SELECT id, name FROM versions WHERE org_id = $1 AND project_id = $2 AND status <> 'closed'
                     ORDER BY effective_date ASC NULLS LAST, id ASC LIMIT 20",
                )
                .bind(org_id)
                .bind(project_id)
                .fetch_all(&mut **tx)
                .await?;
                for (i, (vid, name)) in versions.into_iter().enumerate() {
                    cols.push(CreateBoardColumn {
                        name,
                        match_value: Some(json!(vid)),
                        color: None,
                        position: Some((i + 1) as i32),
                        wip_limit: None,
                    });
                }
                Ok(cols)
            }
            BoardMode::Subproject => {
                let subprojects: Vec<(i64, String)> = sqlx::query_as(
                    "SELECT c.id, c.name
                     FROM projects p
                     INNER JOIN projects c ON c.org_id = p.org_id AND c.path <@ p.path
                     WHERE p.org_id = $1 AND p.id = $2 AND c.active = TRUE
                     ORDER BY nlevel(c.path) ASC, c.name ASC, c.id ASC
                     LIMIT 20",
                )
                .bind(org_id)
                .bind(project_id)
                .fetch_all(&mut **tx)
                .await?;
                Ok(subprojects
                    .into_iter()
                    .enumerate()
                    .map(|(i, (pid, name))| CreateBoardColumn {
                        name,
                        match_value: Some(json!(pid)),
                        color: None,
                        position: Some(i as i32),
                        wip_limit: None,
                    })
                    .collect())
            }
            BoardMode::ParentChild => {
                let mut cols = vec![CreateBoardColumn {
                    name: "Top-level".to_string(),
                    match_value: Some(Value::Null),
                    color: None,
                    position: Some(0),
                    wip_limit: None,
                }];
                let parents: Vec<(i64, String)> = sqlx::query_as(
                    "SELECT id, subject FROM work_packages
                     WHERE org_id = $1 AND project_id = $2 AND parent_id IS NULL
                     ORDER BY position ASC, id ASC LIMIT 12",
                )
                .bind(org_id)
                .bind(project_id)
                .fetch_all(&mut **tx)
                .await?;
                for (i, (wp_id, subj)) in parents.into_iter().enumerate() {
                    cols.push(CreateBoardColumn {
                        name: format!("#{wp_id} {subj}"),
                        match_value: Some(json!(wp_id)),
                        color: None,
                        position: Some((i + 1) as i32),
                        wip_limit: None,
                    });
                }
                Ok(cols)
            }
            BoardMode::CustomField => {
                let Some(cf) = cf_opt else {
                    return Ok(Vec::new());
                };
                let mut cols = Vec::new();
                match cf.field.field_format.as_str() {
                    "list" => {
                        for (i, opt) in cf.options.iter().enumerate() {
                            cols.push(CreateBoardColumn {
                                name: opt.value.clone(),
                                match_value: Some(json!(opt.value)),
                                color: None,
                                position: Some(i as i32),
                                wip_limit: None,
                            });
                        }
                    }
                    "bool" => {
                        cols.push(CreateBoardColumn {
                            name: "Yes".to_string(),
                            match_value: Some(json!(true)),
                            color: Some("#16A34A".to_string()),
                            position: Some(0),
                            wip_limit: None,
                        });
                        cols.push(CreateBoardColumn {
                            name: "No".to_string(),
                            match_value: Some(json!(false)),
                            color: Some("#64748B".to_string()),
                            position: Some(1),
                            wip_limit: None,
                        });
                    }
                    "user" => {
                        cols.push(CreateBoardColumn {
                            name: "Unassigned".to_string(),
                            match_value: Some(Value::Null),
                            color: None,
                            position: Some(0),
                            wip_limit: None,
                        });
                        let members: Vec<(i64, String)> = sqlx::query_as(
                            "SELECT uid, full_name FROM (
                                SELECT DISTINCT u.id AS uid, TRIM(CONCAT(u.firstname, ' ', u.lastname)) AS full_name
                                FROM project_memberships pm
                                INNER JOIN users u ON u.org_id = pm.org_id AND u.id = pm.user_id
                                WHERE pm.org_id = $1 AND pm.project_id = $2 AND pm.entity_type IS NULL
                                  AND pm.user_id IS NOT NULL AND u.status = 'active'
                                UNION
                                SELECT DISTINCT u.id AS uid, TRIM(CONCAT(u.firstname, ' ', u.lastname)) AS full_name
                                FROM project_memberships pm
                                INNER JOIN group_members gm ON gm.org_id = pm.org_id AND gm.group_id = pm.group_id
                                INNER JOIN users u ON u.org_id = gm.org_id AND u.id = gm.user_id
                                WHERE pm.org_id = $1 AND pm.project_id = $2 AND pm.entity_type IS NULL
                                  AND pm.group_id IS NOT NULL AND u.status = 'active'
                            ) m
                            ORDER BY full_name ASC, uid ASC
                            LIMIT 20",
                        )
                        .bind(org_id)
                        .bind(project_id)
                        .fetch_all(&mut **tx)
                        .await?;
                        for (i, (uid, name)) in members.into_iter().enumerate() {
                            cols.push(CreateBoardColumn {
                                name: if name.trim().is_empty() {
                                    format!("User #{uid}")
                                } else {
                                    name
                                },
                                match_value: Some(json!(uid)),
                                color: None,
                                position: Some((i + 1) as i32),
                                wip_limit: None,
                            });
                        }
                    }
                    "version" => {
                        cols.push(CreateBoardColumn {
                            name: "No version".to_string(),
                            match_value: Some(Value::Null),
                            color: None,
                            position: Some(0),
                            wip_limit: None,
                        });
                        let versions: Vec<(i64, String)> = sqlx::query_as(
                            "SELECT id, name FROM versions
                             WHERE org_id = $1 AND project_id = $2 AND status <> 'closed'
                             ORDER BY effective_date ASC NULLS LAST, id ASC LIMIT 20",
                        )
                        .bind(org_id)
                        .bind(project_id)
                        .fetch_all(&mut **tx)
                        .await?;
                        for (i, (vid, name)) in versions.into_iter().enumerate() {
                            cols.push(CreateBoardColumn {
                                name,
                                match_value: Some(json!(vid)),
                                color: None,
                                position: Some((i + 1) as i32),
                                wip_limit: None,
                            });
                        }
                    }
                    "int" => {
                        cols.push(CreateBoardColumn {
                            name: "Unset".to_string(),
                            match_value: Some(Value::Null),
                            color: None,
                            position: Some(0),
                            wip_limit: None,
                        });
                        let vals: Vec<i64> = sqlx::query_scalar(
                            "SELECT DISTINCT (custom_data -> $3)::bigint AS v
                             FROM work_packages
                             WHERE org_id = $1 AND project_id = $2
                               AND jsonb_typeof(custom_data -> $3) = 'number'
                             ORDER BY v ASC
                             LIMIT 12",
                        )
                        .bind(org_id)
                        .bind(project_id)
                        .bind(&cf.field.field_key)
                        .fetch_all(&mut **tx)
                        .await?;
                        for (i, v) in vals.into_iter().enumerate() {
                            cols.push(CreateBoardColumn {
                                name: v.to_string(),
                                match_value: Some(json!(v)),
                                color: None,
                                position: Some((i + 1) as i32),
                                wip_limit: None,
                            });
                        }
                    }
                    "string" => {
                        cols.push(CreateBoardColumn {
                            name: "Unset".to_string(),
                            match_value: Some(Value::Null),
                            color: None,
                            position: Some(0),
                            wip_limit: None,
                        });
                        let vals: Vec<String> = sqlx::query_scalar(
                            "SELECT DISTINCT custom_data ->> $3 AS v
                             FROM work_packages
                             WHERE org_id = $1 AND project_id = $2
                               AND jsonb_typeof(custom_data -> $3) = 'string'
                               AND LENGTH(TRIM(custom_data ->> $3)) > 0
                             ORDER BY v ASC
                             LIMIT 12",
                        )
                        .bind(org_id)
                        .bind(project_id)
                        .bind(&cf.field.field_key)
                        .fetch_all(&mut **tx)
                        .await?;
                        for (i, v) in vals.into_iter().enumerate() {
                            cols.push(CreateBoardColumn {
                                name: v.clone(),
                                match_value: Some(json!(v)),
                                color: None,
                                position: Some((i + 1) as i32),
                                wip_limit: None,
                            });
                        }
                    }
                    _ => {}
                }
                Ok(cols)
            }
        }
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        board_id: i64,
        input: UpdateBoard,
    ) -> Result<BoardSummaryRow, DbError> {
        let existing = Self::get_row_by_id(pool, org_id, board_id)
            .await?
            .ok_or(DbError::NotFound("Board"))?;

        let name = match input.name {
            Some(ref n) => {
                let trimmed = n.trim();
                if trimmed.is_empty() {
                    return Err(DbError::Validation("Board name cannot be empty".into()));
                }
                trimmed.to_string()
            }
            None => existing.name,
        };
        let sprint_id = input.sprint_id.unwrap_or(existing.sprint_id);
        if let Some(sid) = sprint_id {
            let exists: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM sprints WHERE org_id = $1 AND project_id = $2 AND id = $3",
            )
            .bind(org_id)
            .bind(existing.project_id)
            .bind(sid)
            .fetch_optional(pool)
            .await?;
            if exists.is_none() {
                return Err(DbError::Validation("Invalid sprint_id for project".into()));
            }
        }
        let filters = input.filters.unwrap_or(existing.filters);
        let options = input.options.unwrap_or(existing.options);
        let position = input.position.unwrap_or(existing.position);

        sqlx::query(
            "UPDATE boards
             SET name = $3, sprint_id = $4, filters = $5, options = $6, position = $7, updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(board_id)
        .bind(&name)
        .bind(sprint_id)
        .bind(&filters)
        .bind(&options)
        .bind(position)
        .execute(pool)
        .await?;

        Self::get_summary_by_id(pool, org_id, board_id)
            .await?
            .ok_or(DbError::NotFound("Board"))
    }

    pub async fn delete(pool: &PgPool, org_id: i64, board_id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM boards WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(board_id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("Board"));
        }
        Ok(())
    }

    pub async fn create_column(
        pool: &PgPool,
        org_id: i64,
        board_id: i64,
        input: CreateBoardColumn,
    ) -> Result<BoardColumnRow, DbError> {
        let board = Self::get_row_by_id(pool, org_id, board_id)
            .await?
            .ok_or(DbError::NotFound("Board"))?;
        let name = input.name.trim();
        if name.is_empty() {
            return Err(DbError::Validation(
                "Column name cannot be empty".into(),
            ));
        }

        let mode = BoardMode::try_from(board.board_mode.as_str())?;
        let match_value = if mode == BoardMode::Free {
            None
        } else {
            let Some(mv) = input.match_value else {
                return Err(DbError::Validation(
                    "match_value is required for action board columns".into(),
                ));
            };
            if mode == BoardMode::CustomField {
                let cf_id = board.custom_field_id.ok_or_else(|| {
                    DbError::Validation("Board missing custom_field_id".into())
                })?;
                Some(normalize_cf_column_match_value(pool, org_id, cf_id, mv).await?)
            } else {
                Some(mv)
            }
        };

        let next_pos: i32 = match input.position {
            Some(p) => p,
            None => {
                sqlx::query_scalar(
                    "SELECT COALESCE(MAX(position), -1) + 1 FROM board_columns WHERE org_id = $1 AND board_id = $2",
                )
                .bind(org_id)
                .bind(board_id)
                .fetch_one(pool)
                .await?
            }
        };

        let mv_str = match_value_to_json_str(match_value.as_ref())?;
        let row = sqlx::query_as::<_, BoardColumnRow>(
            "INSERT INTO board_columns (org_id, board_id, name, match_value, color, position, wip_limit)
             VALUES ($1, $2, $3, $4::jsonb, $5, $6, $7)
             RETURNING id, org_id, board_id, name, match_value, color, position, wip_limit, created_at, updated_at",
        )
        .bind(org_id)
        .bind(board_id)
        .bind(name)
        .bind(mv_str)
        .bind(&input.color)
        .bind(next_pos)
        .bind(input.wip_limit)
        .fetch_one(pool)
        .await?;

        Ok(row)
    }

    pub async fn update_column(
        pool: &PgPool,
        org_id: i64,
        board_id: i64,
        column_id: i64,
        input: UpdateBoardColumn,
    ) -> Result<BoardColumnRow, DbError> {
        let existing = sqlx::query_as::<_, BoardColumnRow>(
            "SELECT id, org_id, board_id, name, match_value, color, position, wip_limit, created_at, updated_at
             FROM board_columns
             WHERE org_id = $1 AND board_id = $2 AND id = $3",
        )
        .bind(org_id)
        .bind(board_id)
        .bind(column_id)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("BoardColumn"))?;

        let name = match input.name {
            Some(ref n) => {
                let trimmed = n.trim();
                if trimmed.is_empty() {
                    return Err(DbError::Validation("Column name cannot be empty".into()));
                }
                trimmed.to_string()
            }
            None => existing.name,
        };
        let color = input.color.unwrap_or(existing.color);
        let wip_limit = input.wip_limit.unwrap_or(existing.wip_limit);
        let position = input.position.unwrap_or(existing.position);

        let updated = sqlx::query_as::<_, BoardColumnRow>(
            "UPDATE board_columns
             SET name = $4, color = $5, wip_limit = $6, position = $7, updated_at = NOW()
             WHERE org_id = $1 AND board_id = $2 AND id = $3
             RETURNING id, org_id, board_id, name, match_value, color, position, wip_limit, created_at, updated_at",
        )
        .bind(org_id)
        .bind(board_id)
        .bind(column_id)
        .bind(&name)
        .bind(&color)
        .bind(wip_limit)
        .bind(position)
        .fetch_one(pool)
        .await?;

        Ok(updated)
    }

    pub async fn delete_column(
        pool: &PgPool,
        org_id: i64,
        board_id: i64,
        column_id: i64,
    ) -> Result<(), DbError> {
        let res = sqlx::query(
            "DELETE FROM board_columns WHERE org_id = $1 AND board_id = $2 AND id = $3",
        )
        .bind(org_id)
        .bind(board_id)
        .bind(column_id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("BoardColumn"));
        }
        Ok(())
    }

    pub async fn reorder_columns(
        pool: &PgPool,
        org_id: i64,
        board_id: i64,
        column_ids: &[i64],
    ) -> Result<Vec<BoardColumnRow>, DbError> {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(LOCK_NS_BOARDS)
            .bind((board_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        let existing_ids: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM board_columns WHERE org_id = $1 AND board_id = $2 ORDER BY position ASC, id ASC",
        )
        .bind(org_id)
        .bind(board_id)
        .fetch_all(&mut *tx)
        .await?;

        let existing_set: HashSet<i64> = existing_ids.iter().copied().collect();
        let mut seen = HashSet::new();
        let mut ordered = Vec::with_capacity(existing_ids.len());
        for &cid in column_ids {
            if !existing_set.contains(&cid) {
                return Err(DbError::Validation(format!(
                    "Column {cid} does not belong to board {board_id}"
                )));
            }
            if seen.insert(cid) {
                ordered.push(cid);
            }
        }
        for cid in existing_ids {
            if seen.insert(cid) {
                ordered.push(cid);
            }
        }

        for (pos, cid) in ordered.into_iter().enumerate() {
            sqlx::query(
                "UPDATE board_columns SET position = $4, updated_at = NOW()
                 WHERE org_id = $1 AND board_id = $2 AND id = $3",
            )
            .bind(org_id)
            .bind(board_id)
            .bind(cid)
            .bind(pos as i32)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Self::list_columns(pool, org_id, board_id).await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn add_card(
        pool: &PgPool,
        org_id: i64,
        board_id: i64,
        actor_id: i64,
        is_admin: bool,
        column_id: i64,
        work_package_id: i64,
        position: Option<i32>,
    ) -> Result<BoardCardRow, DbError> {
        let board = Self::get_row_by_id(pool, org_id, board_id)
            .await?
            .ok_or(DbError::NotFound("Board"))?;
        if board.board_mode != BoardMode::Free.as_str() {
            return Err(DbError::Validation(
                "Manual add_card is only supported on 'free' boards".into(),
            ));
        }

        let col_ok: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM board_columns WHERE org_id = $1 AND board_id = $2 AND id = $3",
        )
        .bind(org_id)
        .bind(board_id)
        .bind(column_id)
        .fetch_optional(pool)
        .await?;
        if col_ok.is_none() {
            return Err(DbError::NotFound("BoardColumn"));
        }

        let wp_project_id: i64 = sqlx::query_scalar(
            "SELECT project_id FROM work_packages WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(work_package_id)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("WorkPackage"))?;

        authorize_board_wp_scope(
            pool,
            org_id,
            &board,
            wp_project_id,
            actor_id,
            is_admin,
            Permission::ViewWorkPackages,
        )
        .await?;

        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(LOCK_NS_BOARDS)
            .bind((board_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        let pos = match position {
            Some(p) => p.max(0),
            None => {
                sqlx::query_scalar(
                    "SELECT COALESCE(MAX(position), -1) + 1 FROM board_cards WHERE org_id = $1 AND board_id = $2 AND column_id = $3",
                )
                .bind(org_id)
                .bind(board_id)
                .bind(column_id)
                .fetch_one(&mut *tx)
                .await?
            }
        };

        let row = sqlx::query_as::<_, BoardCardRow>(
            "INSERT INTO board_cards (org_id, board_id, column_id, work_package_id, position)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (org_id, board_id, work_package_id)
             DO UPDATE SET column_id = EXCLUDED.column_id, position = EXCLUDED.position, updated_at = NOW()
             RETURNING id, org_id, board_id, column_id, work_package_id, position, created_at, updated_at",
        )
        .bind(org_id)
        .bind(board_id)
        .bind(column_id)
        .bind(work_package_id)
        .bind(pos)
        .fetch_one(&mut *tx)
        .await?;

        reindex_column_cards_tx(&mut tx, org_id, board_id, column_id, work_package_id, pos).await?;
        tx.commit().await?;
        Ok(row)
    }

    pub async fn remove_card(
        pool: &PgPool,
        org_id: i64,
        board_id: i64,
        work_package_id: i64,
    ) -> Result<(), DbError> {
        let res = sqlx::query(
            "DELETE FROM board_cards WHERE org_id = $1 AND board_id = $2 AND work_package_id = $3",
        )
        .bind(org_id)
        .bind(board_id)
        .bind(work_package_id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("BoardCard"));
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn move_card(
        pool: &PgPool,
        org_id: i64,
        board_id: i64,
        actor_id: i64,
        is_admin: bool,
        input: MoveBoardCardInput,
    ) -> Result<(MoveBoardCardOutcome, Vec<crate::NotificationRow>), DbError> {
        let board = Self::get_row_by_id(pool, org_id, board_id)
            .await?
            .ok_or(DbError::NotFound("Board"))?;
        let mode = BoardMode::try_from(board.board_mode.as_str())?;

        let target_col = sqlx::query_as::<_, BoardColumnRow>(
            "SELECT id, org_id, board_id, name, match_value, color, position, wip_limit, created_at, updated_at
             FROM board_columns
             WHERE org_id = $1 AND board_id = $2 AND id = $3",
        )
        .bind(org_id)
        .bind(board_id)
        .bind(input.target_column_id)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("BoardColumn"))?;

        let wp_existing = WorkPackageRepo::get_raw_by_id(pool, org_id, input.work_package_id)
            .await?
            .ok_or(DbError::NotFound("WorkPackage"))?;

        // Check board project permissions
        let board_perms = if is_admin {
            openhelm_core::PermissionSet::from_iter(Permission::all().iter().copied())
        } else {
            let board_proj = crate::ProjectRepo::get_by_id(pool, org_id, board.project_id)
                .await?
                .ok_or(DbError::NotFound("Project"))?;
            ProjectRbacRepo::effective_permissions(
                pool,
                org_id,
                board_proj.id,
                board_proj.public,
                actor_id,
            )
            .await?
        };

        // Check project-level permissions on the work package's current project
        let (wp_proj, wp_perms) = if is_admin {
            let proj = crate::ProjectRepo::get_by_id(pool, org_id, wp_existing.project_id)
                .await?
                .ok_or(DbError::NotFound("Project"))?;
            (proj, openhelm_core::PermissionSet::from_iter(Permission::all().iter().copied()))
        } else {
            let proj = crate::ProjectRepo::get_by_id(pool, org_id, wp_existing.project_id)
                .await?
                .ok_or(DbError::NotFound("Project"))?;
            let perms = ProjectRbacRepo::effective_permissions(
                pool,
                org_id,
                proj.id,
                proj.public,
                actor_id,
            )
            .await?;
            (proj, perms)
        };

        let mut notifs = Vec::new();
        let updated_wp: WorkPackageHydratedRow;
        let approval_locked_initiated: bool;

        if mode == BoardMode::Free {
            if !is_admin
                && !board_perms.contains(Permission::ManageBoards)
                && !board_perms.contains(Permission::EditWorkPackages)
            {
                return Err(DbError::Core(CoreError::Forbidden(
                    "Missing required permission: manage_boards or edit_work_packages".into(),
                )));
            }
            authorize_board_wp_scope(
                pool,
                org_id,
                &board,
                wp_existing.project_id,
                actor_id,
                is_admin,
                Permission::ViewWorkPackages,
            )
            .await?;
            approval_locked_initiated = false;
            updated_wp = WorkPackageRepo::get_hydrated_by_id(pool, org_id, wp_existing.id)
                .await?
                .ok_or(DbError::NotFound("WorkPackage"))?;
        } else {
            authorize_board_wp_scope(
                pool,
                org_id,
                &board,
                wp_existing.project_id,
                actor_id,
                is_admin,
                Permission::EditWorkPackages,
            )
            .await?;
            if !is_admin && !wp_perms.contains(Permission::EditWorkPackages) {
                return Err(DbError::Core(CoreError::Forbidden(
                    "Missing required permission: edit_work_packages".into(),
                )));
            }

            let mv = target_col.match_value.as_ref().ok_or_else(|| {
                DbError::Validation("Target action column has no match_value".into())
            })?;

            let mut wp_update = UpdateWorkPackage {
                lock_version: input.lock_version,
                ..Default::default()
            };

            match mode {
                BoardMode::Status => {
                    let target_status_id = mv.as_i64().ok_or_else(|| {
                        DbError::Validation("Invalid status column match_value".into())
                    })?;
                    wp_update.status_id = Some(target_status_id);
                    wp_update.initiate_approval = Some(input.initiate_approval.unwrap_or(false));
                }
                BoardMode::Assignee => {
                    let target_assignee = match mv {
                        Value::Null => None,
                        Value::Number(n) => Some(n.as_i64().ok_or_else(|| {
                            DbError::Validation("Invalid assignee id in column".into())
                        })?),
                        _ => return Err(DbError::Validation("Invalid assignee column match_value".into())),
                    };
                    if target_assignee != wp_existing.assigned_to_id
                        && !is_admin
                        && !wp_perms.contains(Permission::AssignWorkPackages)
                    {
                        return Err(DbError::Core(CoreError::Forbidden(
                            "Missing required permission: assign_work_packages".into(),
                        )));
                    }
                    wp_update.assigned_to_id = Some(target_assignee);
                }
                BoardMode::Version => {
                    let target_version = match mv {
                        Value::Null => None,
                        Value::Number(n) => Some(n.as_i64().ok_or_else(|| {
                            DbError::Validation("Invalid version id in column".into())
                        })?),
                        _ => return Err(DbError::Validation("Invalid version column match_value".into())),
                    };
                    wp_update.version_id = Some(target_version);
                }
                BoardMode::Subproject => {
                    let target_proj_id = mv.as_i64().ok_or_else(|| {
                        DbError::Validation("Invalid subproject id in column".into())
                    })?;
                    let is_descendant: bool = sqlx::query_scalar(
                        "SELECT EXISTS(
                            SELECT 1 FROM projects b
                            INNER JOIN projects t ON t.org_id = b.org_id AND t.path <@ b.path
                            WHERE b.org_id = $1 AND b.id = $2 AND t.id = $3
                        )",
                    )
                    .bind(org_id)
                    .bind(board.project_id)
                    .bind(target_proj_id)
                    .fetch_one(pool)
                    .await?;
                    if !is_descendant {
                        return Err(DbError::Validation(
                            "Target project is not within board project hierarchy".into(),
                        ));
                    }
                    if !is_admin {
                        let target_proj = crate::ProjectRepo::get_by_id(pool, org_id, target_proj_id)
                            .await?
                            .ok_or(DbError::NotFound("Project"))?;
                        let target_perms = ProjectRbacRepo::effective_permissions(
                            pool,
                            org_id,
                            target_proj.id,
                            target_proj.public,
                            actor_id,
                        )
                        .await?;
                        if !target_perms.contains(Permission::EditWorkPackages)
                            && !target_perms.contains(Permission::AddWorkPackages)
                        {
                            return Err(DbError::Core(CoreError::Forbidden(
                                "Missing permission on target subproject".into(),
                            )));
                        }
                    }
                    wp_update.project_id = Some(target_proj_id);
                }
                BoardMode::ParentChild => {
                    let target_parent_id = match mv {
                        Value::Null => None,
                        Value::Number(n) => Some(n.as_i64().ok_or_else(|| {
                            DbError::Validation("Invalid parent_id in column".into())
                        })?),
                        _ => return Err(DbError::Validation("Invalid parent_child column match_value".into())),
                    };
                    if target_parent_id == Some(wp_existing.id) {
                        return Err(DbError::Validation(
                            "Work package cannot be its own parent".into(),
                        ));
                    }
                    wp_update.parent_id = Some(target_parent_id);
                }
                BoardMode::CustomField => {
                    let cf_id = board.custom_field_id.ok_or_else(|| {
                        DbError::Validation("Board missing custom_field_id".into())
                    })?;
                    let cf = CustomFieldRepo::get_by_id(pool, org_id, cf_id)
                        .await?
                        .ok_or(DbError::Validation("Board custom field not found".into()))?;
                    let mut map = serde_json::Map::new();
                    map.insert(cf.field.field_key, mv.clone());
                    wp_update.custom_data = Some(Value::Object(map));
                }
                BoardMode::Free => unreachable!(),
            }

            let role_ids = ProjectRbacRepo::effective_role_ids_with_public_fallback(
                pool,
                org_id,
                wp_proj.id,
                wp_proj.public,
                actor_id,
            )
            .await?;

            let outcome = WorkPackageRepo::update(
                pool,
                org_id,
                wp_existing.id,
                actor_id,
                is_admin,
                &role_ids,
                wp_update,
            )
            .await?;
            notifs = outcome.notifications;
            updated_wp = outcome.wp;
            approval_locked_initiated = outcome.approval_locked_initiated;
        }

        if approval_locked_initiated {
            return Ok((
                MoveBoardCardOutcome {
                    board_id,
                    column_id: target_col.id,
                    position: 0,
                    work_package: updated_wp,
                    approval_locked_initiated: true,
                },
                notifs,
            ));
        }

        // Persist per-board card placement & dense position ordering
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(LOCK_NS_BOARDS)
            .bind((board_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        let desired_pos = input.target_position.unwrap_or(i32::MAX).max(0);
        sqlx::query(
            "INSERT INTO board_cards (org_id, board_id, column_id, work_package_id, position)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (org_id, board_id, work_package_id)
             DO UPDATE SET column_id = EXCLUDED.column_id, position = EXCLUDED.position, updated_at = NOW()",
        )
        .bind(org_id)
        .bind(board_id)
        .bind(target_col.id)
        .bind(updated_wp.id)
        .bind(desired_pos)
        .execute(&mut *tx)
        .await?;

        let final_pos = reindex_column_cards_tx(
            &mut tx,
            org_id,
            board_id,
            target_col.id,
            updated_wp.id,
            desired_pos,
        )
        .await?;
        tx.commit().await?;

        Ok((
            MoveBoardCardOutcome {
                board_id,
                column_id: target_col.id,
                position: final_pos,
                work_package: updated_wp,
                approval_locked_initiated: false,
            },
            notifs,
        ))
    }
}

async fn reindex_column_cards_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org_id: i64,
    board_id: i64,
    column_id: i64,
    moved_wp_id: i64,
    desired_pos: i32,
) -> Result<i32, DbError> {
    let mut others: Vec<i64> = sqlx::query_scalar(
        "SELECT work_package_id FROM board_cards
         WHERE org_id = $1 AND board_id = $2 AND column_id = $3 AND work_package_id <> $4
         ORDER BY position ASC, id ASC",
    )
    .bind(org_id)
    .bind(board_id)
    .bind(column_id)
    .bind(moved_wp_id)
    .fetch_all(&mut **tx)
    .await?;

    let insert_idx = (desired_pos.max(0) as usize).min(others.len());
    others.insert(insert_idx, moved_wp_id);

    for (idx, wp_id) in others.iter().enumerate() {
        sqlx::query(
            "UPDATE board_cards SET position = $4, updated_at = NOW()
             WHERE org_id = $1 AND board_id = $2 AND work_package_id = $3",
        )
        .bind(org_id)
        .bind(board_id)
        .bind(*wp_id)
        .bind(idx as i32)
        .execute(&mut **tx)
        .await?;
    }

    Ok(insert_idx as i32)
}
