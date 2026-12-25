use anyhow::{bail, Context};
use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use openhelm_core::Permission;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleDisposition {
    InScope(&'static str),
    OutOfScope,
    Deferred,
}

pub fn classify_legacy_module(name: &str) -> ModuleDisposition {
    match name.trim() {
        "work_package_tracking" => ModuleDisposition::InScope("work_package_tracking"),
        "gantt" => ModuleDisposition::InScope("gantt"),
        "board_view" | "boards" => ModuleDisposition::InScope("boards"),
        "backlogs" => ModuleDisposition::InScope("backlogs"),
        "calendar_view" | "calendar" => ModuleDisposition::InScope("calendar"),
        "team_planner_view" | "team_planner" => ModuleDisposition::InScope("team_planner"),
        "wiki" => ModuleDisposition::InScope("wiki"),
        "costs" | "time_and_costs" => ModuleDisposition::InScope("time_and_costs"),
        "meetings" | "news" | "forums" | "documents" | "budgets" | "costs_budgets"
        | "storages" | "repository" | "bim" | "github" | "gitlab" | "activity" => {
            ModuleDisposition::OutOfScope
        }
        _ => ModuleDisposition::OutOfScope,
    }
}

pub fn map_legacy_permission(perm: &str) -> Option<&'static str> {
    let trimmed = perm.trim();
    if trimmed.contains("meeting")
        || trimmed.contains("news")
        || trimmed.contains("message")
        || trimmed.contains("forum")
        || trimmed.contains("document")
        || trimmed.contains("budget")
        || trimmed.contains("file_link")
        || trimmed.contains("changeset")
        || trimmed.contains("repository")
        || trimmed.contains("bim")
        || trimmed.contains("storage")
    {
        return None;
    }

    let normalized = match trimmed {
        "add_work_package_comments" => "add_work_package_notes",
        "edit_own_work_package_comments" => "edit_own_work_package_notes",
        "add_work_package_attachments" => "add_attachments",
        "delete_work_package_attachments" => "delete_attachments",
        "add_work_package_watchers" | "delete_work_package_watchers" => {
            "manage_work_package_watchers"
        }
        "manage_user" => "manage_users",
        "show_board_views" | "manage_board_views" => "manage_boards",
        "create_sprints"
        | "start_complete_sprint"
        | "manage_sprint_items"
        | "manage_backlogs_configuration"
        | "share_sprint"
        | "update_sprints" => "manage_sprints",
        "view_sprints" | "view_master_backlog" => "view_work_packages",
        // v3 Wiki aliases
        "view_wiki_edits" | "export_wiki_pages" => "view_wiki_pages",
        "rename_wiki_pages" | "change_wiki_parent_page" | "manage_wiki_menu" => {
            "edit_wiki_pages"
        }
        "delete_wiki_pages_attachments" => "delete_attachments",
        // v3 Time & Costs aliases
        "log_own_time" => "log_time",
        "view_own_hourly_rate" => "view_own_hourly_rates",
        "edit_own_hourly_rate" | "manage_default_hourly_rates" => "edit_hourly_rates",
        "log_own_costs" => "log_costs",
        other => other,
    };

    Permission::from_str_opt(normalized).map(Permission::as_str)
}

pub fn map_user_status(status: i32) -> &'static str {
    match status {
        1 => "active",
        2 => "registered",
        3 => "locked",
        4 => "invited",
        5 => "deleted",
        _ => "locked",
    }
}

pub fn map_role_type(role_type: Option<&str>) -> Option<&'static str> {
    match role_type.map(str::trim) {
        Some("ProjectQueryRole") => None,
        Some("GlobalRole") => Some("global"),
        Some("WorkPackageRole") => Some("work_package"),
        _ => Some("project"),
    }
}

pub fn map_project_status_code(code: Option<i32>) -> Option<&'static str> {
    match code {
        Some(0) => Some("on_track"),
        Some(1) => Some("at_risk"),
        Some(2) => Some("off_track"),
        Some(3) => Some("not_started"),
        Some(4) => Some("finished"),
        Some(5) => Some("discontinued"),
        _ => None,
    }
}

pub fn normalize_legacy_relation(
    from_id: i64,
    to_id: i64,
    rel_type: &str,
) -> Option<(i64, i64, &'static str)> {
    if from_id == to_id {
        return None;
    }
    match rel_type.trim() {
        "blocked" => Some((to_id, from_id, "blocks")),
        "duplicated" => Some((to_id, from_id, "duplicates")),
        "required" => Some((to_id, from_id, "requires")),
        "blocks" => Some((from_id, to_id, "blocks")),
        "precedes" => Some((from_id, to_id, "precedes")),
        "follows" => Some((from_id, to_id, "follows")),
        "relates" => Some((from_id, to_id, "relates")),
        "duplicates" => Some((from_id, to_id, "duplicates")),
        "includes" => Some((from_id, to_id, "includes")),
        "requires" => Some((from_id, to_id, "requires")),
        "partof" => Some((from_id, to_id, "partof")),
        _ => None,
    }
}

/// Computes `ltree` paths via topological BFS from roots (`parent_id = None` or missing parent).
/// Returns `(ordered_ids_topological, id -> ltree_path)`. Errors if a cycle prevents full visit.
pub fn build_ltree_paths(
    nodes: &[(i64, Option<i64>)],
) -> anyhow::Result<(Vec<i64>, HashMap<i64, String>)> {
    let mut node_set = HashSet::with_capacity(nodes.len());
    let mut parent_of = HashMap::with_capacity(nodes.len());
    for &(id, parent) in nodes {
        node_set.insert(id);
        parent_of.insert(id, parent);
    }

    let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut roots = Vec::new();
    for &(id, parent) in nodes {
        match parent {
            Some(pid) if pid != id && node_set.contains(&pid) => {
                children.entry(pid).or_default().push(id);
            }
            _ => roots.push(id),
        }
    }
    roots.sort_unstable();

    let mut queue = VecDeque::new();
    let mut paths = HashMap::with_capacity(nodes.len());
    let mut ordered = Vec::with_capacity(nodes.len());

    for root in roots {
        paths.insert(root, root.to_string());
        queue.push_back(root);
    }

    while let Some(curr) = queue.pop_front() {
        ordered.push(curr);
        let curr_path = paths.get(&curr).cloned().unwrap_or_else(|| curr.to_string());
        if let Some(kids) = children.get_mut(&curr) {
            kids.sort_unstable();
            for &kid in kids.iter() {
                if paths.contains_key(&kid) {
                    bail!("Cycle detected in hierarchy at node {kid}");
                }
                paths.insert(kid, format!("{curr_path}.{kid}"));
                queue.push_back(kid);
            }
        }
    }

    if ordered.len() != node_set.len() {
        bail!(
            "Cycle detected in hierarchy: visited {} of {} nodes",
            ordered.len(),
            node_set.len()
        );
    }

    Ok((ordered, paths))
}

pub fn derive_field_key(name: &str, legacy_id: i64, used: &mut HashSet<String>) -> String {
    let mut slug = String::new();
    let mut prev_underscore = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_underscore = false;
        } else if !prev_underscore && !slug.is_empty() {
            slug.push('_');
            prev_underscore = true;
        }
    }
    let slug = slug.trim_matches('_').to_string();
    let base = if slug.is_empty() {
        format!("cf_{legacy_id}")
    } else if slug.starts_with(|c: char| c.is_ascii_digit()) {
        format!("cf_{slug}")
    } else {
        slug
    };

    if used.insert(base.clone()) {
        return base;
    }
    let dedup = format!("{base}_{legacy_id}");
    used.insert(dedup.clone());
    dedup
}

pub fn map_field_format(fmt: &str) -> &'static str {
    match fmt.trim() {
        "string" => "string",
        "text" => "text",
        "link" => "link",
        "int" => "int",
        "float" => "float",
        "list" => "list",
        "date" => "date",
        "datetime" => "datetime",
        "bool" => "bool",
        "user" => "user",
        "version" => "version",
        _ => "string",
    }
}

#[derive(Debug, Clone)]
pub struct CustomFieldMeta {
    pub legacy_id: i64,
    pub target_id: i64,
    pub customized_type: String,
    pub field_key: String,
    pub field_format: String,
    pub multi_value: bool,
}

pub fn coerce_custom_value(
    field_format: &str,
    raw: &str,
    option_map: &HashMap<i64, String>,
    user_map: &HashMap<i64, i64>,
    version_map: &HashMap<i64, i64>,
) -> Option<Value> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    match field_format {
        "list" => {
            if let Ok(opt_id) = trimmed.parse::<i64>() {
                if let Some(label) = option_map.get(&opt_id) {
                    return Some(Value::String(label.clone()));
                }
            }
            Some(Value::String(trimmed.to_string()))
        }
        "int" => trimmed.parse::<i64>().ok().map(|n| json!(n)),
        "user" => trimmed
            .parse::<i64>()
            .ok()
            .and_then(|uid| user_map.get(&uid).copied().or(Some(uid)))
            .map(|uid| json!(uid)),
        "version" => trimmed
            .parse::<i64>()
            .ok()
            .and_then(|vid| version_map.get(&vid).copied().or(Some(vid)))
            .map(|vid| json!(vid)),
        "float" => trimmed
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .and_then(|f| serde_json::Number::from_f64(f).map(Value::Number)),
        "bool" => match trimmed.to_ascii_lowercase().as_str() {
            "t" | "true" | "1" | "yes" | "y" => Some(Value::Bool(true)),
            "f" | "false" | "0" | "no" | "n" => Some(Value::Bool(false)),
            _ => None,
        },
        _ => Some(Value::String(raw.to_string())),
    }
}

pub fn aggregate_custom_values(
    rows: &[(i64, String)],
    cf_by_legacy_id: &HashMap<i64, CustomFieldMeta>,
    option_map: &HashMap<i64, String>,
    user_map: &HashMap<i64, i64>,
    version_map: &HashMap<i64, i64>,
) -> Value {
    let mut obj = Map::new();
    let mut multi_buckets: BTreeMap<String, Vec<Value>> = BTreeMap::new();

    for (legacy_cf_id, raw_val) in rows {
        let Some(cf) = cf_by_legacy_id.get(legacy_cf_id) else {
            continue;
        };
        let Some(coerced) = coerce_custom_value(
            &cf.field_format,
            raw_val,
            option_map,
            user_map,
            version_map,
        ) else {
            continue;
        };
        if cf.multi_value {
            multi_buckets
                .entry(cf.field_key.clone())
                .or_default()
                .push(coerced);
        } else {
            obj.insert(cf.field_key.clone(), coerced);
        }
    }

    for (k, vals) in multi_buckets {
        obj.insert(k, Value::Array(vals));
    }

    Value::Object(obj)
}

pub fn html_or_textile_to_markdown(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    static RE_SCRIPT: OnceLock<Regex> = OnceLock::new();
    static RE_STYLE: OnceLock<Regex> = OnceLock::new();
    static RE_SCRIPT_UNCLOSED: OnceLock<Regex> = OnceLock::new();
    static RE_STYLE_UNCLOSED: OnceLock<Regex> = OnceLock::new();
    static RE_STRONG: OnceLock<Regex> = OnceLock::new();
    static RE_EM: OnceLock<Regex> = OnceLock::new();
    static RE_CODE: OnceLock<Regex> = OnceLock::new();
    static RE_PRE: OnceLock<Regex> = OnceLock::new();
    static RE_LINK: OnceLock<Regex> = OnceLock::new();
    static RE_HEADING: OnceLock<Regex> = OnceLock::new();
    static RE_LI: OnceLock<Regex> = OnceLock::new();
    static RE_BR: OnceLock<Regex> = OnceLock::new();
    static RE_P_OPEN: OnceLock<Regex> = OnceLock::new();
    static RE_P_CLOSE: OnceLock<Regex> = OnceLock::new();
    static RE_STRIP_TAGS: OnceLock<Regex> = OnceLock::new();
    static RE_UNCLOSED_TAG: OnceLock<Regex> = OnceLock::new();
    static RE_MULTI_NL: OnceLock<Regex> = OnceLock::new();

    let re_script =
        RE_SCRIPT.get_or_init(|| Regex::new(r"(?is)<script\b[^>]*>.*?</script>").unwrap());
    let re_style =
        RE_STYLE.get_or_init(|| Regex::new(r"(?is)<style\b[^>]*>.*?</style>").unwrap());
    let re_script_unclosed =
        RE_SCRIPT_UNCLOSED.get_or_init(|| Regex::new(r"(?is)<script\b.*$").unwrap());
    let re_style_unclosed =
        RE_STYLE_UNCLOSED.get_or_init(|| Regex::new(r"(?is)<style\b.*$").unwrap());
    let re_strong = RE_STRONG
        .get_or_init(|| Regex::new(r"(?is)<(?:strong|b)\b[^>]*>(.*?)</(?:strong|b)>").unwrap());
    let re_em =
        RE_EM.get_or_init(|| Regex::new(r"(?is)<(?:em|i)\b[^>]*>(.*?)</(?:em|i)>").unwrap());
    let re_code = RE_CODE.get_or_init(|| Regex::new(r"(?is)<code\b[^>]*>(.*?)</code>").unwrap());
    let re_pre = RE_PRE.get_or_init(|| Regex::new(r"(?is)<pre\b[^>]*>(.*?)</pre>").unwrap());
    let re_link = RE_LINK.get_or_init(|| {
        Regex::new(r#"(?is)<a\b[^>]*href=["']([^"']+)["'][^>]*>(.*?)</a>"#).unwrap()
    });
    let re_heading = RE_HEADING
        .get_or_init(|| Regex::new(r"(?is)<h([1-6])\b[^>]*>(.*?)</h[1-6]>").unwrap());
    let re_li = RE_LI.get_or_init(|| Regex::new(r"(?is)<li\b[^>]*>(.*?)</li>").unwrap());
    let re_br = RE_BR.get_or_init(|| Regex::new(r"(?i)<br\s*/?>").unwrap());
    let re_p_open = RE_P_OPEN.get_or_init(|| Regex::new(r"(?i)<p\b[^>]*>").unwrap());
    let re_p_close = RE_P_CLOSE.get_or_init(|| Regex::new(r"(?i)</p>").unwrap());
    let re_strip_tags = RE_STRIP_TAGS.get_or_init(|| Regex::new(r"(?s)<[^>]+>").unwrap());
    let re_unclosed_tag =
        RE_UNCLOSED_TAG.get_or_init(|| Regex::new(r"(?is)<[a-z!/][^>]*$").unwrap());
    let re_multi_nl = RE_MULTI_NL.get_or_init(|| Regex::new(r"\n{3,}").unwrap());

    let mut out = trimmed.replace("\r\n", "\n");
    if out.contains('<') {
        for _ in 0..8 {
            let next = re_script.replace_all(&out, "");
            let next = re_style.replace_all(&next, "");
            let next = next.into_owned();
            if next == out {
                break;
            }
            out = next;
        }
        out = re_script_unclosed.replace_all(&out, "").to_string();
        out = re_style_unclosed.replace_all(&out, "").to_string();

        if out.contains('<') && out.contains('>') {
            out = re_pre.replace_all(&out, "\n```\n$1\n```\n").to_string();
            out = re_heading
                .replace_all(&out, |caps: &regex::Captures<'_>| {
                    let level: usize = caps[1].parse().unwrap_or(1).clamp(1, 6);
                    let hashes = "#".repeat(level);
                    format!("\n{hashes} {}\n", caps[2].trim())
                })
                .to_string();
            out = re_link
                .replace_all(&out, |caps: &regex::Captures<'_>| {
                    let href = caps[1].trim();
                    let label = &caps[2];
                    if is_safe_markdown_href(href) {
                        format!("[{label}]({href})")
                    } else {
                        label.to_string()
                    }
                })
                .to_string();
            out = re_strong.replace_all(&out, "**$1**").to_string();
            out = re_em.replace_all(&out, "*$1*").to_string();
            out = re_code.replace_all(&out, "`$1`").to_string();
            out = re_li.replace_all(&out, "- $1\n").to_string();
            out = re_br.replace_all(&out, "\n").to_string();
            out = re_p_open.replace_all(&out, "").to_string();
            out = re_p_close.replace_all(&out, "\n\n").to_string();
            for _ in 0..8 {
                let next = re_strip_tags.replace_all(&out, "").into_owned();
                if next == out {
                    break;
                }
                out = next;
            }
        }
        out = re_unclosed_tag.replace_all(&out, "").to_string();
    }

    // Textile heading `h1. Title` -> `# Title`
    let mut normalized_lines = Vec::new();
    for line in out.lines() {
        let l = line.trim_end();
        if let Some(rest) = l.strip_prefix("h1. ") {
            normalized_lines.push(format!("# {rest}"));
        } else if let Some(rest) = l.strip_prefix("h2. ") {
            normalized_lines.push(format!("## {rest}"));
        } else if let Some(rest) = l.strip_prefix("h3. ") {
            normalized_lines.push(format!("### {rest}"));
        } else {
            normalized_lines.push(l.to_string());
        }
    }
    out = normalized_lines.join("\n");

    out = out
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");

    re_multi_nl.replace_all(out.trim(), "\n\n").to_string()
}

fn is_safe_markdown_href(href: &str) -> bool {
    let normalized: String = href
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    if normalized.is_empty() || normalized.starts_with("//") {
        return false;
    }
    if normalized.starts_with("http://")
        || normalized.starts_with("https://")
        || normalized.starts_with("mailto:")
        || normalized.starts_with('/')
        || normalized.starts_with('#')
    {
        return true;
    }
    // Reject explicit schemes (javascript:, data:, vbscript:, etc.) while allowing simple relative paths
    let before_delim = normalized
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    !before_delim.contains(':')
}

pub fn sanitize_attachment_filename(raw: &str) -> String {
    let base = std::path::Path::new(raw)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("attachment.bin");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('.');
    if trimmed.is_empty() {
        "attachment.bin".to_string()
    } else {
        trimmed.chars().take(180).collect()
    }
}

/// Normalize journal validity intervals so every version is strictly non-empty and consecutive
/// versions never overlap (`[lower[i], lower[i+1])`, last version `[lower[last], None)`).
pub fn normalize_journal_validity_periods(
    timestamps: &[DateTime<Utc>],
) -> Vec<(DateTime<Utc>, Option<DateTime<Utc>>)> {
    if timestamps.is_empty() {
        return Vec::new();
    }
    let mut lowers = Vec::with_capacity(timestamps.len());
    for (idx, &ts) in timestamps.iter().enumerate() {
        if idx == 0 {
            lowers.push(ts);
        } else {
            let min_next = lowers[idx - 1] + Duration::microseconds(1);
            lowers.push(if ts >= min_next { ts } else { min_next });
        }
    }

    let mut ranges = Vec::with_capacity(lowers.len());
    for i in 0..lowers.len() {
        let upper = if i + 1 < lowers.len() {
            Some(lowers[i + 1])
        } else {
            None
        };
        ranges.push((lowers[i], upper));
    }
    ranges
}

#[derive(Debug, Clone, Default)]
pub struct WpJournalSnapshot {
    pub type_id: Option<i64>,
    pub status_id: Option<i64>,
    pub priority_id: Option<i64>,
    pub category_id: Option<i64>,
    pub version_id: Option<i64>,
    pub assigned_to_id: Option<i64>,
    pub responsible_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub subject: String,
    pub description: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub duration: Option<i32>,
    pub done_ratio: i32,
    pub estimated_hours: Option<f64>,
    pub story_points: Option<i32>,
    pub sprint_id: Option<i64>,
    pub custom_fields: BTreeMap<String, Value>,
    pub attachments: BTreeMap<i64, String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JournalDiffEntry {
    pub field_name: String,
    pub old_value: Option<Value>,
    pub new_value: Option<Value>,
}

pub fn compute_wp_journal_diffs(
    prev: Option<&WpJournalSnapshot>,
    curr: &WpJournalSnapshot,
) -> Vec<JournalDiffEntry> {
    let mut diffs = Vec::new();

    let push_if_changed = |diffs: &mut Vec<JournalDiffEntry>,
                           name: &str,
                           old_v: Option<Value>,
                           new_v: Option<Value>| {
        if old_v != new_v {
            diffs.push(JournalDiffEntry {
                field_name: name.to_string(),
                old_value: old_v,
                new_value: new_v,
            });
        }
    };

    match prev {
        None => {
            push_if_changed(&mut diffs, "subject", None, Some(json!(curr.subject)));
            if let Some(v) = curr.type_id {
                push_if_changed(&mut diffs, "type_id", None, Some(json!(v)));
            }
            if let Some(v) = curr.status_id {
                push_if_changed(&mut diffs, "status_id", None, Some(json!(v)));
            }
            if let Some(v) = curr.priority_id {
                push_if_changed(&mut diffs, "priority_id", None, Some(json!(v)));
            }
            if let Some(v) = curr.category_id {
                push_if_changed(&mut diffs, "category_id", None, Some(json!(v)));
            }
            if let Some(v) = curr.version_id {
                push_if_changed(&mut diffs, "version_id", None, Some(json!(v)));
            }
            if let Some(v) = curr.assigned_to_id {
                push_if_changed(&mut diffs, "assigned_to_id", None, Some(json!(v)));
            }
            if let Some(v) = curr.responsible_id {
                push_if_changed(&mut diffs, "responsible_id", None, Some(json!(v)));
            }
            if let Some(v) = curr.parent_id {
                push_if_changed(&mut diffs, "parent_id", None, Some(json!(v)));
            }
            if let Some(ref v) = curr.description {
                push_if_changed(&mut diffs, "description", None, Some(json!(v)));
            }
            if let Some(v) = curr.start_date {
                push_if_changed(
                    &mut diffs,
                    "start_date",
                    None,
                    Some(json!(v.format("%Y-%m-%d").to_string())),
                );
            }
            if let Some(v) = curr.due_date {
                push_if_changed(
                    &mut diffs,
                    "due_date",
                    None,
                    Some(json!(v.format("%Y-%m-%d").to_string())),
                );
            }
            if let Some(v) = curr.duration {
                push_if_changed(&mut diffs, "duration", None, Some(json!(v)));
            }
            if curr.done_ratio != 0 {
                push_if_changed(&mut diffs, "done_ratio", None, Some(json!(curr.done_ratio)));
            }
            if let Some(v) = curr.estimated_hours {
                push_if_changed(&mut diffs, "estimated_hours", None, Some(json!(v)));
            }
            if let Some(v) = curr.story_points {
                push_if_changed(&mut diffs, "story_points", None, Some(json!(v)));
            }
            if let Some(v) = curr.sprint_id {
                push_if_changed(&mut diffs, "sprint_id", None, Some(json!(v)));
            }
            for (k, v) in &curr.custom_fields {
                push_if_changed(&mut diffs, &format!("custom_field:{k}"), None, Some(v.clone()));
            }
            for (att_id, fname) in &curr.attachments {
                push_if_changed(
                    &mut diffs,
                    &format!("attachment:{att_id}"),
                    None,
                    Some(json!(fname)),
                );
            }
        }
        Some(p) => {
            push_if_changed(
                &mut diffs,
                "subject",
                Some(json!(p.subject)),
                Some(json!(curr.subject)),
            );
            push_if_changed(
                &mut diffs,
                "type_id",
                p.type_id.map(|v| json!(v)),
                curr.type_id.map(|v| json!(v)),
            );
            push_if_changed(
                &mut diffs,
                "status_id",
                p.status_id.map(|v| json!(v)),
                curr.status_id.map(|v| json!(v)),
            );
            push_if_changed(
                &mut diffs,
                "priority_id",
                p.priority_id.map(|v| json!(v)),
                curr.priority_id.map(|v| json!(v)),
            );
            push_if_changed(
                &mut diffs,
                "category_id",
                p.category_id.map(|v| json!(v)),
                curr.category_id.map(|v| json!(v)),
            );
            push_if_changed(
                &mut diffs,
                "version_id",
                p.version_id.map(|v| json!(v)),
                curr.version_id.map(|v| json!(v)),
            );
            push_if_changed(
                &mut diffs,
                "assigned_to_id",
                p.assigned_to_id.map(|v| json!(v)),
                curr.assigned_to_id.map(|v| json!(v)),
            );
            push_if_changed(
                &mut diffs,
                "responsible_id",
                p.responsible_id.map(|v| json!(v)),
                curr.responsible_id.map(|v| json!(v)),
            );
            push_if_changed(
                &mut diffs,
                "parent_id",
                p.parent_id.map(|v| json!(v)),
                curr.parent_id.map(|v| json!(v)),
            );
            push_if_changed(
                &mut diffs,
                "description",
                p.description.as_ref().map(|v| json!(v)),
                curr.description.as_ref().map(|v| json!(v)),
            );
            push_if_changed(
                &mut diffs,
                "start_date",
                p.start_date.map(|v| json!(v.format("%Y-%m-%d").to_string())),
                curr.start_date
                    .map(|v| json!(v.format("%Y-%m-%d").to_string())),
            );
            push_if_changed(
                &mut diffs,
                "due_date",
                p.due_date.map(|v| json!(v.format("%Y-%m-%d").to_string())),
                curr.due_date
                    .map(|v| json!(v.format("%Y-%m-%d").to_string())),
            );
            push_if_changed(
                &mut diffs,
                "duration",
                p.duration.map(|v| json!(v)),
                curr.duration.map(|v| json!(v)),
            );
            push_if_changed(
                &mut diffs,
                "done_ratio",
                Some(json!(p.done_ratio)),
                Some(json!(curr.done_ratio)),
            );
            push_if_changed(
                &mut diffs,
                "estimated_hours",
                p.estimated_hours.map(|v| json!(v)),
                curr.estimated_hours.map(|v| json!(v)),
            );
            push_if_changed(
                &mut diffs,
                "story_points",
                p.story_points.map(|v| json!(v)),
                curr.story_points.map(|v| json!(v)),
            );
            push_if_changed(
                &mut diffs,
                "sprint_id",
                p.sprint_id.map(|v| json!(v)),
                curr.sprint_id.map(|v| json!(v)),
            );

            let mut all_cf_keys = HashSet::new();
            all_cf_keys.extend(p.custom_fields.keys().cloned());
            all_cf_keys.extend(curr.custom_fields.keys().cloned());
            let mut sorted_cf: Vec<String> = all_cf_keys.into_iter().collect();
            sorted_cf.sort();
            for k in sorted_cf {
                push_if_changed(
                    &mut diffs,
                    &format!("custom_field:{k}"),
                    p.custom_fields.get(&k).cloned(),
                    curr.custom_fields.get(&k).cloned(),
                );
            }

            let mut all_att_ids = HashSet::new();
            all_att_ids.extend(p.attachments.keys().copied());
            all_att_ids.extend(curr.attachments.keys().copied());
            let mut sorted_att: Vec<i64> = all_att_ids.into_iter().collect();
            sorted_att.sort_unstable();
            for att_id in sorted_att {
                push_if_changed(
                    &mut diffs,
                    &format!("attachment:{att_id}"),
                    p.attachments.get(&att_id).map(|s| json!(s)),
                    curr.attachments.get(&att_id).map(|s| json!(s)),
                );
            }
        }
    }

    diffs
}

// ---------------------------------------------------------------------------
// Clean-room bounded ActiveRecord YAML subset parser (no anchors/aliases)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum YamlNode {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Seq(Vec<YamlNode>),
    Map(Vec<(String, YamlNode)>),
}

impl YamlNode {
    pub fn as_str_lossy(&self) -> Option<String> {
        match self {
            YamlNode::Str(s) => Some(s.clone()),
            YamlNode::Int(n) => Some(n.to_string()),
            YamlNode::Float(f) => Some(f.to_string()),
            YamlNode::Bool(b) => Some(b.to_string()),
            YamlNode::Null => None,
            YamlNode::Seq(_) | YamlNode::Map(_) => None,
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            YamlNode::Null => Value::Null,
            YamlNode::Bool(b) => Value::Bool(*b),
            YamlNode::Int(n) => json!(n),
            YamlNode::Float(f) => serde_json::Number::from_f64(*f)
                .map(Value::Number)
                .unwrap_or(Value::Null),
            YamlNode::Str(s) => Value::String(s.clone()),
            YamlNode::Seq(items) => Value::Array(items.iter().map(YamlNode::to_json).collect()),
            YamlNode::Map(entries) => {
                let mut map = Map::new();
                for (k, v) in entries {
                    map.insert(k.clone(), v.to_json());
                }
                Value::Object(map)
            }
        }
    }
}

#[derive(Debug, Clone)]
struct YamlLine {
    indent: usize,
    text: String,
}

pub fn parse_rails_yaml_safe(input: &str) -> anyhow::Result<YamlNode> {
    let mut lines = Vec::new();
    for raw_line in input.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed == "---" || trimmed == "..." || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('&')
            || trimmed.starts_with('*')
            || has_unquoted_yaml_anchor_or_alias(trimmed)
        {
            bail!("YAML anchors and aliases are disallowed for safety");
        }
        if raw_line
            .chars()
            .take_while(|c| c.is_whitespace())
            .any(|c| c == '\t')
        {
            bail!("Tabs in YAML indentation are unsupported");
        }
        let indent = raw_line.chars().take_while(|c| *c == ' ').count();
        lines.push(YamlLine {
            indent,
            text: trimmed.to_string(),
        });
    }

    if lines.is_empty() {
        return Ok(YamlNode::Null);
    }

    let (node, _) = parse_yaml_block(&lines, 0, lines[0].indent, 0)?;
    Ok(node)
}

fn parse_yaml_block(
    lines: &[YamlLine],
    idx: usize,
    base_indent: usize,
    depth: usize,
) -> anyhow::Result<(YamlNode, usize)> {
    if depth > 32 {
        bail!("YAML nesting depth limit exceeded");
    }
    if idx >= lines.len() {
        return Ok((YamlNode::Null, idx));
    }

    let first = &lines[idx];
    if first.text == "-" || first.text.starts_with("- ") {
        parse_yaml_seq(lines, idx, first.indent, depth + 1)
    } else if split_yaml_kv(&first.text).is_some() {
        parse_yaml_map(lines, idx, base_indent, depth + 1)
    } else {
        Ok((parse_yaml_scalar(&first.text), idx + 1))
    }
}

fn parse_yaml_seq(
    lines: &[YamlLine],
    mut idx: usize,
    seq_indent: usize,
    depth: usize,
) -> anyhow::Result<(YamlNode, usize)> {
    let mut items = Vec::new();
    while idx < lines.len() {
        let line = &lines[idx];
        if line.indent < seq_indent || !(line.text == "-" || line.text.starts_with("- ")) {
            break;
        }
        if line.indent > seq_indent {
            break;
        }

        let after_dash = line.text.strip_prefix('-').unwrap_or("").trim();
        if after_dash.is_empty() {
            idx += 1;
            if idx < lines.len() && lines[idx].indent > seq_indent {
                let child_indent = lines[idx].indent;
                let (child, next_idx) = parse_yaml_block(lines, idx, child_indent, depth + 1)?;
                items.push(child);
                idx = next_idx;
            } else {
                items.push(YamlNode::Null);
            }
        } else if after_dash == "-" || after_dash.starts_with("- ") {
            // Nested compact sequence item (`- - :id` followed by `  - :desc`)
            let nested_indent = seq_indent + 2;
            let mut synth = vec![YamlLine {
                indent: nested_indent,
                text: after_dash.to_string(),
            }];
            let mut look = idx + 1;
            while look < lines.len() && lines[look].indent >= nested_indent {
                synth.push(lines[look].clone());
                look += 1;
            }
            let (child, consumed) = parse_yaml_seq(&synth, 0, nested_indent, depth + 1)?;
            items.push(child);
            idx += consumed;
        } else if let Some((k, v)) = split_yaml_kv(after_dash) {
            let mut map_entries = Vec::new();
            let key = normalize_yaml_key(k);
            let nested_indent = seq_indent + 2;
            if v.is_empty() {
                idx += 1;
                if idx < lines.len() && lines[idx].indent > nested_indent {
                    let child_indent = lines[idx].indent;
                    let (child, next_idx) = parse_yaml_block(lines, idx, child_indent, depth + 1)?;
                    map_entries.push((key, child));
                    idx = next_idx;
                } else {
                    map_entries.push((key, YamlNode::Null));
                }
            } else {
                map_entries.push((key, parse_yaml_scalar(v)));
                idx += 1;
            }
            if idx < lines.len() && lines[idx].indent == nested_indent && split_yaml_kv(&lines[idx].text).is_some() {
                let (YamlNode::Map(more), next_idx) =
                    parse_yaml_map(lines, idx, nested_indent, depth + 1)?
                else {
                    unreachable!();
                };
                map_entries.extend(more);
                idx = next_idx;
            }
            items.push(YamlNode::Map(map_entries));
        } else {
            items.push(parse_yaml_scalar(after_dash));
            idx += 1;
        }
    }
    Ok((YamlNode::Seq(items), idx))
}

fn parse_yaml_map(
    lines: &[YamlLine],
    mut idx: usize,
    map_indent: usize,
    depth: usize,
) -> anyhow::Result<(YamlNode, usize)> {
    let mut entries = Vec::new();
    while idx < lines.len() {
        let line = &lines[idx];
        if line.indent < map_indent {
            break;
        }
        if line.indent > map_indent {
            break;
        }
        if line.text == "-" || line.text.starts_with("- ") {
            break;
        }
        let Some((raw_k, raw_v)) = split_yaml_kv(&line.text) else {
            break;
        };
        let key = normalize_yaml_key(raw_k);
        if raw_v.is_empty() {
            idx += 1;
            if idx < lines.len()
                && (lines[idx].indent > map_indent
                    || (lines[idx].indent == map_indent
                        && (lines[idx].text == "-" || lines[idx].text.starts_with("- "))))
            {
                let child_indent = lines[idx].indent;
                let (child, next_idx) = parse_yaml_block(lines, idx, child_indent, depth + 1)?;
                entries.push((key, child));
                idx = next_idx;
            } else {
                entries.push((key, YamlNode::Null));
            }
        } else {
            entries.push((key, parse_yaml_scalar(raw_v)));
            idx += 1;
        }
    }
    Ok((YamlNode::Map(entries), idx))
}

fn split_yaml_kv(line: &str) -> Option<(&str, &str)> {
    let mut in_single = false;
    let mut in_double = false;
    let bytes = line.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'\'' if !in_double => in_single = !in_single,
            b'"' if !in_single => in_double = !in_double,
            b':' if !in_single && !in_double => {
                // Ruby symbol prefix `:operator: o` starts with `:`, ignore index 0
                if i == 0 {
                    continue;
                }
                let next_is_sep = bytes.get(i + 1).is_none_or(|c| c.is_ascii_whitespace());
                if next_is_sep {
                    let k = line[..i].trim();
                    let v = line[i + 1..].trim();
                    return Some((k, v));
                }
            }
            _ => {}
        }
    }
    None
}

fn normalize_yaml_key(raw: &str) -> String {
    let stripped = unquote_yaml(raw.trim());
    stripped.strip_prefix(':').unwrap_or(&stripped).to_string()
}

fn parse_yaml_scalar(raw: &str) -> YamlNode {
    let t = raw.trim();
    if t.starts_with("!ruby/object:Syck::DefaultKey") {
        return YamlNode::Str("=".to_string());
    }
    if t == "[]" {
        return YamlNode::Seq(Vec::new());
    }
    if t == "{}" {
        return YamlNode::Map(Vec::new());
    }
    if t.starts_with('[') && t.ends_with(']') {
        let inner = t[1..t.len() - 1].trim();
        if inner.is_empty() {
            return YamlNode::Seq(Vec::new());
        }
        let items = split_yaml_inline_seq(inner)
            .into_iter()
            .map(|part| parse_yaml_scalar(part.trim()))
            .collect();
        return YamlNode::Seq(items);
    }
    if matches!(t, "null" | "Null" | "NULL" | "~") {
        return YamlNode::Null;
    }
    if matches!(t, "true" | "True" | "TRUE") {
        return YamlNode::Bool(true);
    }
    if matches!(t, "false" | "False" | "FALSE") {
        return YamlNode::Bool(false);
    }
    if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
    {
        return YamlNode::Str(unquote_yaml(t));
    }
    if let Ok(n) = t.parse::<i64>() {
        return YamlNode::Int(n);
    }
    if let Ok(f) = t.parse::<f64>() {
        if f.is_finite() {
            return YamlNode::Float(f);
        }
    }
    let clean = t.strip_prefix(':').unwrap_or(t);
    YamlNode::Str(clean.to_string())
}

fn unquote_yaml(s: &str) -> String {
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s[1..s.len() - 1]
            .replace("\\\"", "\"")
            .replace("\\\\", "\\")
    } else if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        s[1..s.len() - 1].replace("''", "'")
    } else {
        s.to_string()
    }
}

fn has_unquoted_yaml_anchor_or_alias(line: &str) -> bool {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut in_single = false;
    let mut in_double = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' => in_single = true,
            b'"' => in_double = true,
            b'#' if i == 0 || bytes[i - 1].is_ascii_whitespace() => break,
            b'&' | b'*' => {
                let prev_ok = i == 0
                    || bytes[i - 1].is_ascii_whitespace()
                    || matches!(bytes[i - 1], b':' | b'[' | b',' | b'-');
                let next_ok = i + 1 < bytes.len()
                    && (bytes[i + 1].is_ascii_alphanumeric()
                        || matches!(bytes[i + 1], b'_' | b'-'));
                if prev_ok && next_ok {
                    return true;
                }
            }
            _ => {}
        }
        i += 1;
    }
    false
}

fn split_yaml_inline_seq(inner: &str) -> Vec<&str> {
    let bytes = inner.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    let mut in_single = false;
    let mut in_double = false;
    let mut depth = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' => in_single = true,
            b'"' => in_double = true,
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                out.push(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(&inner[start..]);
    out
}

pub fn map_query_field_name(raw: &str, cf_id_map: &HashMap<i64, i64>) -> String {
    let trimmed = raw.trim().strip_prefix(':').unwrap_or(raw.trim());
    if let Some(old_cf) = trimmed.strip_prefix("cf_") {
        if let Ok(old_id) = old_cf.parse::<i64>() {
            let target_id = cf_id_map.get(&old_id).copied().unwrap_or(old_id);
            return format!("custom_field_{target_id}");
        }
    }
    if let Some(old_cf) = trimmed.strip_prefix("custom_field_") {
        if let Ok(old_id) = old_cf.parse::<i64>() {
            let target_id = cf_id_map.get(&old_id).copied().unwrap_or(old_id);
            return format!("custom_field_{target_id}");
        }
    }
    trimmed.to_string()
}

pub struct QueryIdMaps<'a> {
    pub cf_id_map: &'a HashMap<i64, i64>,
    pub status_id_map: &'a HashMap<i64, i64>,
    pub type_id_map: &'a HashMap<i64, i64>,
    pub priority_id_map: &'a HashMap<i64, i64>,
    pub user_id_map: &'a HashMap<i64, i64>,
    pub version_id_map: &'a HashMap<i64, i64>,
    pub category_id_map: &'a HashMap<i64, i64>,
    pub project_id_map: &'a HashMap<i64, i64>,
}

fn remap_filter_values(field: &str, values: &[YamlNode], maps: &QueryIdMaps<'_>) -> Vec<Value> {
    let id_map: Option<&HashMap<i64, i64>> = match field {
        "status" | "status_id" => Some(maps.status_id_map),
        "type" | "type_id" => Some(maps.type_id_map),
        "priority" | "priority_id" => Some(maps.priority_id_map),
        "assigned_to" | "assigned_to_id" | "author" | "author_id" | "responsible"
        | "responsible_id" => Some(maps.user_id_map),
        "version" | "version_id" | "fixed_version" | "fixed_version_id" => {
            Some(maps.version_id_map)
        }
        "category" | "category_id" => Some(maps.category_id_map),
        "project" | "project_id" | "only_subproject_id" | "subproject_id" => {
            Some(maps.project_id_map)
        }
        _ => None,
    };

    values
        .iter()
        .map(|node| {
            if let Some(m) = id_map {
                match node {
                    YamlNode::Int(n) => {
                        let mapped = m.get(n).copied().unwrap_or(*n);
                        json!(mapped)
                    }
                    YamlNode::Str(s) => {
                        if let Ok(n) = s.trim().parse::<i64>() {
                            let mapped = m.get(&n).copied().unwrap_or(n);
                            json!(mapped.to_string())
                        } else {
                            Value::String(s.clone())
                        }
                    }
                    other => other.to_json(),
                }
            } else {
                node.to_json()
            }
        })
        .collect()
}

pub fn convert_legacy_query(
    raw_filters: Option<&str>,
    raw_columns: Option<&str>,
    raw_sort: Option<&str>,
    raw_group_by: Option<&str>,
    timeline_zoom_level: i32,
    maps: &QueryIdMaps<'_>,
) -> anyhow::Result<(Value, Value, Value, Option<String>, String)> {
    // 1. Filters
    let filters_json = if let Some(raw) = raw_filters.filter(|s| !s.trim().is_empty()) {
        let parsed = parse_rails_yaml_safe(raw).context("parsing legacy query filters YAML")?;
        let mut out = Vec::new();
        match parsed {
            YamlNode::Map(entries) => {
                for (field_raw, spec) in entries {
                    let mapped_field = map_query_field_name(&field_raw, maps.cf_id_map);
                    if let YamlNode::Map(spec_map) = spec {
                        let mut op = "=".to_string();
                        let mut vals: Vec<YamlNode> = Vec::new();
                        for (k, v) in spec_map {
                            match k.as_str() {
                                "operator" => {
                                    if let Some(s) = v.as_str_lossy() {
                                        op = s;
                                    }
                                }
                                "values" => match v {
                                    YamlNode::Seq(seq) => vals = seq,
                                    YamlNode::Null => vals = Vec::new(),
                                    other => vals = vec![other],
                                },
                                _ => {}
                            }
                        }
                        let remapped_vals = remap_filter_values(&mapped_field, &vals, maps);
                        out.push(json!({
                            "field": mapped_field,
                            "operator": op,
                            "values": remapped_vals,
                        }));
                    }
                }
            }
            YamlNode::Seq(items) => {
                for item in items {
                    if let YamlNode::Map(m) = item {
                        let mut field = String::new();
                        let mut op = "=".to_string();
                        let mut vals = Vec::new();
                        for (k, v) in m {
                            match k.as_str() {
                                "field" => field = v.as_str_lossy().unwrap_or_default(),
                                "operator" => op = v.as_str_lossy().unwrap_or_else(|| "=".into()),
                                "values" => match v {
                                    YamlNode::Seq(seq) => vals = seq,
                                    YamlNode::Null => vals = Vec::new(),
                                    other => vals = vec![other],
                                },
                                _ => {}
                            }
                        }
                        if !field.is_empty() {
                            let mapped_field = map_query_field_name(&field, maps.cf_id_map);
                            let remapped_vals = remap_filter_values(&mapped_field, &vals, maps);
                            out.push(json!({
                                "field": mapped_field,
                                "operator": op,
                                "values": remapped_vals,
                            }));
                        }
                    }
                }
            }
            _ => {}
        }
        Value::Array(out)
    } else {
        json!([])
    };

    // 2. Columns
    let columns_json = if let Some(raw) = raw_columns.filter(|s| !s.trim().is_empty()) {
        let parsed = parse_rails_yaml_safe(raw).context("parsing legacy query column_names")?;
        if let YamlNode::Seq(items) = parsed {
            let cols: Vec<Value> = items
                .into_iter()
                .filter_map(|n| n.as_str_lossy())
                .map(|c| Value::String(map_query_field_name(&c, maps.cf_id_map)))
                .collect();
            Value::Array(cols)
        } else {
            json!(["id", "subject", "type", "status", "priority", "assigned_to", "updated_at"])
        }
    } else {
        json!(["id", "subject", "type", "status", "priority", "assigned_to", "updated_at"])
    };

    // 3. Sort criteria
    let sort_json = if let Some(raw) = raw_sort.filter(|s| !s.trim().is_empty()) {
        let parsed = parse_rails_yaml_safe(raw).context("parsing legacy query sort_criteria")?;
        if let YamlNode::Seq(pairs) = parsed {
            let mut out = Vec::new();
            for pair in pairs {
                if let YamlNode::Seq(elems) = pair {
                    if let Some(col_raw) = elems.first().and_then(YamlNode::as_str_lossy) {
                        let col = map_query_field_name(&col_raw, maps.cf_id_map);
                        let dir = elems
                            .get(1)
                            .and_then(YamlNode::as_str_lossy)
                            .map(|d| if d.eq_ignore_ascii_case("asc") { "asc" } else { "desc" })
                            .unwrap_or("desc");
                        out.push(json!([col, dir]));
                    }
                }
            }
            if out.is_empty() {
                json!([["id", "desc"]])
            } else {
                Value::Array(out)
            }
        } else {
            json!([["id", "desc"]])
        }
    } else {
        json!([["id", "desc"]])
    };

    let group_by = raw_group_by
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|g| map_query_field_name(g, maps.cf_id_map));

    let zoom = match timeline_zoom_level {
        1 => "weeks",
        2 => "months",
        3 => "quarters",
        4 => "years",
        5 => "auto",
        _ => "days",
    }
    .to_string();

    Ok((filters_json, columns_json, sort_json, group_by, zoom))
}

pub fn parse_legacy_working_days(raw: &str) -> anyhow::Result<Vec<u8>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(vec![1, 2, 3, 4, 5]);
    }

    let mut days = Vec::new();
    if trimmed.starts_with('[') {
        if let Ok(arr) = serde_json::from_str::<Vec<Value>>(trimmed) {
            for item in arr {
                if let Some(n) = item.as_i64().or_else(|| item.as_str().and_then(|s| s.trim().parse().ok())) {
                    if (1..=7).contains(&n) {
                        days.push(n as u8);
                    }
                }
            }
        }
    }

    if days.is_empty() && (trimmed.contains('\n') || trimmed.starts_with("---")) {
        if let Ok(YamlNode::Seq(seq)) = parse_rails_yaml_safe(trimmed) {
            for node in seq {
                if let Some(n) = match node {
                    YamlNode::Int(n) => Some(n),
                    YamlNode::Str(ref s) => s.trim().parse::<i64>().ok(),
                    _ => None,
                } {
                    if (1..=7).contains(&n) {
                        days.push(n as u8);
                    }
                }
            }
        }
    }

    if days.is_empty() {
        for part in trimmed.split(',') {
            if let Ok(n) = part.trim().parse::<i64>() {
                if (1..=7).contains(&n) {
                    days.push(n as u8);
                }
            }
        }
    }

    days.sort_unstable();
    days.dedup();
    if days.is_empty() {
        Ok(vec![1, 2, 3, 4, 5])
    } else {
        Ok(days)
    }
}

pub fn parse_serialized_options(raw: Option<&str>) -> Value {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return json!({});
    };
    if text.starts_with('{') || text.starts_with('[') {
        if let Ok(v) = serde_json::from_str::<Value>(text) {
            return v;
        }
    }
    if let Ok(node) = parse_rails_yaml_safe(text) {
        return node.to_json();
    }
    json!({})
}

pub fn map_legacy_board_mode(
    board_type: Option<&str>,
    attribute: Option<&str>,
    cf_id_map: &HashMap<i64, i64>,
) -> (&'static str, Option<i64>) {
    let btype = board_type.map(str::trim).unwrap_or("free");
    if btype.eq_ignore_ascii_case("free") || attribute.is_none() {
        return ("free", None);
    }
    let attr = attribute.unwrap_or("").trim();
    match attr {
        "status" | "status_id" => ("status", None),
        "assignee" | "assigned_to" | "assigned_to_id" => ("assignee", None),
        "version" | "version_id" => ("version", None),
        "subproject" | "project" | "project_id" => ("subproject", None),
        "subtasks" | "parent_child" | "parent-child" => ("parent_child", None),
        other => {
            let cf_num = other
                .strip_prefix("cf_")
                .or_else(|| other.strip_prefix("custom_field_"))
                .and_then(|s| s.parse::<i64>().ok());
            if let Some(old_cf_id) = cf_num {
                let target_cf_id = cf_id_map.get(&old_cf_id).copied().unwrap_or(old_cf_id);
                ("custom_field", Some(target_cf_id))
            } else {
                ("free", None)
            }
        }
    }
}

pub fn extract_board_column_match_value(
    mode: &str,
    target_cf_id: Option<i64>,
    widget_opts: &Value,
    query_filters_raw: Option<&str>,
    maps: &QueryIdMaps<'_>,
    cf_option_id_to_value: &HashMap<i64, String>,
) -> Option<Value> {
    if mode == "free" {
        return None;
    }

    // Collect filters from widget_opts["filters"] (JSON array/map) OR query_filters_raw (YAML)
    let mut parsed_filters: Vec<(String, String, Vec<Value>)> = Vec::new();
    if let Some(arr) = widget_opts.get("filters").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(obj) = item.as_object() {
                if let (Some(f), Some(spec)) = (obj.get("field").and_then(|v| v.as_str()), obj.get("operator")) {
                    let op = spec.as_str().unwrap_or("=").to_string();
                    let vals = obj
                        .get("values")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    parsed_filters.push((f.to_string(), op, vals));
                } else {
                    for (k, v) in obj {
                        if let Some(spec) = v.as_object() {
                            let op = spec
                                .get("operator")
                                .and_then(|x| x.as_str())
                                .unwrap_or("=")
                                .to_string();
                            let vals = spec
                                .get("values")
                                .and_then(|x| x.as_array())
                                .cloned()
                                .unwrap_or_default();
                            parsed_filters.push((k.clone(), op, vals));
                        }
                    }
                }
            }
        }
    }

    if parsed_filters.is_empty() {
        if let Some(raw_q) = query_filters_raw {
            let empty_id_map = HashMap::new();
            let noop_maps = QueryIdMaps {
                cf_id_map: &empty_id_map,
                status_id_map: &empty_id_map,
                type_id_map: &empty_id_map,
                priority_id_map: &empty_id_map,
                user_id_map: &empty_id_map,
                version_id_map: &empty_id_map,
                category_id_map: &empty_id_map,
                project_id_map: &empty_id_map,
            };
            if let Ok((Value::Array(arr), _, _, _, _)) =
                convert_legacy_query(Some(raw_q), None, None, None, 0, &noop_maps)
            {
                for item in arr {
                    if let (Some(f), Some(op), Some(vals)) = (
                        item.get("field").and_then(|v| v.as_str()),
                        item.get("operator").and_then(|v| v.as_str()),
                        item.get("values").and_then(|v| v.as_array()),
                    ) {
                        parsed_filters.push((f.to_string(), op.to_string(), vals.clone()));
                    }
                }
            }
        }
    }

    let first_i64 = |vals: &[Value], id_map: Option<&HashMap<i64, i64>>| -> Option<i64> {
        let v = vals.first()?;
        let raw_id = v
            .as_i64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))?;
        Some(id_map.and_then(|m| m.get(&raw_id).copied()).unwrap_or(raw_id))
    };

    for (field, op, vals) in parsed_filters {
        let f_norm = field.trim().strip_prefix(':').unwrap_or(field.trim());
        match mode {
            "status" if matches!(f_norm, "status" | "status_id") => {
                if op == "!*" {
                    return Some(Value::Null);
                }
                if let Some(id) = first_i64(&vals, Some(maps.status_id_map)) {
                    return Some(json!(id));
                }
            }
            "assignee" if matches!(f_norm, "assigned_to" | "assigned_to_id") => {
                if op == "!*" {
                    return Some(Value::Null);
                }
                if let Some(id) = first_i64(&vals, Some(maps.user_id_map)) {
                    return Some(json!(id));
                }
            }
            "version" if matches!(f_norm, "version" | "version_id" | "fixed_version" | "fixed_version_id") => {
                if op == "!*" {
                    return Some(Value::Null);
                }
                if let Some(id) = first_i64(&vals, Some(maps.version_id_map)) {
                    return Some(json!(id));
                }
            }
            "subproject" if matches!(f_norm, "only_subproject_id" | "subproject_id" | "project" | "project_id") => {
                if let Some(id) = first_i64(&vals, Some(maps.project_id_map)) {
                    return Some(json!(id));
                }
            }
            "parent_child" if matches!(f_norm, "parent" | "parent_id") => {
                if op == "!*" {
                    return Some(Value::Null);
                }
                if let Some(id) = first_i64(&vals, None) {
                    return Some(json!(id));
                }
            }
            "custom_field" => {
                let mapped_cf = map_query_field_name(f_norm, maps.cf_id_map);
                let expected_field = target_cf_id.map(|id| format!("custom_field_{id}"));
                if expected_field.as_deref() == Some(mapped_cf.as_str()) {
                    if op == "!*" {
                        return Some(Value::Null);
                    }
                    if let Some(v) = vals.first() {
                        if let Some(s) = v.as_str() {
                            if let Ok(opt_id) = s.trim().parse::<i64>() {
                                if let Some(label) = cf_option_id_to_value.get(&opt_id) {
                                    return Some(json!(label));
                                }
                            }
                            return Some(json!(s));
                        }
                        return Some(v.clone());
                    }
                }
            }
            _ => {}
        }
    }

    None
}

// ---------------------------------------------------------------------------
// v3 Helpers: Wiki, Time & Costs, and Dashboards (Grids)
// ---------------------------------------------------------------------------

pub fn normalize_currency(raw: Option<&str>) -> String {
    let cleaned: String = raw
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if (3..=8).contains(&cleaned.len()) {
        cleaned
    } else {
        "USD".to_string()
    }
}

pub fn convert_legacy_start_time_minutes(
    spent_on: NaiveDate,
    minutes: i32,
    time_zone: Option<&str>,
) -> DateTime<Utc> {
    let clamped = minutes.clamp(0, 1439) as u32;
    let hour = clamped / 60;
    let minute = clamped % 60;
    let naive_dt = spent_on
        .and_hms_opt(hour, minute, 0)
        .unwrap_or_else(|| spent_on.and_hms_opt(0, 0, 0).expect("valid midnight"));

    if let Some(tz_raw) = time_zone.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(offset) = parse_fixed_offset_hint(tz_raw) {
            if let Some(local) = offset.from_local_datetime(&naive_dt).single() {
                return local.with_timezone(&Utc);
            }
        }
    }
    DateTime::<Utc>::from_naive_utc_and_offset(naive_dt, Utc)
}

fn parse_fixed_offset_hint(tz: &str) -> Option<chrono::FixedOffset> {
    use chrono::FixedOffset;
    if tz.eq_ignore_ascii_case("UTC") || tz.eq_ignore_ascii_case("Etc/UTC") || tz == "Z" {
        return FixedOffset::east_opt(0);
    }
    if tz.eq_ignore_ascii_case("Asia/Hong_Kong") || tz.eq_ignore_ascii_case("Hong Kong") {
        return FixedOffset::east_opt(8 * 3600);
    }
    let trimmed = tz.strip_prefix("UTC").or_else(|| tz.strip_prefix("GMT")).unwrap_or(tz).trim();
    if let Some(sign) = trimmed.chars().next().filter(|&c| c == '+' || c == '-') {
        let rest = &trimmed[1..];
        let (h_str, m_str) = if let Some((h, m)) = rest.split_once(':') {
            (h, m)
        } else if rest.len() == 4 {
            (&rest[..2], &rest[2..])
        } else {
            (rest, "0")
        };
        if let (Ok(h), Ok(m)) = (h_str.parse::<i32>(), m_str.parse::<i32>()) {
            if (0..=23).contains(&h) && (0..=59).contains(&m) {
                let secs = (h * 3600) + (m * 60);
                return if sign == '-' {
                    FixedOffset::west_opt(secs)
                } else {
                    FixedOffset::east_opt(secs)
                };
            }
        }
    }
    None
}

pub fn normalize_wiki_slug_or_fallback(raw: &str, fallback_id: i64) -> String {
    let cleaned = raw.trim().replace(['/', '\\'], "-").replace("..", "-");
    if let Ok(slug) = openhelm_core::normalize_wiki_slug(&cleaned) {
        return slug;
    }
    format!("page-{fallback_id}")
}

pub fn map_legacy_dashboard_widget_identifier(
    grid_type: &str,
    legacy_ident: &str,
) -> Option<&'static str> {
    let ident = legacy_ident.trim();
    match grid_type {
        "my_page" => match ident {
            "work_packages_assigned" | "my_work_packages" => Some("my_work_packages"),
            "work_packages_created" | "reported_work_packages" => Some("reported_work_packages"),
            "work_packages_watched" | "watched_work_packages" => Some("watched_work_packages"),
            "work_packages_calendar" | "calendar" => Some("calendar"),
            "time_entries_current_user" => Some("time_entries_current_user"),
            "time_entries_summary" => Some("time_entries_summary"),
            "recent_notifications" => Some("recent_notifications"),
            "custom_text" => Some("custom_text"),
            "work_packages_table" => Some("work_packages_table"),
            "pending_my_approval" => Some("pending_my_approval"),
            _ => None,
        },
        "project_overview" => match ident {
            "project_description" => Some("project_description"),
            "project_status" => Some("project_status"),
            "subitems" | "subprojects" => Some("subprojects"),
            "work_packages_overview" => Some("work_packages_overview"),
            "project_members" => Some("project_members"),
            "members" => Some("members"),
            "time_costs_summary" => Some("time_costs_summary"),
            "wiki_page" => Some("wiki_page"),
            "pending_my_approval" => Some("pending_my_approval"),
            "my_work_packages" | "work_packages_assigned" => Some("my_work_packages"),
            "work_packages_table" => Some("work_packages_table"),
            "custom_text" => Some("custom_text"),
            _ => None,
        },
        _ => None,
    }
}

pub fn normalize_dashboard_widget_options(
    mapped_ident: &str,
    raw_options: Option<&str>,
) -> (Option<String>, Value) {
    let parsed = parse_serialized_options(raw_options);
    let mut obj = match parsed {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    let title = obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if mapped_ident == "custom_text" {
        if let Some(raw_text) = obj
            .get("text")
            .and_then(|v| v.as_str())
            .or_else(|| obj.get("markdown").and_then(|v| v.as_str()))
            .map(str::to_string)
        {
            let md = html_or_textile_to_markdown(&raw_text);
            obj.insert("markdown".to_string(), Value::String(md));
        }
    }

    (title, Value::Object(obj))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn test_normalize_legacy_relation_reversals_and_all_8_types() {
        assert_eq!(
            normalize_legacy_relation(1240, 1234, "blocked"),
            Some((1234, 1240, "blocks"))
        );
        assert_eq!(
            normalize_legacy_relation(1250, 1240, "duplicated"),
            Some((1240, 1250, "duplicates"))
        );
        assert_eq!(
            normalize_legacy_relation(1250, 1234, "required"),
            Some((1234, 1250, "requires"))
        );
        assert_eq!(
            normalize_legacy_relation(1245, 102, "follows"),
            Some((1245, 102, "follows"))
        );
        assert_eq!(
            normalize_legacy_relation(102, 1240, "precedes"),
            Some((102, 1240, "precedes"))
        );
        assert_eq!(
            normalize_legacy_relation(102, 101, "relates"),
            Some((102, 101, "relates"))
        );
        assert_eq!(
            normalize_legacy_relation(1245, 101, "includes"),
            Some((1245, 101, "includes"))
        );
        assert_eq!(
            normalize_legacy_relation(1245, 1250, "partof"),
            Some((1245, 1250, "partof"))
        );
        assert_eq!(normalize_legacy_relation(101, 101, "blocks"), None);
        assert_eq!(normalize_legacy_relation(101, 102, "unknown"), None);
    }

    #[test]
    fn test_build_ltree_paths_hierarchy_and_cycle_guard() {
        let nodes = vec![(1234, Some(102)), (101, None), (102, Some(101))];
        let (order, paths) = build_ltree_paths(&nodes).unwrap();
        assert_eq!(order, vec![101, 102, 1234]);
        assert_eq!(paths[&101], "101");
        assert_eq!(paths[&102], "101.102");
        assert_eq!(paths[&1234], "101.102.1234");

        let cycle = vec![(1, Some(2)), (2, Some(1))];
        assert!(build_ltree_paths(&cycle).is_err());
    }

    #[test]
    fn test_html_or_textile_to_markdown() {
        let html = r#"<p>Updated status and <strong>risk</strong> for <a href="https://example.org">#102</a> &amp; <code>core</code></p>"#;
        assert_eq!(
            html_or_textile_to_markdown(html),
            "Updated status and **risk** for [#102](https://example.org) & `core`"
        );
        assert_eq!(
            html_or_textile_to_markdown("h1. Heading\nBody"),
            "# Heading\nBody"
        );
    }

    #[test]
    fn test_parse_rails_yaml_safe_and_rejects_aliases() {
        let yaml = "---\nstatus_id:\n  :operator: o\n  :values: []\ncf_1:\n  :operator: \"=\"\n  :values:\n  - LEG-1234\n";
        let cf_map = HashMap::from([(1, 10)]);
        let empty = HashMap::new();
        let maps = QueryIdMaps {
            cf_id_map: &cf_map,
            status_id_map: &empty,
            type_id_map: &empty,
            priority_id_map: &empty,
            user_id_map: &empty,
            version_id_map: &empty,
            category_id_map: &empty,
            project_id_map: &empty,
        };
        let (filters, cols, sort, group, zoom) = convert_legacy_query(
            Some(yaml),
            Some("---\n- :id\n- :subject\n- :cf_1\n"),
            Some("---\n- - :id\n  - :desc\n"),
            Some("status"),
            1,
            &maps,
        )
        .unwrap();

        let arr = filters.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["field"], "status_id");
        assert_eq!(arr[0]["operator"], "o");
        assert_eq!(arr[1]["field"], "custom_field_10");
        assert_eq!(arr[1]["values"], json!(["LEG-1234"]));
        assert_eq!(cols, json!(["id", "subject", "custom_field_10"]));
        assert_eq!(sort, json!([["id", "desc"]]));
        assert_eq!(group.as_deref(), Some("status"));
        assert_eq!(zoom, "weeks");

        assert!(parse_rails_yaml_safe("*evil_alias").is_err());
        assert!(parse_rails_yaml_safe("&anchor\nkey: val").is_err());

        let tab_err = parse_rails_yaml_safe("status_id:\n\t:operator: o\n")
            .unwrap_err()
            .to_string();
        assert!(
            tab_err.contains("Tabs in YAML indentation are unsupported"),
            "unexpected tab error: {tab_err}"
        );
        let space_tab_err = parse_rails_yaml_safe("status_id:\n  \t:operator: o\n")
            .unwrap_err()
            .to_string();
        assert!(
            space_tab_err.contains("Tabs in YAML indentation are unsupported"),
            "unexpected space+tab error: {space_tab_err}"
        );
    }

    #[test]
    fn test_custom_value_aggregation_and_list_options() {
        let mut used = HashSet::new();
        let k1 = derive_field_key("Ref Code", 1, &mut used);
        let k2 = derive_field_key("Impact Areas", 2, &mut used);
        let k3 = derive_field_key("Risk Level", 3, &mut used);
        assert_eq!(k1, "ref_code");
        assert_eq!(k2, "impact_areas");
        assert_eq!(k3, "risk_level");

        let cfs = HashMap::from([
            (
                1,
                CustomFieldMeta {
                    legacy_id: 1,
                    target_id: 1,
                    customized_type: "WorkPackage".into(),
                    field_key: k1,
                    field_format: "string".into(),
                    multi_value: false,
                },
            ),
            (
                2,
                CustomFieldMeta {
                    legacy_id: 2,
                    target_id: 2,
                    customized_type: "WorkPackage".into(),
                    field_key: k2,
                    field_format: "list".into(),
                    multi_value: true,
                },
            ),
            (
                3,
                CustomFieldMeta {
                    legacy_id: 3,
                    target_id: 3,
                    customized_type: "WorkPackage".into(),
                    field_key: k3,
                    field_format: "list".into(),
                    multi_value: false,
                },
            ),
        ]);
        let opts = HashMap::from([
            (3, "High".to_string()),
            (4, "Backend".to_string()),
            (5, "Database".to_string()),
        ]);
        let empty = HashMap::new();
        let aggregated = aggregate_custom_values(
            &[
                (1, "LEG-101".into()),
                (2, "4".into()),
                (2, "5".into()),
                (3, "3".into()),
            ],
            &cfs,
            &opts,
            &empty,
            &empty,
        );
        assert_eq!(
            aggregated,
            json!({
                "ref_code": "LEG-101",
                "impact_areas": ["Backend", "Database"],
                "risk_level": "High"
            })
        );
    }

    #[test]
    fn test_validity_period_normalization_handles_duplicate_and_inverted_timestamps() {
        let t1 = Utc.with_ymd_and_hms(2026, 2, 1, 10, 0, 0).unwrap();
        let t0 = Utc.with_ymd_and_hms(2026, 2, 1, 9, 0, 0).unwrap();
        let ranges = normalize_journal_validity_periods(&[t1, t1, t0]);
        assert_eq!(ranges.len(), 3);
        assert!(ranges[0].1.unwrap() > ranges[0].0);
        assert_eq!(ranges[0].1.unwrap(), ranges[1].0);
        assert!(ranges[1].1.unwrap() > ranges[1].0);
        assert_eq!(ranges[1].1.unwrap(), ranges[2].0);
        assert!(ranges[2].1.is_none());
    }

    #[test]
    fn test_permission_and_module_filtering() {
        assert_eq!(map_legacy_permission("view_meetings"), None);
        assert_eq!(map_legacy_permission("manage_news"), None);
        assert_eq!(map_legacy_permission("view_budgets"), None);
        assert_eq!(
            map_legacy_permission("add_work_package_attachments"),
            Some("add_attachments")
        );
        assert_eq!(
            classify_legacy_module("board_view"),
            ModuleDisposition::InScope("boards")
        );
        assert_eq!(
            classify_legacy_module("meetings"),
            ModuleDisposition::OutOfScope
        );
    }

    #[test]
    fn test_compute_wp_journal_diffs_and_filename_sanitize() {
        let mut s1 = WpJournalSnapshot {
            type_id: Some(1),
            status_id: Some(1),
            subject: "Initial".into(),
            done_ratio: 0,
            ..Default::default()
        };
        s1.custom_fields.insert("ref_code".into(), json!("LEG-101"));

        let mut s2 = s1.clone();
        s2.status_id = Some(2);
        s2.done_ratio = 40;
        s2.custom_fields.insert("risk_level".into(), json!("High"));
        s2.attachments.insert(1, "spec.txt".into());

        let init_diffs = compute_wp_journal_diffs(None, &s1);
        assert!(init_diffs
            .iter()
            .any(|d| d.field_name == "custom_field:ref_code" && d.new_value == Some(json!("LEG-101"))));

        let step_diffs = compute_wp_journal_diffs(Some(&s1), &s2);
        assert!(step_diffs
            .iter()
            .any(|d| d.field_name == "status_id" && d.old_value == Some(json!(1)) && d.new_value == Some(json!(2))));
        assert!(step_diffs
            .iter()
            .any(|d| d.field_name == "custom_field:risk_level" && d.old_value.is_none() && d.new_value == Some(json!("High"))));
        assert!(step_diffs
            .iter()
            .any(|d| d.field_name == "attachment:1" && d.new_value == Some(json!("spec.txt"))));

        // Deleted historical status/type (None) produces safe diffs without panicking
        let s_deleted = WpJournalSnapshot {
            type_id: Some(1),
            status_id: None,
            subject: "Historical".into(),
            ..Default::default()
        };
        let del_init = compute_wp_journal_diffs(None, &s_deleted);
        assert!(del_init.iter().any(|d| d.field_name == "type_id"));
        assert!(!del_init.iter().any(|d| d.field_name == "status_id"));

        assert_eq!(sanitize_attachment_filename("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_attachment_filename("release checklist.md"), "release_checklist.md");
    }

    #[test]
    fn test_v2_working_days_board_modes_and_sprint_permissions() {
        assert_eq!(
            parse_legacy_working_days("---\n- 1\n- 2\n- 3\n- 4\n- 6\n").unwrap(),
            vec![1, 2, 3, 4, 6]
        );
        assert_eq!(
            parse_legacy_working_days("[1, 2, 3, 4, 5]").unwrap(),
            vec![1, 2, 3, 4, 5]
        );
        assert_eq!(parse_legacy_working_days("").unwrap(), vec![1, 2, 3, 4, 5]);

        let opts_yaml = parse_serialized_options(Some("---\n:type: action\n:attribute: subtasks\n"));
        assert_eq!(opts_yaml["type"], "action");
        assert_eq!(opts_yaml["attribute"], "subtasks");

        let opts_json = parse_serialized_options(Some(r#"{"type":"action","attribute":"cf_4"}"#));
        let mut cf_map = HashMap::new();
        cf_map.insert(4, 44);
        assert_eq!(map_legacy_board_mode(Some("free"), None, &cf_map), ("free", None));
        assert_eq!(map_legacy_board_mode(Some("action"), Some("status"), &cf_map), ("status", None));
        assert_eq!(map_legacy_board_mode(Some("action"), Some("assignee"), &cf_map), ("assignee", None));
        assert_eq!(map_legacy_board_mode(Some("action"), Some("version"), &cf_map), ("version", None));
        assert_eq!(map_legacy_board_mode(Some("action"), Some("subproject"), &cf_map), ("subproject", None));
        assert_eq!(
            map_legacy_board_mode(
                opts_yaml["type"].as_str(),
                opts_yaml["attribute"].as_str(),
                &cf_map
            ),
            ("parent_child", None)
        );
        assert_eq!(
            map_legacy_board_mode(
                opts_json["type"].as_str(),
                opts_json["attribute"].as_str(),
                &cf_map
            ),
            ("custom_field", Some(44))
        );

        assert_eq!(map_legacy_permission("create_sprints"), Some("manage_sprints"));
        assert_eq!(map_legacy_permission("start_complete_sprint"), Some("manage_sprints"));
        assert_eq!(map_legacy_permission("view_sprints"), Some("view_work_packages"));

        let s1 = WpJournalSnapshot {
            subject: "Sprint WP".into(),
            story_points: Some(5),
            sprint_id: Some(10),
            ..Default::default()
        };
        let mut s2 = s1.clone();
        s2.story_points = Some(8);
        s2.sprint_id = Some(11);
        let diffs = compute_wp_journal_diffs(Some(&s1), &s2);
        assert!(diffs.iter().any(|d| d.field_name == "story_points" && d.new_value == Some(json!(8))));
        assert!(diffs.iter().any(|d| d.field_name == "sprint_id" && d.new_value == Some(json!(11))));
    }

    #[test]
    fn test_extract_board_column_match_value_single_remap_on_query_fallback() {
        // Overlapping/chained ID maps catch double-remapping bugs (10 -> 500 -> 999)
        let mut status_map = HashMap::new();
        status_map.insert(10, 500);
        status_map.insert(500, 999);

        let mut user_map = HashMap::new();
        user_map.insert(10, 500);
        user_map.insert(500, 999);

        let mut version_map = HashMap::new();
        version_map.insert(10, 500);
        version_map.insert(500, 999);

        let mut project_map = HashMap::new();
        project_map.insert(10, 500);
        project_map.insert(500, 999);

        let mut cf_map = HashMap::new();
        cf_map.insert(10, 500);
        cf_map.insert(500, 999);

        let empty = HashMap::new();
        let maps = QueryIdMaps {
            cf_id_map: &cf_map,
            status_id_map: &status_map,
            type_id_map: &empty,
            priority_id_map: &empty,
            user_id_map: &user_map,
            version_id_map: &version_map,
            category_id_map: &empty,
            project_id_map: &project_map,
        };
        let mut cf_opts = HashMap::new();
        cf_opts.insert(77, "High".to_string());
        let widget_opts = json!({});

        assert_eq!(
            extract_board_column_match_value(
                "status",
                None,
                &widget_opts,
                Some("---\nstatus_id:\n  operator: \"=\"\n  values:\n  - \"10\"\n"),
                &maps,
                &cf_opts,
            ),
            Some(json!(500))
        );
        assert_eq!(
            extract_board_column_match_value(
                "assignee",
                None,
                &widget_opts,
                Some("---\nassigned_to_id:\n  operator: \"=\"\n  values:\n  - \"10\"\n"),
                &maps,
                &cf_opts,
            ),
            Some(json!(500))
        );
        assert_eq!(
            extract_board_column_match_value(
                "version",
                None,
                &widget_opts,
                Some("---\nversion_id:\n  operator: \"=\"\n  values:\n  - 10\n"),
                &maps,
                &cf_opts,
            ),
            Some(json!(500))
        );
        assert_eq!(
            extract_board_column_match_value(
                "subproject",
                None,
                &widget_opts,
                Some("---\nonly_subproject_id:\n  operator: \"=\"\n  values:\n  - \"10\"\n"),
                &maps,
                &cf_opts,
            ),
            Some(json!(500))
        );
        assert_eq!(
            extract_board_column_match_value(
                "custom_field",
                Some(500),
                &widget_opts,
                Some("---\ncf_10:\n  operator: \"=\"\n  values:\n  - \"77\"\n"),
                &maps,
                &cf_opts,
            ),
            Some(json!("High"))
        );
    }

    #[test]
    fn test_v3_wiki_time_costs_and_dashboard_transforms() {
        // Permissions
        assert_eq!(map_legacy_permission("view_wiki_edits"), Some("view_wiki_pages"));
        assert_eq!(map_legacy_permission("rename_wiki_pages"), Some("edit_wiki_pages"));
        assert_eq!(map_legacy_permission("delete_wiki_pages_attachments"), Some("delete_attachments"));
        assert_eq!(map_legacy_permission("log_own_time"), Some("log_time"));
        assert_eq!(map_legacy_permission("view_own_hourly_rate"), Some("view_own_hourly_rates"));
        assert_eq!(map_legacy_permission("edit_own_hourly_rate"), Some("edit_hourly_rates"));
        assert_eq!(map_legacy_permission("log_own_costs"), Some("log_costs"));

        // Currency
        assert_eq!(normalize_currency(Some(" hkd ")), "HKD");
        assert_eq!(normalize_currency(Some("€")), "USD");
        assert_eq!(normalize_currency(None), "USD");

        // Start time minutes conversion
        let d = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let ts_hk = convert_legacy_start_time_minutes(d, 9 * 60 + 30, Some("Asia/Hong_Kong"));
        assert_eq!(ts_hk, Utc.with_ymd_and_hms(2026, 12, 1, 1, 30, 0).unwrap());
        let ts_utc = convert_legacy_start_time_minutes(d, 9 * 60 + 30, None);
        assert_eq!(ts_utc, Utc.with_ymd_and_hms(2026, 12, 1, 9, 30, 0).unwrap());

        // Wiki slug normalization
        assert_eq!(normalize_wiki_slug_or_fallback("Architecture / Overview", 9), "architecture-overview");
        assert_eq!(normalize_wiki_slug_or_fallback("///", 42), "page-42");

        // Dashboard widget allowlist + OOS skipping
        assert_eq!(
            map_legacy_dashboard_widget_identifier("my_page", "work_packages_assigned"),
            Some("my_work_packages")
        );
        assert_eq!(
            map_legacy_dashboard_widget_identifier("my_page", "news"),
            None
        );
        assert_eq!(
            map_legacy_dashboard_widget_identifier("project_overview", "subitems"),
            Some("subprojects")
        );
        assert_eq!(
            map_legacy_dashboard_widget_identifier("project_overview", "meetings"),
            None
        );

        let (title, opts) = normalize_dashboard_widget_options(
            "custom_text",
            Some(r#"{"name":"Welcome","text":"<p>Hello <strong>Team</strong></p>"}"#),
        );
        assert_eq!(title.as_deref(), Some("Welcome"));
        assert_eq!(opts["markdown"], "Hello **Team**");
    }

    #[test]
    fn t5_mig_02_html_sanitization_strips_dangerous_schemes_and_tags() {
        let js_link = html_or_textile_to_markdown(r#"<a href="javascript:alert(1)">click</a>"#);
        assert!(!js_link.to_ascii_lowercase().contains("javascript:"));
        assert_eq!(js_link, "click");

        let data_link = html_or_textile_to_markdown(
            r#"<a href="DATA:text/html,<script>alert(1)</script>">x</a>"#,
        );
        assert!(!data_link.to_ascii_lowercase().contains("data:"));
        assert!(!data_link.contains("alert(1)"));
        assert_eq!(data_link, "x");

        let vbs_link = html_or_textile_to_markdown(r#"<a href="vbscript:msgbox(1)">vb</a>"#);
        assert!(!vbs_link.to_ascii_lowercase().contains("vbscript:"));
        assert_eq!(vbs_link, "vb");

        let safe_link = html_or_textile_to_markdown(r#"<a href="https://example.org/doc">docs</a>"#);
        assert_eq!(safe_link, "[docs](https://example.org/doc)");

        let nested_script = html_or_textile_to_markdown("<scr<script>ipt>alert(1)</script>");
        assert!(!nested_script.contains('<'));
        assert!(!nested_script.contains("alert(1)"));

        let unclosed = html_or_textile_to_markdown("Hello <img src=x onerror=alert(1)");
        assert!(!unclosed.contains("<img"));
        assert!(!unclosed.contains("onerror"));
        assert_eq!(unclosed, "Hello");
    }

    #[test]
    fn t5_mig_03_rails_yaml_inline_anchors_quoted_commas_and_scalar_values() {
        assert!(parse_rails_yaml_safe("a: &evil\nb: *evil\n").is_err());
        assert!(parse_rails_yaml_safe("items:\n  - *evil\n").is_err());
        // Quoted & / * must remain valid text
        let quoted = parse_rails_yaml_safe("title: \"AT&T * Co\"\n").expect("quoted &/* ok");
        assert_eq!(quoted.to_json()["title"], "AT&T * Co");

        let seq_node = parse_rails_yaml_safe(
            "---\nstatus_id:\n  :operator: \"=\"\n  :values: [\"a,b\", \"c\"]\n",
        )
        .expect("quote-aware seq");
        let arr = seq_node.to_json()["status_id"]["values"].clone();
        assert_eq!(arr, json!(["a,b", "c"]));

        let cf_map = HashMap::new();
        let status_map = HashMap::new();
        let prio_map = HashMap::new();
        let type_map = HashMap::new();
        let proj_map = HashMap::new();
        let user_map = HashMap::new();
        let cat_map = HashMap::new();
        let ver_map = HashMap::new();
        let maps = QueryIdMaps {
            project_id_map: &proj_map,
            user_id_map: &user_map,
            status_id_map: &status_map,
            priority_id_map: &prio_map,
            type_id_map: &type_map,
            cf_id_map: &cf_map,
            category_id_map: &cat_map,
            version_id_map: &ver_map,
        };
        let (filters, _, _, _, _) = convert_legacy_query(
            Some("---\nstatus_id:\n  :operator: \"=\"\n  :values: \"1\"\n"),
            None,
            None,
            None,
            0,
            &maps,
        )
        .expect("scalar values");
        assert_eq!(filters[0]["values"], json!(["1"]));
    }
}
