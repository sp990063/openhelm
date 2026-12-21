use crate::{DbError, LOCK_NS_GRIDS};
use chrono::{DateTime, Utc};
use openhelm_core::{validate_and_normalize_grid, GridType};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{FromRow, PgPool};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardRow {
    pub id: i64,
    pub org_id: i64,
    pub dashboard_type: String,
    pub project_id: Option<i64>,
    pub user_id: Option<i64>,
    pub name: String,
    pub row_count: i32,
    pub column_count: i32,
    pub widgets: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
struct GridHeaderRow {
    id: i64,
    org_id: i64,
    grid_type: String,
    project_id: Option<i64>,
    user_id: Option<i64>,
    name: String,
    row_count: i32,
    column_count: i32,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
struct GridWidgetRow {
    widget_key: String,
    identifier: String,
    title: Option<String>,
    start_row: i32,
    end_row: i32,
    start_column: i32,
    end_column: i32,
    options: serde_json::Value,
}

pub fn default_my_page_widgets() -> serde_json::Value {
    json!([
        {
            "id": "pending_my_approval",
            "identifier": "pending_my_approval",
            "title": "Pending My Approval",
            "start_row": 1,
            "end_row": 3,
            "start_column": 1,
            "end_column": 3,
            "options": {}
        },
        {
            "id": "my_work_packages",
            "identifier": "my_work_packages",
            "title": "My Work Packages",
            "start_row": 1,
            "end_row": 4,
            "start_column": 3,
            "end_column": 5,
            "options": { "filter": "assigned_to_me" }
        }
    ])
}

pub fn default_project_overview_widgets() -> serde_json::Value {
    json!([
        {
            "id": "project_description",
            "identifier": "project_description",
            "title": "Project Description",
            "start_row": 1,
            "end_row": 2,
            "start_column": 1,
            "end_column": 3,
            "options": {}
        },
        {
            "id": "project_status",
            "identifier": "project_status",
            "title": "Project Status",
            "start_row": 1,
            "end_row": 2,
            "start_column": 3,
            "end_column": 5,
            "options": {}
        },
        {
            "id": "work_packages_overview",
            "identifier": "work_packages_overview",
            "title": "Work Packages Overview",
            "start_row": 2,
            "end_row": 4,
            "start_column": 1,
            "end_column": 5,
            "options": {}
        }
    ])
}

#[derive(Debug, Clone)]
pub struct UpsertDashboard {
    pub name: Option<String>,
    pub row_count: Option<i32>,
    pub column_count: Option<i32>,
    pub widgets: serde_json::Value,
}

fn widgets_to_json(rows: Vec<GridWidgetRow>) -> serde_json::Value {
    serde_json::Value::Array(
        rows.into_iter()
            .map(|w| {
                let mut obj = serde_json::Map::new();
                obj.insert("id".into(), json!(w.widget_key));
                obj.insert("identifier".into(), json!(w.identifier));
                if let Some(t) = w.title {
                    obj.insert("title".into(), json!(t));
                }
                obj.insert("start_row".into(), json!(w.start_row));
                obj.insert("end_row".into(), json!(w.end_row));
                obj.insert("start_column".into(), json!(w.start_column));
                obj.insert("end_column".into(), json!(w.end_column));
                obj.insert("options".into(), w.options);
                serde_json::Value::Object(obj)
            })
            .collect(),
    )
}

pub struct DashboardRepo;

impl DashboardRepo {
    async fn hydrate_grid(
        pool: &PgPool,
        header: GridHeaderRow,
    ) -> Result<DashboardRow, DbError> {
        let widgets = sqlx::query_as::<_, GridWidgetRow>(
            "SELECT widget_key, identifier, title, start_row, end_row, start_column, end_column, options
             FROM grid_widgets
             WHERE org_id = $1 AND grid_id = $2
             ORDER BY start_row ASC, start_column ASC, id ASC",
        )
        .bind(header.org_id)
        .bind(header.id)
        .fetch_all(pool)
        .await?;

        Ok(DashboardRow {
            id: header.id,
            org_id: header.org_id,
            dashboard_type: header.grid_type,
            project_id: header.project_id,
            user_id: header.user_id,
            name: header.name,
            row_count: header.row_count,
            column_count: header.column_count,
            widgets: widgets_to_json(widgets),
            created_at: header.created_at,
            updated_at: header.updated_at,
        })
    }

    pub async fn get_my_page(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
    ) -> Result<Option<DashboardRow>, DbError> {
        let header = sqlx::query_as::<_, GridHeaderRow>(
            "SELECT id, org_id, grid_type, project_id, user_id, name, row_count, column_count, created_at, updated_at
             FROM grids
             WHERE org_id = $1 AND grid_type = 'my_page' AND user_id = $2",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await?;
        match header {
            Some(h) => Ok(Some(Self::hydrate_grid(pool, h).await?)),
            None => Ok(None),
        }
    }

    pub async fn upsert_my_page(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        input: UpsertDashboard,
    ) -> Result<DashboardRow, DbError> {
        let normalized = validate_and_normalize_grid(
            GridType::MyPage,
            input.row_count,
            input.column_count,
            &input.widgets,
        )?;
        let name = input
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("My Page")
            .to_string();

        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1, $2)")
            .bind(LOCK_NS_GRIDS)
            .bind((org_id ^ user_id) as i32)
            .execute(&mut *tx)
            .await?;

        let header = sqlx::query_as::<_, GridHeaderRow>(
            "INSERT INTO grids (org_id, grid_type, project_id, user_id, name, row_count, column_count)
             VALUES ($1, 'my_page', NULL, $2, $3, $4, $5)
             ON CONFLICT (org_id, user_id) WHERE grid_type = 'my_page'
             DO UPDATE SET name = EXCLUDED.name,
                           row_count = EXCLUDED.row_count,
                           column_count = EXCLUDED.column_count,
                           updated_at = NOW()
             RETURNING id, org_id, grid_type, project_id, user_id, name, row_count, column_count, created_at, updated_at",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(name)
        .bind(normalized.row_count)
        .bind(normalized.column_count)
        .fetch_one(&mut *tx)
        .await?;

        sqlx::query("DELETE FROM grid_widgets WHERE org_id = $1 AND grid_id = $2")
            .bind(org_id)
            .bind(header.id)
            .execute(&mut *tx)
            .await?;

        for w in &normalized.widgets {
            sqlx::query(
                "INSERT INTO grid_widgets (org_id, grid_id, widget_key, identifier, title, start_row, end_row, start_column, end_column, options)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
            )
            .bind(org_id)
            .bind(header.id)
            .bind(&w.widget_key)
            .bind(&w.identifier)
            .bind(&w.title)
            .bind(w.start_row)
            .bind(w.end_row)
            .bind(w.start_column)
            .bind(w.end_column)
            .bind(&w.options)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Self::hydrate_grid(pool, header).await
    }

    pub async fn get_project_overview(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
    ) -> Result<Option<DashboardRow>, DbError> {
        let header = sqlx::query_as::<_, GridHeaderRow>(
            "SELECT id, org_id, grid_type, project_id, user_id, name, row_count, column_count, created_at, updated_at
             FROM grids
             WHERE org_id = $1 AND grid_type = 'project_overview' AND project_id = $2",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_optional(pool)
        .await?;
        match header {
            Some(h) => Ok(Some(Self::hydrate_grid(pool, h).await?)),
            None => Ok(None),
        }
    }

    pub async fn upsert_project_overview(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        input: UpsertDashboard,
    ) -> Result<DashboardRow, DbError> {
        let normalized = validate_and_normalize_grid(
            GridType::ProjectOverview,
            input.row_count,
            input.column_count,
            &input.widgets,
        )?;
        let name = input
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Overview")
            .to_string();

        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1, $2)")
            .bind(LOCK_NS_GRIDS)
            .bind((org_id ^ project_id) as i32)
            .execute(&mut *tx)
            .await?;

        let header = sqlx::query_as::<_, GridHeaderRow>(
            "INSERT INTO grids (org_id, grid_type, project_id, user_id, name, row_count, column_count)
             VALUES ($1, 'project_overview', $2, NULL, $3, $4, $5)
             ON CONFLICT (org_id, project_id) WHERE grid_type = 'project_overview'
             DO UPDATE SET name = EXCLUDED.name,
                           row_count = EXCLUDED.row_count,
                           column_count = EXCLUDED.column_count,
                           updated_at = NOW()
             RETURNING id, org_id, grid_type, project_id, user_id, name, row_count, column_count, created_at, updated_at",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(name)
        .bind(normalized.row_count)
        .bind(normalized.column_count)
        .fetch_one(&mut *tx)
        .await?;

        sqlx::query("DELETE FROM grid_widgets WHERE org_id = $1 AND grid_id = $2")
            .bind(org_id)
            .bind(header.id)
            .execute(&mut *tx)
            .await?;

        for w in &normalized.widgets {
            sqlx::query(
                "INSERT INTO grid_widgets (org_id, grid_id, widget_key, identifier, title, start_row, end_row, start_column, end_column, options)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
            )
            .bind(org_id)
            .bind(header.id)
            .bind(&w.widget_key)
            .bind(&w.identifier)
            .bind(&w.title)
            .bind(w.start_row)
            .bind(w.end_row)
            .bind(w.start_column)
            .bind(w.end_column)
            .bind(&w.options)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Self::hydrate_grid(pool, header).await
    }
}
