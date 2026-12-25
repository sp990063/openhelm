use crate::{DbError, LOCK_NS_WIKI};
use chrono::{DateTime, Utc};
use openhelm_core::{derive_wiki_slug_from_title, normalize_wiki_slug, CoreError};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use std::collections::HashSet;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WikiRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub start_page: String,
    pub status: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WikiPageSummaryRow {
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

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WikiPageDetailRow {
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
    pub text: String,
    pub comments: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[sqlx(default)]
    pub redirected_from: Option<String>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WikiRevisionRow {
    pub id: i64,
    pub org_id: i64,
    pub page_id: i64,
    pub author_id: i64,
    pub author_login: String,
    pub author_name: String,
    pub version: i32,
    pub text: String,
    pub comments: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
struct WikiPageRaw {
    #[allow(dead_code)]
    id: i64,
    wiki_id: i64,
    project_id: i64,
    parent_id: Option<i64>,
    title: String,
    slug: String,
    protected: bool,
    position: i32,
    lock_version: i32,
}

#[derive(Debug, Clone)]
pub struct CreateWikiPage {
    pub title: String,
    pub slug: Option<String>,
    pub parent_id: Option<i64>,
    pub text: String,
    pub comments: Option<String>,
    pub protected: bool,
    pub position: i32,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateWikiPage {
    pub title: Option<String>,
    pub slug: Option<String>,
    pub parent_id: Option<Option<i64>>,
    pub text: Option<String>,
    pub comments: Option<Option<String>>,
    pub protected: Option<bool>,
    pub position: Option<i32>,
    pub lock_version: Option<i32>,
}

const PAGE_DETAIL_SELECT: &str = "
SELECT wp.id, wp.org_id, wp.wiki_id, wp.project_id, wp.parent_id, wp.title, wp.slug,
       wp.protected, wp.position, wp.author_id,
       u.login AS author_login,
       TRIM(CONCAT(u.firstname, ' ', u.lastname)) AS author_name,
       wp.lock_version,
       COALESCE(wc.version, 1) AS version,
       (SELECT COUNT(*)::bigint FROM wiki_pages c WHERE c.org_id = wp.org_id AND c.parent_id = wp.id) AS children_count,
       COALESCE(wc.text, '') AS text,
       wc.comments,
       wp.created_at, wp.updated_at,
       NULL::text AS redirected_from
FROM wiki_pages wp
INNER JOIN users u ON u.org_id = wp.org_id AND u.id = wp.author_id
LEFT JOIN wiki_contents wc ON wc.org_id = wp.org_id AND wc.page_id = wp.id
";

pub struct WikiRepo;

impl WikiRepo {
    pub async fn ensure_wiki_for_project(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
    ) -> Result<WikiRow, DbError> {
        if let Some(existing) = sqlx::query_as::<_, WikiRow>(
            "SELECT id, org_id, project_id, start_page, status, created_at, updated_at
             FROM wikis WHERE org_id = $1 AND project_id = $2",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_optional(pool)
        .await?
        {
            return Ok(existing);
        }

        let row = sqlx::query_as::<_, WikiRow>(
            "INSERT INTO wikis (org_id, project_id)
             VALUES ($1, $2)
             ON CONFLICT (org_id, project_id) DO UPDATE SET updated_at = wikis.updated_at
             RETURNING id, org_id, project_id, start_page, status, created_at, updated_at",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn get_page_project_id(
        pool: &PgPool,
        org_id: i64,
        page_id: i64,
    ) -> Result<Option<i64>, DbError> {
        let project_id = sqlx::query_scalar::<_, i64>(
            "SELECT project_id FROM wiki_pages WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(page_id)
        .fetch_optional(pool)
        .await?;
        Ok(project_id)
    }

    pub async fn list_pages(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        search_q: Option<&str>,
    ) -> Result<Vec<WikiPageSummaryRow>, DbError> {
        let _ = Self::ensure_wiki_for_project(pool, org_id, project_id).await?;
        let pattern = search_q
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{s}%"));

        let rows = sqlx::query_as::<_, WikiPageSummaryRow>(
            "SELECT wp.id, wp.org_id, wp.wiki_id, wp.project_id, wp.parent_id, wp.title, wp.slug,
                    wp.protected, wp.position, wp.author_id,
                    u.login AS author_login,
                    TRIM(CONCAT(u.firstname, ' ', u.lastname)) AS author_name,
                    wp.lock_version,
                    COALESCE(wc.version, 1) AS version,
                    (SELECT COUNT(*)::bigint FROM wiki_pages c WHERE c.org_id = wp.org_id AND c.parent_id = wp.id) AS children_count,
                    wp.created_at, wp.updated_at
             FROM wiki_pages wp
             INNER JOIN users u ON u.org_id = wp.org_id AND u.id = wp.author_id
             LEFT JOIN wiki_contents wc ON wc.org_id = wp.org_id AND wc.page_id = wp.id
             WHERE wp.org_id = $1 AND wp.project_id = $2
               AND ($3::text IS NULL OR wp.title ILIKE $3 OR wc.text ILIKE $3)
             ORDER BY wp.parent_id NULLS FIRST, wp.position ASC, wp.id ASC",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(pattern)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn get_page_by_id(
        pool: &PgPool,
        org_id: i64,
        page_id: i64,
    ) -> Result<Option<WikiPageDetailRow>, DbError> {
        let sql = format!("{PAGE_DETAIL_SELECT} WHERE wp.org_id = $1 AND wp.id = $2");
        let row = sqlx::query_as::<_, WikiPageDetailRow>(&sql)
            .bind(org_id)
            .bind(page_id)
            .fetch_optional(pool)
            .await?;
        Ok(row)
    }

    pub async fn get_page_by_slug_or_redirect(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        slug_raw: &str,
    ) -> Result<Option<WikiPageDetailRow>, DbError> {
        let wiki = Self::ensure_wiki_for_project(pool, org_id, project_id).await?;
        let trimmed = slug_raw.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }

        let direct_sql = format!(
            "{PAGE_DETAIL_SELECT} WHERE wp.org_id = $1 AND wp.wiki_id = $2 AND LOWER(wp.slug) = LOWER($3)"
        );
        if let Some(row) = sqlx::query_as::<_, WikiPageDetailRow>(&direct_sql)
            .bind(org_id)
            .bind(wiki.id)
            .bind(trimmed)
            .fetch_optional(pool)
            .await?
        {
            return Ok(Some(row));
        }

        // Check wiki_redirects
        let target_page_id: Option<i64> = sqlx::query_scalar(
            "SELECT redirects_to_page_id
             FROM wiki_redirects
             WHERE org_id = $1 AND wiki_id = $2 AND LOWER(title) = LOWER($3)",
        )
        .bind(org_id)
        .bind(wiki.id)
        .bind(trimmed)
        .fetch_optional(pool)
        .await?;

        if let Some(pid) = target_page_id {
            if let Some(mut detail) = Self::get_page_by_id(pool, org_id, pid).await? {
                if detail.slug.to_lowercase() != trimmed.to_lowercase() {
                    detail.redirected_from = Some(trimmed.to_string());
                }
                return Ok(Some(detail));
            }
        }

        Ok(None)
    }

    pub async fn create_page(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        author_id: i64,
        input: CreateWikiPage,
    ) -> Result<WikiPageDetailRow, DbError> {
        let title = input.title.trim().to_string();
        if title.is_empty() {
            return Err(DbError::Validation("Wiki page title cannot be empty".into()));
        }
        let explicit_slug = input
            .slug
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let slug = match explicit_slug {
            Some(s) => normalize_wiki_slug(s)?,
            None => derive_wiki_slug_from_title(&title)?,
        };
        let wiki = Self::ensure_wiki_for_project(pool, org_id, project_id).await?;

        let mut tx = pool.begin().await?;
        if let Some(parent_id) = input.parent_id {
            let parent_wiki: Option<i64> = sqlx::query_scalar(
                "SELECT wiki_id FROM wiki_pages WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(parent_id)
            .fetch_optional(&mut *tx)
            .await?;
            match parent_wiki {
                Some(pw) if pw == wiki.id => {}
                Some(_) => {
                    return Err(DbError::Validation(
                        "Parent wiki page must belong to the same project wiki".into(),
                    ))
                }
                None => return Err(DbError::NotFound("ParentWikiPage")),
            }
        }

        // Remove any stale redirect claiming this slug
        sqlx::query(
            "DELETE FROM wiki_redirects WHERE org_id = $1 AND wiki_id = $2 AND LOWER(title) = LOWER($3)",
        )
        .bind(org_id)
        .bind(wiki.id)
        .bind(&slug)
        .execute(&mut *tx)
        .await?;

        let page_id: i64 = sqlx::query_scalar(
            "INSERT INTO wiki_pages (org_id, wiki_id, project_id, parent_id, title, slug, protected, position, author_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             RETURNING id",
        )
        .bind(org_id)
        .bind(wiki.id)
        .bind(project_id)
        .bind(input.parent_id)
        .bind(&title)
        .bind(&slug)
        .bind(input.protected)
        .bind(input.position)
        .bind(author_id)
        .fetch_one(&mut *tx)
        .await?;

        let comments = input
            .comments
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        sqlx::query(
            "INSERT INTO wiki_contents (org_id, page_id, author_id, text, comments, version)
             VALUES ($1, $2, $3, $4, $5, 1)",
        )
        .bind(org_id)
        .bind(page_id)
        .bind(author_id)
        .bind(&input.text)
        .bind(&comments)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO wiki_content_revisions (org_id, page_id, author_id, version, text, comments)
             VALUES ($1, $2, $3, 1, $4, $5)",
        )
        .bind(org_id)
        .bind(page_id)
        .bind(author_id)
        .bind(&input.text)
        .bind(&comments)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Self::get_page_by_id(pool, org_id, page_id)
            .await?
            .ok_or(DbError::NotFound("WikiPage"))
    }

    pub async fn update_page(
        pool: &PgPool,
        org_id: i64,
        page_id: i64,
        author_id: i64,
        input: UpdateWikiPage,
    ) -> Result<WikiPageDetailRow, DbError> {
        let mut tx = pool.begin().await?;

        let current = sqlx::query_as::<_, WikiPageRaw>(
            "SELECT id, wiki_id, project_id, parent_id, title, slug, protected, position, lock_version
             FROM wiki_pages
             WHERE org_id = $1 AND id = $2
             FOR UPDATE",
        )
        .bind(org_id)
        .bind(page_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DbError::NotFound("WikiPage"))?;

        if let Some(expected_lock) = input.lock_version {
            if expected_lock != current.lock_version {
                return Err(DbError::Core(CoreError::LockConflict {
                    entity: "WikiPage",
                }));
            }
        }

        let new_title = match input.title {
            Some(t) => {
                let trimmed = t.trim().to_string();
                if trimmed.is_empty() {
                    return Err(DbError::Validation(
                        "Wiki page title cannot be empty".into(),
                    ));
                }
                trimmed
            }
            None => current.title.clone(),
        };

        let new_slug = match input.slug {
            Some(ref s) => {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    derive_wiki_slug_from_title(&new_title)?
                } else {
                    normalize_wiki_slug(trimmed)?
                }
            }
            None => current.slug.clone(),
        };

        let new_parent_id = match input.parent_id {
            Some(None) => None,
            Some(Some(pid)) => {
                if pid == page_id {
                    return Err(DbError::Validation(
                        "Wiki page cannot be its own parent".into(),
                    ));
                }
                // Verify parent belongs to same wiki and check for cycle
                let mut cursor = Some(pid);
                let mut visited = HashSet::new();
                visited.insert(page_id);
                while let Some(curr_pid) = cursor {
                    if !visited.insert(curr_pid) {
                        return Err(DbError::Validation(
                            "Circular wiki page hierarchy detected".into(),
                        ));
                    }
                    let row: Option<(i64, Option<i64>)> = sqlx::query_as(
                        "SELECT wiki_id, parent_id FROM wiki_pages WHERE org_id = $1 AND id = $2",
                    )
                    .bind(org_id)
                    .bind(curr_pid)
                    .fetch_optional(&mut *tx)
                    .await?;
                    match row {
                        Some((w_id, next_pid)) if w_id == current.wiki_id => {
                            cursor = next_pid;
                        }
                        Some(_) => {
                            return Err(DbError::Validation(
                                "Parent wiki page must belong to the same project wiki".into(),
                            ))
                        }
                        None => return Err(DbError::NotFound("ParentWikiPage")),
                    }
                }
                Some(pid)
            }
            None => current.parent_id,
        };

        let new_protected = input.protected.unwrap_or(current.protected);
        let new_position = input.position.unwrap_or(current.position);

        // Handle slug change & redirects
        if new_slug.to_lowercase() != current.slug.to_lowercase() {
            sqlx::query("SELECT pg_advisory_xact_lock($1, $2)")
                .bind(LOCK_NS_WIKI)
                .bind((org_id ^ current.wiki_id) as i32)
                .execute(&mut *tx)
                .await?;

            // Delete any redirect occupying new_slug
            sqlx::query(
                "DELETE FROM wiki_redirects WHERE org_id = $1 AND wiki_id = $2 AND LOWER(title) = LOWER($3)",
            )
            .bind(org_id)
            .bind(current.wiki_id)
            .bind(&new_slug)
            .execute(&mut *tx)
            .await?;

            // Collapse chains pointing to this page
            sqlx::query(
                "UPDATE wiki_redirects
                 SET redirects_to = $3
                 WHERE org_id = $1 AND redirects_to_page_id = $2",
            )
            .bind(org_id)
            .bind(page_id)
            .bind(&new_slug)
            .execute(&mut *tx)
            .await?;

            // Create/update redirect from old_slug -> new_slug
            sqlx::query(
                "INSERT INTO wiki_redirects (org_id, wiki_id, title, redirects_to, redirects_to_page_id, redirects_to_wiki_id)
                 VALUES ($1, $2, $3, $4, $5, $2)
                 ON CONFLICT (org_id, wiki_id, LOWER(title))
                 DO UPDATE SET redirects_to = EXCLUDED.redirects_to,
                               redirects_to_page_id = EXCLUDED.redirects_to_page_id",
            )
            .bind(org_id)
            .bind(current.wiki_id)
            .bind(&current.slug)
            .bind(&new_slug)
            .bind(page_id)
            .execute(&mut *tx)
            .await?;
        }

        sqlx::query(
            "UPDATE wiki_pages
             SET title = $3,
                 slug = $4,
                 parent_id = $5,
                 protected = $6,
                 position = $7,
                 lock_version = lock_version + 1,
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(page_id)
        .bind(&new_title)
        .bind(&new_slug)
        .bind(new_parent_id)
        .bind(new_protected)
        .bind(new_position)
        .execute(&mut *tx)
        .await?;

        // Check content update
        let content_row: Option<(String, Option<String>, i32)> = sqlx::query_as(
            "SELECT text, comments, version FROM wiki_contents WHERE org_id = $1 AND page_id = $2 FOR UPDATE",
        )
        .bind(org_id)
        .bind(page_id)
        .fetch_optional(&mut *tx)
        .await?;

        let (old_text, old_comments, old_ver) = content_row.unwrap_or_else(|| (String::new(), None, 0));
        let next_text = input.text.clone().unwrap_or_else(|| old_text.clone());
        let next_comments = match input.comments {
            Some(c) => c
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            None => old_comments.clone(),
        };

        let text_changed = input.text.is_some() && next_text != old_text;
        let title_changed = new_title != current.title;
        if text_changed || title_changed || old_ver == 0 {
            let next_ver = old_ver + 1;
            sqlx::query(
                "INSERT INTO wiki_contents (org_id, page_id, author_id, text, comments, version)
                 VALUES ($1, $2, $3, $4, $5, $6)
                 ON CONFLICT (org_id, page_id)
                 DO UPDATE SET author_id = EXCLUDED.author_id,
                               text = EXCLUDED.text,
                               comments = EXCLUDED.comments,
                               version = EXCLUDED.version,
                               lock_version = wiki_contents.lock_version + 1,
                               updated_at = NOW()",
            )
            .bind(org_id)
            .bind(page_id)
            .bind(author_id)
            .bind(&next_text)
            .bind(&next_comments)
            .bind(next_ver)
            .execute(&mut *tx)
            .await?;

            sqlx::query(
                "INSERT INTO wiki_content_revisions (org_id, page_id, author_id, version, text, comments)
                 VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(org_id)
            .bind(page_id)
            .bind(author_id)
            .bind(next_ver)
            .bind(&next_text)
            .bind(&next_comments)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        let mut detail = Self::get_page_by_id(pool, org_id, page_id)
            .await?
            .ok_or(DbError::NotFound("WikiPage"))?;
        let _ = current.project_id;
        detail.redirected_from = None;
        Ok(detail)
    }

    pub async fn delete_page(
        pool: &PgPool,
        org_id: i64,
        page_id: i64,
    ) -> Result<Vec<String>, DbError> {
        let mut tx = pool.begin().await?;
        let row: Option<(Option<i64>,)> = sqlx::query_as(
            "SELECT parent_id FROM wiki_pages WHERE org_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(org_id)
        .bind(page_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((parent_id,)) = row else {
            return Err(DbError::NotFound("WikiPage"));
        };

        // Promote direct children to deleted page's parent_id
        sqlx::query(
            "UPDATE wiki_pages SET parent_id = $3, updated_at = NOW() WHERE org_id = $1 AND parent_id = $2",
        )
        .bind(org_id)
        .bind(page_id)
        .bind(parent_id)
        .execute(&mut *tx)
        .await?;

        let disk_paths: Vec<String> = sqlx::query_scalar(
            "DELETE FROM attachments
             WHERE org_id = $1 AND container_type = 'WikiPage' AND container_id = $2
             RETURNING disk_path",
        )
        .bind(org_id)
        .bind(page_id)
        .fetch_all(&mut *tx)
        .await?;

        sqlx::query("DELETE FROM wiki_pages WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(page_id)
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;
        Ok(disk_paths)
    }

    pub async fn list_revisions(
        pool: &PgPool,
        org_id: i64,
        page_id: i64,
    ) -> Result<Vec<WikiRevisionRow>, DbError> {
        let rows = sqlx::query_as::<_, WikiRevisionRow>(
            "SELECT r.id, r.org_id, r.page_id, r.author_id,
                    u.login AS author_login,
                    TRIM(CONCAT(u.firstname, ' ', u.lastname)) AS author_name,
                    r.version, r.text, r.comments, r.created_at
             FROM wiki_content_revisions r
             INNER JOIN users u ON u.org_id = r.org_id AND u.id = r.author_id
             WHERE r.org_id = $1 AND r.page_id = $2
             ORDER BY r.version DESC",
        )
        .bind(org_id)
        .bind(page_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn get_revision(
        pool: &PgPool,
        org_id: i64,
        page_id: i64,
        version: i32,
    ) -> Result<Option<WikiRevisionRow>, DbError> {
        let row = sqlx::query_as::<_, WikiRevisionRow>(
            "SELECT r.id, r.org_id, r.page_id, r.author_id,
                    u.login AS author_login,
                    TRIM(CONCAT(u.firstname, ' ', u.lastname)) AS author_name,
                    r.version, r.text, r.comments, r.created_at
             FROM wiki_content_revisions r
             INNER JOIN users u ON u.org_id = r.org_id AND u.id = r.author_id
             WHERE r.org_id = $1 AND r.page_id = $2 AND r.version = $3",
        )
        .bind(org_id)
        .bind(page_id)
        .bind(version)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }
}
