use crate::DbError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{FromRow, PgPool};

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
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

pub struct DashboardRepo;

impl DashboardRepo {
    pub async fn get_my_page(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
    ) -> Result<Option<DashboardRow>, DbError> {
        let row = sqlx::query_as::<_, DashboardRow>(
            "SELECT id, org_id, dashboard_type, project_id, user_id, name, row_count, column_count, widgets, created_at, updated_at
             FROM dashboards
             WHERE org_id = $1 AND dashboard_type = 'my_page' AND user_id = $2",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn upsert_my_page(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        input: UpsertDashboard,
    ) -> Result<DashboardRow, DbError> {
        let row_count = input.row_count.unwrap_or(6).clamp(1, 50);
        let col_count = input.column_count.unwrap_or(4).clamp(1, 12);
        let name = input
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("My Page")
            .to_string();

        let row = sqlx::query_as::<_, DashboardRow>(
            "INSERT INTO dashboards (org_id, dashboard_type, project_id, user_id, name, row_count, column_count, widgets)
             VALUES ($1, 'my_page', NULL, $2, $3, $4, $5, $6)
             ON CONFLICT (org_id, user_id) WHERE dashboard_type = 'my_page'
             DO UPDATE SET name = EXCLUDED.name,
                           row_count = EXCLUDED.row_count,
                           column_count = EXCLUDED.column_count,
                           widgets = EXCLUDED.widgets,
                           updated_at = NOW()
             RETURNING id, org_id, dashboard_type, project_id, user_id, name, row_count, column_count, widgets, created_at, updated_at",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(name)
        .bind(row_count)
        .bind(col_count)
        .bind(input.widgets)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn get_project_overview(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
    ) -> Result<Option<DashboardRow>, DbError> {
        let row = sqlx::query_as::<_, DashboardRow>(
            "SELECT id, org_id, dashboard_type, project_id, user_id, name, row_count, column_count, widgets, created_at, updated_at
             FROM dashboards
             WHERE org_id = $1 AND dashboard_type = 'project_overview' AND project_id = $2",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn upsert_project_overview(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        input: UpsertDashboard,
    ) -> Result<DashboardRow, DbError> {
        let row_count = input.row_count.unwrap_or(6).clamp(1, 50);
        let col_count = input.column_count.unwrap_or(4).clamp(1, 12);
        let name = input
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Overview")
            .to_string();

        let row = sqlx::query_as::<_, DashboardRow>(
            "INSERT INTO dashboards (org_id, dashboard_type, project_id, user_id, name, row_count, column_count, widgets)
             VALUES ($1, 'project_overview', $2, NULL, $3, $4, $5, $6)
             ON CONFLICT (org_id, project_id) WHERE dashboard_type = 'project_overview'
             DO UPDATE SET name = EXCLUDED.name,
                           row_count = EXCLUDED.row_count,
                           column_count = EXCLUDED.column_count,
                           widgets = EXCLUDED.widgets,
                           updated_at = NOW()
             RETURNING id, org_id, dashboard_type, project_id, user_id, name, row_count, column_count, widgets, created_at, updated_at",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(name)
        .bind(row_count)
        .bind(col_count)
        .bind(input.widgets)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }
}
