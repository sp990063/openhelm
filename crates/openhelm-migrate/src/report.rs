use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct MigrateConfig {
    pub source_pg: String,
    pub source_files: PathBuf,
    pub target_pg: String,
    pub target_files: PathBuf,
    pub org_id: i64,
    pub dry_run: bool,
    pub allow_size_mismatch: bool,
    pub report_json: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SchemaDriftSummary {
    pub workflow_layout: String,
    pub status_layout: String,
    pub auth_link_layout: String,
    pub custom_field_layout: String,
    pub custom_action_layout: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct TableCountEntry {
    pub source_count: i64,
    pub migrated_count: i64,
    pub skipped_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OosSkippedTable {
    pub table: String,
    pub row_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PolymorphicBreakdown {
    pub category: String,
    pub value: String,
    pub count: i64,
    pub disposition: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MissingAttachment {
    pub id: i64,
    pub container_id: i64,
    pub filename: String,
    pub expected_path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct AttachmentsAudit {
    pub checked: i64,
    pub copied_and_verified: i64,
    pub missing_on_disk: i64,
    pub size_mismatches: i64,
    pub sha256_mismatches: i64,
    pub bytes_copied: u64,
    pub missing_files: Vec<MissingAttachment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationReport {
    pub mode: String,
    pub status: String,
    pub org_id: i64,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub schema_drift: SchemaDriftSummary,
    pub tables: BTreeMap<String, TableCountEntry>,
    pub out_of_scope_skipped_tables: Vec<OosSkippedTable>,
    pub polymorphic_skipped: Vec<PolymorphicBreakdown>,
    pub deferred_v2_v3_tables: Vec<OosSkippedTable>,
    pub attachments_audit: AttachmentsAudit,
    pub sequences_calibrated: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn format_report_summary(report: &MigrationReport) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "openhelm-migrate [{}] status={} org_id={}",
        report.mode, report.status, report.org_id
    ));
    lines.push(format!(
        "Schema drift: workflows={}, statuses={}, auth_links={}, custom_fields={}, custom_actions={}",
        report.schema_drift.workflow_layout,
        report.schema_drift.status_layout,
        report.schema_drift.auth_link_layout,
        report.schema_drift.custom_field_layout,
        report.schema_drift.custom_action_layout
    ));
    lines.push("Table parity summary:".to_string());
    for (name, entry) in &report.tables {
        lines.push(format!(
            "  - {:<26} source={:<6} migrated={:<6} skipped={}",
            name, entry.source_count, entry.migrated_count, entry.skipped_count
        ));
    }
    if !report.out_of_scope_skipped_tables.is_empty() {
        lines.push("Out-of-scope tables skipped:".to_string());
        for oos in &report.out_of_scope_skipped_tables {
            lines.push(format!("  - {:<30} rows={}", oos.table, oos.row_count));
        }
    }
    if !report.polymorphic_skipped.is_empty() {
        lines.push("Polymorphic & module dispositions:".to_string());
        for p in &report.polymorphic_skipped {
            lines.push(format!(
                "  - {}:{} = {} ({})",
                p.category, p.value, p.count, p.disposition
            ));
        }
    }
    lines.push(format!(
        "Attachments audit: checked={}, copied_verified={}, missing={}, size_mismatches={}, sha256_mismatches={}, bytes={}",
        report.attachments_audit.checked,
        report.attachments_audit.copied_and_verified,
        report.attachments_audit.missing_on_disk,
        report.attachments_audit.size_mismatches,
        report.attachments_audit.sha256_mismatches,
        report.attachments_audit.bytes_copied
    ));
    if !report.attachments_audit.missing_files.is_empty() {
        for m in &report.attachments_audit.missing_files {
            lines.push(format!(
                "  ! missing attachment id={} wp=#{} file={} expected={} ({})",
                m.id, m.container_id, m.filename, m.expected_path, m.reason
            ));
        }
    }
    if !report.warnings.is_empty() {
        lines.push("Warnings:".to_string());
        for w in &report.warnings {
            lines.push(format!("  ! {w}"));
        }
    }
    lines.join("\n")
}
