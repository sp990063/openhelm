use crate::files::{probe_source_attachments, validate_source_files_dir, SourceAttachmentSpec};
use crate::report::{
    MigrateConfig, MigrationReport, OosSkippedTable, PolymorphicBreakdown, TableCountEntry,
};
use crate::schema_probe::{
    probe_schema, SchemaProfile, DEFERRED_V2_V3_TABLES, OOS_TABLE_ALLOWLIST,
};
use crate::transforms::{
    classify_legacy_module, map_legacy_dashboard_widget_identifier, map_legacy_permission,
    ModuleDisposition,
};
use anyhow::bail;
use chrono::Utc;
use sqlx::{PgPool, Postgres, Transaction};
use std::collections::BTreeMap;

const REQUIRED_LEGACY_TABLES: &[&str] = &[
    "users",
    "projects",
    "work_packages",
    "types",
    "statuses",
    "roles",
];

async fn count_if_exists(
    tx: &mut Transaction<'_, Postgres>,
    profile: &SchemaProfile,
    table: &str,
) -> anyhow::Result<i64> {
    if !profile.has_table(table) {
        return Ok(0);
    }
    let sql = format!("SELECT COUNT(*)::bigint FROM \"{table}\"");
    let count: i64 = sqlx::query_scalar(&sql).fetch_one(&mut **tx).await?;
    Ok(count)
}

async fn count_query(tx: &mut Transaction<'_, Postgres>, sql: &str) -> anyhow::Result<i64> {
    let count: i64 = sqlx::query_scalar(sql).fetch_one(&mut **tx).await?;
    Ok(count)
}

pub async fn run_dry_run_probe(
    source_pool: &PgPool,
    target_pool: Option<&PgPool>,
    cfg: &MigrateConfig,
    is_live_preflight: bool,
) -> anyhow::Result<(SchemaProfile, MigrationReport)> {
    let started_at = Utc::now();
    validate_source_files_dir(&cfg.source_files)?;

    if let Some(tpool) = target_pool {
        let _: i32 = sqlx::query_scalar("SELECT 1")
            .fetch_one(tpool)
            .await?;
    }

    let mut tx = source_pool.begin().await?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await?;

    let profile = probe_schema(&mut tx).await?;
    let missing_required: Vec<&str> = REQUIRED_LEGACY_TABLES
        .iter()
        .copied()
        .filter(|t| !profile.has_table(t))
        .collect();
    if !missing_required.is_empty() {
        bail!(
            "Source database is missing required legacy OpenProject table(s): {}",
            missing_required.join(", ")
        );
    }

    let schema_drift = profile.drift_summary();
    let mut tables = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut polymorphic_skipped = Vec::new();

    // Users & Groups
    if profile.has_table("users") {
        let total_users = count_query(&mut tx, "SELECT COUNT(*)::bigint FROM users").await?;
        let user_rows = count_query(
            &mut tx,
            "SELECT COUNT(*)::bigint FROM users WHERE type = 'User'",
        )
        .await?;
        let mut ref_checks = Vec::new();
        let wp_resp_cond = if profile.has_col("work_packages", "responsible_id") {
            " OR wp.responsible_id = u.id"
        } else {
            ""
        };
        ref_checks.push(format!(
            "EXISTS (SELECT 1 FROM work_packages wp WHERE wp.author_id = u.id OR wp.assigned_to_id = u.id{wp_resp_cond})"
        ));
        if profile.has_table("journals") {
            ref_checks.push("EXISTS (SELECT 1 FROM journals j WHERE j.user_id = u.id)".to_string());
        }
        if profile.has_table("attachments") {
            ref_checks
                .push("EXISTS (SELECT 1 FROM attachments a WHERE a.author_id = u.id)".to_string());
        }
        if profile.has_table("queries") {
            ref_checks.push("EXISTS (SELECT 1 FROM queries q WHERE q.user_id = u.id)".to_string());
        }
        if profile.has_table("wiki_pages") && profile.has_col("wiki_pages", "author_id") {
            ref_checks
                .push("EXISTS (SELECT 1 FROM wiki_pages wp WHERE wp.author_id = u.id)".to_string());
        }
        if profile.has_table("wiki_contents") && profile.has_col("wiki_contents", "author_id") {
            ref_checks.push(
                "EXISTS (SELECT 1 FROM wiki_contents wc WHERE wc.author_id = u.id)".to_string(),
            );
        }
        if profile.has_table("wiki_page_journals")
            && profile.has_col("wiki_page_journals", "author_id")
        {
            ref_checks.push(
                "EXISTS (SELECT 1 FROM wiki_page_journals wpj WHERE wpj.author_id = u.id)"
                    .to_string(),
            );
        }
        if profile.has_table("wiki_content_versions")
            && profile.has_col("wiki_content_versions", "author_id")
        {
            ref_checks.push(
                "EXISTS (SELECT 1 FROM wiki_content_versions wcv WHERE wcv.author_id = u.id)"
                    .to_string(),
            );
        }
        if profile.has_table("time_entries") {
            if profile.has_col("time_entries", "logged_by_id") {
                ref_checks.push(
                    "EXISTS (SELECT 1 FROM time_entries te WHERE te.user_id = u.id OR te.logged_by_id = u.id)".to_string(),
                );
            } else {
                ref_checks.push(
                    "EXISTS (SELECT 1 FROM time_entries te WHERE te.user_id = u.id)".to_string(),
                );
            }
        }
        if profile.has_table("cost_entries") {
            if profile.has_col("cost_entries", "logged_by_id") {
                ref_checks.push(
                    "EXISTS (SELECT 1 FROM cost_entries ce WHERE ce.user_id = u.id OR ce.logged_by_id = u.id)".to_string(),
                );
            } else {
                ref_checks.push(
                    "EXISTS (SELECT 1 FROM cost_entries ce WHERE ce.user_id = u.id)".to_string(),
                );
            }
        }
        if profile.has_table("rates") && profile.has_col("rates", "user_id") {
            ref_checks.push("EXISTS (SELECT 1 FROM rates r WHERE r.user_id = u.id)".to_string());
        }
        if profile.has_table("grids") && profile.has_col("grids", "user_id") {
            ref_checks.push("EXISTS (SELECT 1 FROM grids g WHERE g.user_id = u.id)".to_string());
        }
        let deleted_sql = format!(
            "SELECT COUNT(*)::bigint FROM users u
             WHERE u.type IN ('DeletedUser', 'SystemUser', 'AnonymousUser')
               AND ({})",
            ref_checks.join(" OR ")
        );
        let deleted_referenced = count_query(&mut tx, &deleted_sql).await?;
        let group_rows = count_query(
            &mut tx,
            "SELECT COUNT(*)::bigint FROM users WHERE type = 'Group'",
        )
        .await?;
        let other_non_migrated = (total_users - user_rows - deleted_referenced - group_rows).max(0);
        tables.insert(
            "users".to_string(),
            TableCountEntry {
                source_count: total_users,
                migrated_count: user_rows + deleted_referenced,
                skipped_count: group_rows + other_non_migrated,
            },
        );
        tables.insert(
            "groups".to_string(),
            TableCountEntry {
                source_count: group_rows,
                migrated_count: group_rows,
                skipped_count: 0,
            },
        );
    }

    if profile.has_table("group_users") {
        let cnt = count_if_exists(&mut tx, &profile, "group_users").await?;
        tables.insert(
            "group_members".to_string(),
            TableCountEntry {
                source_count: cnt,
                migrated_count: cnt,
                skipped_count: 0,
            },
        );
    }

    if profile.has_table("user_passwords") {
        let total = count_if_exists(&mut tx, &profile, "user_passwords").await?;
        let bcrypt_cnt = count_query(
            &mut tx,
            "SELECT COUNT(DISTINCT user_id)::bigint FROM user_passwords
             WHERE type = 'UserPassword::Bcrypt' OR hashed_password ~ '^\\$2[aby]\\$'",
        )
        .await?;
        tables.insert(
            "user_credentials".to_string(),
            TableCountEntry {
                source_count: total,
                migrated_count: bcrypt_cnt,
                skipped_count: (total - bcrypt_cnt).max(0),
            },
        );
    }

    // Auth providers & external identities
    let ap_cnt = count_if_exists(&mut tx, &profile, "auth_providers").await?;
    let ldap_cnt = count_if_exists(&mut tx, &profile, "ldap_auth_sources").await?;
    tables.insert(
        "auth_providers".to_string(),
        TableCountEntry {
            source_count: ap_cnt + ldap_cnt,
            migrated_count: ap_cnt + ldap_cnt,
            skipped_count: 0,
        },
    );

    let mut ext_cnt = count_if_exists(&mut tx, &profile, "user_auth_provider_links").await?;
    if profile.users_has_identity_url {
        ext_cnt += count_query(
            &mut tx,
            "SELECT COUNT(*)::bigint FROM users WHERE type = 'User' AND identity_url IS NOT NULL AND TRIM(identity_url) <> ''",
        )
        .await?;
    }
    if profile.users_has_ldap_auth_source_id {
        ext_cnt += count_query(
            &mut tx,
            "SELECT COUNT(*)::bigint FROM users WHERE type = 'User' AND ldap_auth_source_id IS NOT NULL",
        )
        .await?;
    }
    tables.insert(
        "external_identities".to_string(),
        TableCountEntry {
            source_count: ext_cnt,
            migrated_count: ext_cnt,
            skipped_count: 0,
        },
    );

    // Roles & permissions
    if profile.has_table("roles") {
        let total_roles = count_if_exists(&mut tx, &profile, "roles").await?;
        let valid_roles = if profile.has_col("roles", "type") {
            count_query(
                &mut tx,
                "SELECT COUNT(*)::bigint FROM roles WHERE COALESCE(type, 'Role') <> 'ProjectQueryRole'",
            )
            .await?
        } else {
            total_roles
        };
        tables.insert(
            "roles".to_string(),
            TableCountEntry {
                source_count: total_roles,
                migrated_count: valid_roles,
                skipped_count: (total_roles - valid_roles).max(0),
            },
        );
    }

    if profile.has_table("role_permissions") {
        let perms: Vec<String> = sqlx::query_scalar("SELECT permission FROM role_permissions")
            .fetch_all(&mut *tx)
            .await?;
        let total = perms.len() as i64;
        let valid = perms
            .iter()
            .filter(|p| map_legacy_permission(p).is_some())
            .count() as i64;
        tables.insert(
            "role_permissions".to_string(),
            TableCountEntry {
                source_count: total,
                migrated_count: valid,
                skipped_count: total - valid,
            },
        );
    }

    // Projects & enabled_modules
    let proj_cnt = count_if_exists(&mut tx, &profile, "projects").await?;
    tables.insert(
        "projects".to_string(),
        TableCountEntry {
            source_count: proj_cnt,
            migrated_count: proj_cnt,
            skipped_count: 0,
        },
    );

    if profile.has_table("enabled_modules") {
        let mod_counts: Vec<(String, i64)> = sqlx::query_as(
            "SELECT name, COUNT(*)::bigint FROM enabled_modules GROUP BY name ORDER BY name",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut total = 0;
        let mut in_scope = 0;
        for (name, cnt) in mod_counts {
            total += cnt;
            let disp = match classify_legacy_module(&name) {
                ModuleDisposition::InScope(mapped) => {
                    in_scope += cnt;
                    format!("migrated:{mapped}")
                }
                ModuleDisposition::Deferred => "deferred_v2_v3".to_string(),
                ModuleDisposition::OutOfScope => "skipped_out_of_scope".to_string(),
            };
            polymorphic_skipped.push(PolymorphicBreakdown {
                category: "enabled_modules".to_string(),
                value: name,
                count: cnt,
                disposition: disp,
            });
        }
        tables.insert(
            "enabled_modules".to_string(),
            TableCountEntry {
                source_count: total,
                migrated_count: in_scope,
                skipped_count: (total - in_scope).max(0),
            },
        );
    }

    // Members & member_roles
    if profile.has_table("members") {
        let mem_sql = if profile.has_col("members", "entity_type") {
            "SELECT COALESCE(entity_type, 'ProjectMembership'), COUNT(*)::bigint
             FROM members GROUP BY 1 ORDER BY 1"
        } else {
            "SELECT 'ProjectMembership', COUNT(*)::bigint FROM members"
        };
        let mem_counts: Vec<(String, i64)> = sqlx::query_as(mem_sql)
            .fetch_all(&mut *tx)
            .await?;
        let mut total = 0;
        let mut mig = 0;
        for (etype, cnt) in mem_counts {
            total += cnt;
            let disp = if etype == "ProjectMembership" || etype == "WorkPackage" {
                mig += cnt;
                "migrated".to_string()
            } else {
                "skipped_out_of_scope".to_string()
            };
            polymorphic_skipped.push(PolymorphicBreakdown {
                category: "members".to_string(),
                value: etype,
                count: cnt,
                disposition: disp,
            });
        }
        tables.insert(
            "project_memberships".to_string(),
            TableCountEntry {
                source_count: total,
                migrated_count: mig,
                skipped_count: total - mig,
            },
        );
    }

    let mr_cnt = count_if_exists(&mut tx, &profile, "member_roles").await?;
    tables.insert(
        "project_member_roles".to_string(),
        TableCountEntry {
            source_count: mr_cnt,
            migrated_count: mr_cnt,
            skipped_count: 0,
        },
    );

    // Metadata tables
    let types_cnt = count_if_exists(&mut tx, &profile, "types").await?;
    tables.insert(
        "wp_types".to_string(),
        TableCountEntry {
            source_count: types_cnt,
            migrated_count: types_cnt,
            skipped_count: 0,
        },
    );
    let statuses_cnt = count_if_exists(&mut tx, &profile, "statuses").await?;
    tables.insert(
        "wp_statuses".to_string(),
        TableCountEntry {
            source_count: statuses_cnt,
            migrated_count: statuses_cnt,
            skipped_count: 0,
        },
    );
    if profile.has_table("enumerations") {
        let total_enum = count_if_exists(&mut tx, &profile, "enumerations").await?;
        let prio_cnt = count_query(
            &mut tx,
            "SELECT COUNT(*)::bigint FROM enumerations WHERE type = 'IssuePriority'",
        )
        .await?;
        tables.insert(
            "priorities".to_string(),
            TableCountEntry {
                source_count: total_enum,
                migrated_count: prio_cnt,
                skipped_count: (total_enum - prio_cnt).max(0),
            },
        );
    }
    let cat_cnt = count_if_exists(&mut tx, &profile, "categories").await?;
    tables.insert(
        "categories".to_string(),
        TableCountEntry {
            source_count: cat_cnt,
            migrated_count: cat_cnt,
            skipped_count: 0,
        },
    );
    let ver_cnt = count_if_exists(&mut tx, &profile, "versions").await?;
    tables.insert(
        "versions".to_string(),
        TableCountEntry {
            source_count: ver_cnt,
            migrated_count: ver_cnt,
            skipped_count: 0,
        },
    );

    let wf_cnt = if profile.has_workflows_status_transitions {
        count_if_exists(&mut tx, &profile, "workflows_status_transitions").await?
    } else {
        count_if_exists(&mut tx, &profile, "workflows").await?
    };
    tables.insert(
        "workflows".to_string(),
        TableCountEntry {
            source_count: wf_cnt,
            migrated_count: wf_cnt,
            skipped_count: 0,
        },
    );

    // Custom fields & options
    let cf_cnt = count_if_exists(&mut tx, &profile, "custom_fields").await?;
    tables.insert(
        "custom_fields".to_string(),
        TableCountEntry {
            source_count: cf_cnt,
            migrated_count: cf_cnt,
            skipped_count: 0,
        },
    );
    let co_cnt = count_if_exists(&mut tx, &profile, "custom_options").await?;
    tables.insert(
        "custom_field_options".to_string(),
        TableCountEntry {
            source_count: co_cnt,
            migrated_count: co_cnt,
            skipped_count: 0,
        },
    );

    // Work Packages & Relations
    let wp_cnt = count_if_exists(&mut tx, &profile, "work_packages").await?;
    tables.insert(
        "work_packages".to_string(),
        TableCountEntry {
            source_count: wp_cnt,
            migrated_count: wp_cnt,
            skipped_count: 0,
        },
    );
    let rel_cnt = count_if_exists(&mut tx, &profile, "relations").await?;
    tables.insert(
        "work_package_relations".to_string(),
        TableCountEntry {
            source_count: rel_cnt,
            migrated_count: rel_cnt,
            skipped_count: 0,
        },
    );

    // Journals polymorphic breakdown
    if profile.has_table("journals") {
        let j_counts: Vec<(String, i64)> = sqlx::query_as(
            "SELECT journable_type, COUNT(*)::bigint FROM journals GROUP BY 1 ORDER BY 1",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut total = 0;
        let mut mig = 0;
        for (jtype, cnt) in j_counts {
            total += cnt;
            let disp = if jtype == "WorkPackage" {
                mig += cnt;
                "migrated".to_string()
            } else if matches!(jtype.as_str(), "WikiContent" | "WikiPage") {
                "migrated_via_wiki_revisions".to_string()
            } else if jtype == "TimeEntry" {
                "skipped_unsupported".to_string()
            } else {
                "skipped_out_of_scope".to_string()
            };
            polymorphic_skipped.push(PolymorphicBreakdown {
                category: "journals".to_string(),
                value: jtype,
                count: cnt,
                disposition: disp,
            });
        }
        tables.insert(
            "journals".to_string(),
            TableCountEntry {
                source_count: total,
                migrated_count: mig,
                skipped_count: total - mig,
            },
        );
    }

    // Attachments polymorphic breakdown + disk check
    let mut attachments_audit = Default::default();
    if profile.has_table("attachments") {
        let a_counts: Vec<(String, i64)> = sqlx::query_as(
            "SELECT COALESCE(container_type, 'NULL'), COUNT(*)::bigint
             FROM attachments GROUP BY 1 ORDER BY 1",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut total = 0;
        let mut mig = 0;
        for (ctype, cnt) in a_counts {
            total += cnt;
            let disp = if matches!(ctype.as_str(), "WorkPackage" | "WikiPage" | "WikiContent") {
                mig += cnt;
                "migrated".to_string()
            } else {
                "skipped_out_of_scope".to_string()
            };
            polymorphic_skipped.push(PolymorphicBreakdown {
                category: "attachments".to_string(),
                value: ctype,
                count: cnt,
                disposition: disp,
            });
        }
        tables.insert(
            "attachments".to_string(),
            TableCountEntry {
                source_count: total,
                migrated_count: mig,
                skipped_count: total - mig,
            },
        );

        let has_file_col = profile.has_col("attachments", "file");
        let file_expr = if has_file_col { "file" } else { "NULL::text" };
        let att_sql = format!(
            "SELECT id, COALESCE(container_id, 0), filename, COALESCE(disk_filename, ''), {file_expr}, COALESCE(filesize, 0)::bigint
             FROM attachments
             WHERE container_type IN ('WorkPackage', 'WikiPage', 'WikiContent')
             ORDER BY id ASC"
        );
        let rows: Vec<(i64, i64, String, String, Option<String>, i64)> =
            sqlx::query_as(&att_sql).fetch_all(&mut *tx).await?;
        let specs: Vec<SourceAttachmentSpec> = rows
            .into_iter()
            .map(
                |(id, container_id, filename, disk_filename, file_col, filesize)| {
                    SourceAttachmentSpec {
                        id,
                        container_id,
                        filename,
                        disk_filename,
                        file_col,
                        filesize,
                    }
                },
            )
            .collect();
        attachments_audit = probe_source_attachments(&cfg.source_files, &specs).await;
        if attachments_audit.missing_on_disk > 0 {
            warnings.push(format!(
                "{} attachment file(s) missing on disk under {}",
                attachments_audit.missing_on_disk,
                cfg.source_files.display()
            ));
        }
    }

    // Watchers polymorphic breakdown
    if profile.has_table("watchers") {
        let w_counts: Vec<(String, i64)> = sqlx::query_as(
            "SELECT watchable_type, COUNT(*)::bigint FROM watchers GROUP BY 1 ORDER BY 1",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut total = 0;
        let mut mig = 0;
        for (wtype, cnt) in w_counts {
            total += cnt;
            let disp = if matches!(wtype.as_str(), "WorkPackage" | "WikiPage") {
                mig += cnt;
                "migrated".to_string()
            } else {
                "skipped_out_of_scope".to_string()
            };
            polymorphic_skipped.push(PolymorphicBreakdown {
                category: "watchers".to_string(),
                value: wtype,
                count: cnt,
                disposition: disp,
            });
        }
        tables.insert(
            "watchers".to_string(),
            TableCountEntry {
                source_count: total,
                migrated_count: mig,
                skipped_count: total - mig,
            },
        );
    }

    let q_total = count_if_exists(&mut tx, &profile, "queries").await?;
    let q_hidden = if profile.has_table("queries") && profile.has_col("queries", "hidden") {
        count_query(
            &mut tx,
            "SELECT COUNT(*)::bigint FROM queries WHERE COALESCE(hidden, FALSE) = TRUE",
        )
        .await?
    } else {
        0
    };
    if q_hidden > 0 {
        polymorphic_skipped.push(PolymorphicBreakdown {
            category: "queries".to_string(),
            value: "hidden_board_query".to_string(),
            count: q_hidden,
            disposition: "migrated_via_board_columns".to_string(),
        });
    }
    tables.insert(
        "saved_queries".to_string(),
        TableCountEntry {
            source_count: q_total,
            migrated_count: (q_total - q_hidden).max(0),
            skipped_count: q_hidden,
        },
    );

    // Working days & Non-working days (v2)
    let wd_cnt = if profile.has_table("settings") {
        let s_cnt = count_query(
            &mut tx,
            "SELECT COUNT(*)::bigint FROM settings WHERE name = 'working_days'",
        )
        .await?;
        if s_cnt > 0 {
            1
        } else if profile.has_table("week_days") {
            let w_cnt = count_if_exists(&mut tx, &profile, "week_days").await?;
            if w_cnt > 0 { 1 } else { 0 }
        } else {
            0
        }
    } else if profile.has_table("week_days") {
        let w_cnt = count_if_exists(&mut tx, &profile, "week_days").await?;
        if w_cnt > 0 { 1 } else { 0 }
    } else {
        0
    };
    tables.insert(
        "working_days".to_string(),
        TableCountEntry {
            source_count: wd_cnt,
            migrated_count: wd_cnt,
            skipped_count: 0,
        },
    );

    let nwd_cnt = count_if_exists(&mut tx, &profile, "non_working_days").await?;
    tables.insert(
        "non_working_days".to_string(),
        TableCountEntry {
            source_count: nwd_cnt,
            migrated_count: nwd_cnt,
            skipped_count: 0,
        },
    );

    // Sprints (modern `sprints` table if non-empty, else classic `version_settings` display IN (2,3) fallback)
    let sprint_cnt = {
        let modern_cnt = if profile.has_table("sprints") {
            count_if_exists(&mut tx, &profile, "sprints").await?
        } else {
            0
        };
        if modern_cnt > 0 {
            modern_cnt
        } else if profile.has_table("version_settings") {
            count_query(
                &mut tx,
                "SELECT COUNT(DISTINCT (project_id, version_id))::bigint
                 FROM version_settings WHERE display IN (2, 3)",
            )
            .await?
        } else {
            0
        }
    };
    tables.insert(
        "sprints".to_string(),
        TableCountEntry {
            source_count: sprint_cnt,
            migrated_count: sprint_cnt,
            skipped_count: 0,
        },
    );

    // Boards & Dashboards polymorphic breakdown on `grids` + `grid_widgets` + `ordered_work_packages`
    let mut boards_mig = 0_i64;
    if profile.has_table("grids") {
        let g_counts: Vec<(String, i64)> = sqlx::query_as(
            "SELECT COALESCE(type, 'NULL'), COUNT(*)::bigint FROM grids GROUP BY 1 ORDER BY 1",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut g_total = 0_i64;
        for (gtype, cnt) in g_counts {
            g_total += cnt;
            let disp = if gtype == "Boards::Grid" {
                boards_mig += cnt;
                "migrated".to_string()
            } else if matches!(gtype.as_str(), "Grids::MyPage" | "Grids::Overview") {
                "migrated_via_grids".to_string()
            } else {
                "skipped_out_of_scope".to_string()
            };
            polymorphic_skipped.push(PolymorphicBreakdown {
                category: "grids".to_string(),
                value: gtype,
                count: cnt,
                disposition: disp,
            });
        }
        tables.insert(
            "boards".to_string(),
            TableCountEntry {
                source_count: g_total,
                migrated_count: boards_mig,
                skipped_count: (g_total - boards_mig).max(0),
            },
        );
    } else {
        tables.insert(
            "boards".to_string(),
            TableCountEntry::default(),
        );
    }

    if profile.has_table("grid_widgets") && profile.has_table("grids") {
        let gw_total = count_if_exists(&mut tx, &profile, "grid_widgets").await?;
        let gw_mig = count_query(
            &mut tx,
            "SELECT COUNT(*)::bigint
             FROM grid_widgets gw
             INNER JOIN grids g ON g.id = gw.grid_id
             WHERE g.type = 'Boards::Grid' AND gw.identifier = 'work_package_query'",
        )
        .await?;
        tables.insert(
            "board_columns".to_string(),
            TableCountEntry {
                source_count: gw_total,
                migrated_count: gw_mig,
                skipped_count: (gw_total - gw_mig).max(0),
            },
        );
    } else {
        tables.insert("board_columns".to_string(), TableCountEntry::default());
    }

    if profile.has_table("ordered_work_packages") {
        let owp_cnt = count_if_exists(&mut tx, &profile, "ordered_work_packages").await?;
        tables.insert(
            "board_cards".to_string(),
            TableCountEntry {
                source_count: owp_cnt,
                migrated_count: owp_cnt,
                skipped_count: 0,
            },
        );
    } else {
        tables.insert("board_cards".to_string(), TableCountEntry::default());
    }

    // v3 Wiki tables
    let wikis_cnt = count_if_exists(&mut tx, &profile, "wikis").await?;
    tables.insert(
        "wikis".to_string(),
        TableCountEntry {
            source_count: wikis_cnt,
            migrated_count: wikis_cnt,
            skipped_count: 0,
        },
    );

    let wiki_pages_cnt = count_if_exists(&mut tx, &profile, "wiki_pages").await?;
    tables.insert(
        "wiki_pages".to_string(),
        TableCountEntry {
            source_count: wiki_pages_cnt,
            migrated_count: wiki_pages_cnt,
            skipped_count: 0,
        },
    );

    let wiki_contents_cnt = if profile.has_wiki_contents {
        count_if_exists(&mut tx, &profile, "wiki_contents").await?
    } else {
        wiki_pages_cnt
    };
    tables.insert(
        "wiki_contents".to_string(),
        TableCountEntry {
            source_count: wiki_contents_cnt,
            migrated_count: wiki_contents_cnt,
            skipped_count: 0,
        },
    );

    let wiki_rev_cnt = if profile.has_wiki_page_journals && profile.has_table("journals") {
        let j_cnt = count_query(
            &mut tx,
            "SELECT COUNT(*)::bigint FROM journals WHERE journable_type IN ('WikiPage', 'WikiContent')",
        )
        .await?;
        if j_cnt > 0 { j_cnt } else { wiki_pages_cnt }
    } else if profile.has_wiki_content_versions {
        let v_cnt = count_if_exists(&mut tx, &profile, "wiki_content_versions").await?;
        if v_cnt > 0 { v_cnt } else { wiki_pages_cnt }
    } else {
        wiki_pages_cnt
    };
    tables.insert(
        "wiki_content_revisions".to_string(),
        TableCountEntry {
            source_count: wiki_rev_cnt,
            migrated_count: wiki_rev_cnt,
            skipped_count: 0,
        },
    );

    let wiki_redir_cnt = count_if_exists(&mut tx, &profile, "wiki_redirects").await?;
    tables.insert(
        "wiki_redirects".to_string(),
        TableCountEntry {
            source_count: wiki_redir_cnt,
            migrated_count: wiki_redir_cnt,
            skipped_count: 0,
        },
    );

    // v3 Time & Costs tables
    let tea_cnt = if profile.has_table("enumerations") {
        count_query(
            &mut tx,
            "SELECT COUNT(*)::bigint FROM enumerations WHERE type = 'TimeEntryActivity'",
        )
        .await?
    } else {
        0
    };
    tables.insert(
        "time_entry_activities".to_string(),
        TableCountEntry {
            source_count: tea_cnt,
            migrated_count: tea_cnt,
            skipped_count: 0,
        },
    );

    let ptea_cnt = count_if_exists(&mut tx, &profile, "time_entry_activities_projects").await?;
    tables.insert(
        "project_time_entry_activities".to_string(),
        TableCountEntry {
            source_count: ptea_cnt,
            migrated_count: ptea_cnt,
            skipped_count: 0,
        },
    );

    let ct_cnt = count_if_exists(&mut tx, &profile, "cost_types").await?;
    tables.insert(
        "cost_types".to_string(),
        TableCountEntry {
            source_count: ct_cnt,
            migrated_count: ct_cnt,
            skipped_count: 0,
        },
    );

    if profile.has_table("rates") {
        let hr_cnt = count_query(
            &mut tx,
            "SELECT COUNT(*)::bigint FROM rates WHERE type IN ('HourlyRate', 'DefaultHourlyRate')",
        )
        .await?;
        let cr_cnt = count_query(
            &mut tx,
            "SELECT COUNT(*)::bigint FROM rates WHERE type = 'CostRate'",
        )
        .await?;
        tables.insert(
            "hourly_rates".to_string(),
            TableCountEntry {
                source_count: hr_cnt,
                migrated_count: hr_cnt,
                skipped_count: 0,
            },
        );
        tables.insert(
            "cost_rates".to_string(),
            TableCountEntry {
                source_count: cr_cnt,
                migrated_count: cr_cnt,
                skipped_count: 0,
            },
        );
    } else {
        tables.insert("hourly_rates".to_string(), TableCountEntry::default());
        tables.insert("cost_rates".to_string(), TableCountEntry::default());
    }

    let te_cnt = count_if_exists(&mut tx, &profile, "time_entries").await?;
    tables.insert(
        "time_entries".to_string(),
        TableCountEntry {
            source_count: te_cnt,
            migrated_count: te_cnt,
            skipped_count: 0,
        },
    );

    let ce_cnt = count_if_exists(&mut tx, &profile, "cost_entries").await?;
    tables.insert(
        "cost_entries".to_string(),
        TableCountEntry {
            source_count: ce_cnt,
            migrated_count: ce_cnt,
            skipped_count: 0,
        },
    );

    // v3 Dashboard Grids & Grid Widgets (Grids::MyPage + Grids::Overview)
    if profile.has_table("grids") {
        let dash_total = count_query(
            &mut tx,
            "SELECT COUNT(*)::bigint FROM grids WHERE type IN ('Grids::MyPage', 'Grids::Overview')",
        )
        .await?;
        tables.insert(
            "grids".to_string(),
            TableCountEntry {
                source_count: dash_total,
                migrated_count: dash_total,
                skipped_count: 0,
            },
        );
    } else {
        tables.insert("grids".to_string(), TableCountEntry::default());
    }

    if profile.has_table("grid_widgets") && profile.has_table("grids") {
        let dash_widgets: Vec<(String, String)> = sqlx::query_as(
            "SELECT g.type, gw.identifier
             FROM grid_widgets gw
             INNER JOIN grids g ON g.id = gw.grid_id
             WHERE g.type IN ('Grids::MyPage', 'Grids::Overview')",
        )
        .fetch_all(&mut *tx)
        .await?;
        let total = dash_widgets.len() as i64;
        let mut mig = 0_i64;
        let mut oos_by_ident: BTreeMap<String, i64> = BTreeMap::new();
        for (gtype, ident) in dash_widgets {
            let gt = if gtype == "Grids::MyPage" {
                "my_page"
            } else {
                "project_overview"
            };
            if map_legacy_dashboard_widget_identifier(gt, &ident).is_some() {
                mig += 1;
            } else {
                *oos_by_ident.entry(ident).or_default() += 1;
            }
        }
        for (ident, cnt) in oos_by_ident {
            polymorphic_skipped.push(PolymorphicBreakdown {
                category: "grid_widgets".to_string(),
                value: ident,
                count: cnt,
                disposition: "skipped_out_of_scope".to_string(),
            });
        }
        tables.insert(
            "grid_widgets".to_string(),
            TableCountEntry {
                source_count: total,
                migrated_count: mig,
                skipped_count: (total - mig).max(0),
            },
        );
    } else {
        tables.insert("grid_widgets".to_string(), TableCountEntry::default());
    }

    // Explicit OOS tables
    let mut out_of_scope_skipped_tables = Vec::new();
    for &oos_table in OOS_TABLE_ALLOWLIST {
        if profile.has_table(oos_table) {
            let cnt = count_if_exists(&mut tx, &profile, oos_table).await?;
            out_of_scope_skipped_tables.push(OosSkippedTable {
                table: oos_table.to_string(),
                row_count: cnt,
            });
        }
    }

    // Deferred M3/M4 tables
    let mut deferred_v2_v3_tables = Vec::new();
    for &def_table in DEFERRED_V2_V3_TABLES {
        if profile.has_table(def_table) {
            let cnt = count_if_exists(&mut tx, &profile, def_table).await?;
            deferred_v2_v3_tables.push(OosSkippedTable {
                table: def_table.to_string(),
                row_count: cnt,
            });
        }
    }

    if profile.has_table("tokens") {
        let tok_cnt = count_if_exists(&mut tx, &profile, "tokens").await?;
        if tok_cnt > 0 {
            warnings.push(format!(
                "Skipped {tok_cnt} legacy API/session token(s): Rails peppered HMAC tokens require user re-issuance"
            ));
        }
    }

    if attachments_audit.size_mismatches > 0 {
        warnings.push(format!(
            "{} attachment file(s) have byte size mismatches against legacy attachments.filesize",
            attachments_audit.size_mismatches
        ));
    }

    tx.commit().await?;

    let status = if is_live_preflight {
        "preflight_ok".to_string()
    } else if attachments_audit.missing_on_disk > 0 || attachments_audit.size_mismatches > 0 {
        "dry_run_warnings".to_string()
    } else {
        "dry_run_ok".to_string()
    };

    let report = MigrationReport {
        mode: if is_live_preflight {
            "preflight".to_string()
        } else {
            "dry_run".to_string()
        },
        status,
        org_id: cfg.org_id,
        started_at,
        finished_at: Utc::now(),
        schema_drift,
        tables,
        out_of_scope_skipped_tables,
        polymorphic_skipped,
        deferred_v2_v3_tables,
        attachments_audit,
        sequences_calibrated: Vec::new(),
        warnings,
    };

    Ok((profile, report))
}
