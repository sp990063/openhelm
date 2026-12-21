use argon2::password_hash::rand_core::{OsRng, RngCore};
use openhelm_core::CoreError;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

pub const SCIM_TOKEN_PREFIX: &str = "oh_scim_";

#[derive(Debug, Clone)]
pub struct GeneratedScimToken {
    pub plaintext: String,
    pub token_prefix: String,
    pub token_hash: String,
}

pub fn generate_scim_token() -> GeneratedScimToken {
    let mut random_bytes = [0u8; 32];
    OsRng.fill_bytes(&mut random_bytes);
    let plaintext = format!("{SCIM_TOKEN_PREFIX}{}", hex::encode(random_bytes));
    let token_prefix: String = plaintext.chars().take(16).collect();
    let token_hash = hash_scim_token(&plaintext);
    GeneratedScimToken {
        plaintext,
        token_prefix,
        token_hash,
    }
}

pub fn hash_scim_token(plaintext: &str) -> String {
    hex::encode(Sha256::digest(plaintext.as_bytes()))
}

/// Type-level guardrail for Decoupled Local Governance:
/// SCIM 2.0 ONLY carries identity, profile, and account active/status state.
/// It intentionally has ZERO fields for groups, roles, admin, department, or supervisor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScimIdentityInput {
    pub external_id: Option<String>,
    pub user_name: String,
    pub email: String,
    pub firstname: String,
    pub lastname: String,
    pub active: bool,
    pub raw_claims: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScimUserState {
    pub external_id: Option<String>,
    pub user_name: String,
    pub email: String,
    pub firstname: String,
    pub lastname: String,
    pub active: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScimPatchOperation {
    pub op: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub value: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScimUserFilter {
    All,
    UserNameEq(String),
    ExternalIdEq(String),
    EmailEq(String),
    ActiveEq(bool),
}

pub fn parse_scim_user_filter(raw: Option<&str>) -> Result<ScimUserFilter, CoreError> {
    let Some(expr) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(ScimUserFilter::All);
    };

    let mut rest = expr;
    let had_outer_paren = if let Some(after_open) = rest.strip_prefix('(') {
        rest = after_open.trim_start();
        true
    } else {
        false
    };

    // Parse attribute (allowing bracketed path filters like `emails[primary eq true].value`)
    let (attr_raw, after_attr) = take_scim_attr(rest, expr)?;
    let attr = attr_raw.to_ascii_lowercase();

    if after_attr.is_empty() || !after_attr.chars().next().is_some_and(char::is_whitespace) {
        return Err(CoreError::BadRequest(format!(
            "Unsupported or invalid SCIM filter: {expr}"
        )));
    }
    let after_ws1 = after_attr.trim_start();

    // Parse operator
    let op_end = after_ws1
        .find(|c: char| c.is_whitespace() || c == ')')
        .unwrap_or(after_ws1.len());
    let op_raw = &after_ws1[..op_end];
    let after_op = &after_ws1[op_end..];
    if op_raw.is_empty() || !after_op.chars().next().is_some_and(char::is_whitespace) {
        return Err(CoreError::BadRequest(format!(
            "Unsupported or invalid SCIM filter: {expr}"
        )));
    }
    let op = op_raw.to_ascii_lowercase();
    if op != "eq" {
        return Err(CoreError::BadRequest(format!(
            "Unsupported SCIM filter operator '{op}'; only 'eq' is supported"
        )));
    }

    let after_ws2 = after_op.trim_start();
    if after_ws2.is_empty() {
        return Err(CoreError::BadRequest(format!(
            "Unsupported or invalid SCIM filter: missing value in {expr}"
        )));
    }

    let (parsed_val, is_quoted, mut trailing) = parse_scim_filter_value(after_ws2)?;
    trailing = trailing.trim_start();

    if had_outer_paren {
        let Some(after_close) = trailing.strip_prefix(')') else {
            return Err(CoreError::BadRequest(format!(
                "Unsupported or invalid SCIM filter (unbalanced or compound expression): {expr}"
            )));
        };
        trailing = after_close.trim();
    }

    if !trailing.is_empty() {
        return Err(CoreError::BadRequest(format!(
            "Unsupported or invalid SCIM filter (compound filters and trailing tokens are not supported): {expr}"
        )));
    }

    match attr.as_str() {
        "username" => {
            if !is_quoted {
                return Err(CoreError::BadRequest(format!(
                    "SCIM filter string value must be quoted: {expr}"
                )));
            }
            Ok(ScimUserFilter::UserNameEq(parsed_val))
        }
        "externalid" => {
            if !is_quoted {
                return Err(CoreError::BadRequest(format!(
                    "SCIM filter string value must be quoted: {expr}"
                )));
            }
            Ok(ScimUserFilter::ExternalIdEq(parsed_val))
        }
        "emails.value" | "emails[primary eq true].value" | "mail" | "email" => {
            if !is_quoted {
                return Err(CoreError::BadRequest(format!(
                    "SCIM filter string value must be quoted: {expr}"
                )));
            }
            Ok(ScimUserFilter::EmailEq(parsed_val))
        }
        "active" => {
            if is_quoted {
                return Err(CoreError::BadRequest(
                    "SCIM filter 'active eq ...' expects unquoted true or false".into(),
                ));
            }
            match parsed_val.to_ascii_lowercase().as_str() {
                "true" => Ok(ScimUserFilter::ActiveEq(true)),
                "false" => Ok(ScimUserFilter::ActiveEq(false)),
                _ => Err(CoreError::BadRequest(
                    "SCIM filter 'active eq ...' expects true or false".into(),
                )),
            }
        }
        _ => Err(CoreError::BadRequest(format!(
            "Unsupported SCIM filter attribute '{attr_raw}'"
        ))),
    }
}

fn take_scim_attr<'a>(input: &'a str, full_expr: &str) -> Result<(&'a str, &'a str), CoreError> {
    let mut bracket_depth: usize = 0;
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    let mut end_idx = input.len();

    for (idx, ch) in input.char_indices() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
            continue;
        }
        if ch == '[' {
            bracket_depth += 1;
            continue;
        }
        if ch == ']' {
            if bracket_depth == 0 {
                return Err(CoreError::BadRequest(format!(
                    "Invalid SCIM filter attribute syntax: {full_expr}"
                )));
            }
            bracket_depth -= 1;
            continue;
        }
        if bracket_depth == 0 && (ch.is_whitespace() || ch == '(' || ch == ')') {
            end_idx = idx;
            break;
        }
    }

    if bracket_depth != 0 || in_quote.is_some() || end_idx == 0 {
        return Err(CoreError::BadRequest(format!(
            "Invalid SCIM filter syntax: {full_expr}"
        )));
    }
    Ok((&input[..end_idx], &input[end_idx..]))
}

fn parse_scim_filter_value(input: &str) -> Result<(String, bool, &str), CoreError> {
    let mut chars = input.char_indices();
    let Some((_, first)) = chars.next() else {
        return Err(CoreError::BadRequest(
            "Invalid SCIM filter: missing value".into(),
        ));
    };

    if first == '"' || first == '\'' {
        let quote = first;
        let mut out = String::new();
        let mut escaped = false;
        for (idx, ch) in chars {
            if escaped {
                match ch {
                    '\\' | '"' | '\'' => out.push(ch),
                    other => {
                        return Err(CoreError::BadRequest(format!(
                            "Invalid SCIM filter escape '\\{other}'"
                        )));
                    }
                }
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == quote {
                let after = &input[idx + ch.len_utf8()..];
                return Ok((out, true, after));
            } else {
                out.push(ch);
            }
        }
        return Err(CoreError::BadRequest(
            "Invalid SCIM filter: unterminated quoted string".into(),
        ));
    }

    let end_idx = input
        .find(|c: char| c.is_whitespace() || c == ')')
        .unwrap_or(input.len());
    let token = &input[..end_idx];
    if token.is_empty() || token.contains('"') || token.contains('\'') || token.contains('(') {
        return Err(CoreError::BadRequest(format!(
            "Invalid SCIM filter value: {input}"
        )));
    }
    Ok((token.to_string(), false, &input[end_idx..]))
}

fn strip_ignored_scim_keys(obj: &Map<String, Value>) -> Value {
    let mut cleaned = Map::new();
    for (k, v) in obj {
        let lower = k.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "groups"
                | "roles"
                | "entitlements"
                | "admin"
                | "department"
                | "supervisor"
                | "manager"
                | "urn:ietf:params:scim:schemas:extension:enterprise:2.0:user"
        ) {
            continue;
        }
        cleaned.insert(k.clone(), v.clone());
    }
    Value::Object(cleaned)
}

fn extract_email_from_scim(obj: &Map<String, Value>) -> Option<String> {
    if let Some(arr) = obj.get("emails").and_then(|v| v.as_array()) {
        // Prefer primary == true
        for item in arr {
            if let Some(m) = item.as_object() {
                if m.get("primary").and_then(|v| v.as_bool()) == Some(true) {
                    if let Some(val) = m.get("value").and_then(|v| v.as_str()).map(str::trim) {
                        if !val.is_empty() {
                            return Some(val.to_string());
                        }
                    }
                }
            }
        }
        for item in arr {
            if let Some(m) = item.as_object() {
                if let Some(val) = m.get("value").and_then(|v| v.as_str()).map(str::trim) {
                    if !val.is_empty() {
                        return Some(val.to_string());
                    }
                }
            } else if let Some(val) = item.as_str().map(str::trim) {
                if !val.is_empty() {
                    return Some(val.to_string());
                }
            }
        }
    }
    None
}

fn split_display_name(display: &str) -> (String, String) {
    let trimmed = display.trim();
    if let Some((first, rest)) = trimmed.split_once(char::is_whitespace) {
        let r = rest.trim();
        (
            first.trim().to_string(),
            if r.is_empty() {
                "User".to_string()
            } else {
                r.to_string()
            },
        )
    } else if !trimmed.is_empty() {
        (trimmed.to_string(), "User".to_string())
    } else {
        ("User".to_string(), "User".to_string())
    }
}

pub fn parse_scim_user_payload(
    payload: &Value,
    default_active: bool,
) -> Result<ScimIdentityInput, CoreError> {
    let obj = payload
        .as_object()
        .ok_or_else(|| CoreError::BadRequest("SCIM User payload must be a JSON object".into()))?;

    let user_name = obj
        .get("userName")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CoreError::BadRequest("SCIM User requires non-empty 'userName'".into()))?
        .to_string();

    let external_id = obj
        .get("externalId")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let email = extract_email_from_scim(obj).unwrap_or_else(|| {
        if user_name.contains('@') {
            user_name.clone()
        } else {
            format!("{user_name}@scim.local")
        }
    });

    let name_obj = obj.get("name").and_then(|v| v.as_object());
    let given_name = name_obj
        .and_then(|n| n.get("givenName"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let family_name = name_obj
        .and_then(|n| n.get("familyName"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let (fallback_first, fallback_last) = name_obj
        .and_then(|n| n.get("formatted"))
        .and_then(|v| v.as_str())
        .or_else(|| obj.get("displayName").and_then(|v| v.as_str()))
        .map(split_display_name)
        .unwrap_or_else(|| (user_name.clone(), "User".to_string()));

    let firstname = given_name.unwrap_or(fallback_first);
    let lastname = family_name.unwrap_or(fallback_last);

    let active = match obj.get("active") {
        None => default_active,
        Some(Value::Bool(b)) => *b,
        _ => {
            return Err(CoreError::BadRequest(
                "SCIM User 'active' attribute must be a boolean".into(),
            ))
        }
    };

    Ok(ScimIdentityInput {
        external_id,
        user_name,
        email,
        firstname,
        lastname,
        active,
        raw_claims: strip_ignored_scim_keys(obj),
    })
}

pub fn apply_scim_patch_ops(
    current: ScimUserState,
    operations: &[ScimPatchOperation],
) -> Result<ScimIdentityInput, CoreError> {
    if operations.is_empty() {
        return Err(CoreError::BadRequest(
            "SCIM PatchOp requires at least one operation".into(),
        ));
    }

    let mut state = current;

    for op in operations {
        let kind = op.op.trim().to_ascii_lowercase();
        if !matches!(kind.as_str(), "add" | "replace" | "remove") {
            return Err(CoreError::BadRequest(format!(
                "Unsupported SCIM PatchOp operation '{}'",
                op.op
            )));
        }

        let path = op.path.as_deref().map(str::trim).unwrap_or("");
        let path_lower = path.to_ascii_lowercase();

        // Silently ignore governance/group/enterprise attributes per Decoupled Local Governance invariant
        if is_ignored_scim_path(&path_lower) {
            continue;
        }

        if path_lower.is_empty() {
            if kind == "remove" {
                return Err(CoreError::BadRequest(
                    "SCIM PatchOp 'remove' requires a path".into(),
                ));
            }
            let Some(Value::Object(map)) = op.value.as_ref() else {
                return Err(CoreError::BadRequest(
                    "Pathless SCIM PatchOp requires a JSON object value".into(),
                ));
            };
            for (k, v) in map {
                let kl = k.to_ascii_lowercase();
                if is_ignored_scim_path(&kl) {
                    continue;
                }
                apply_single_attr(&mut state, &kl, &kind, Some(v))?;
            }
        } else {
            apply_single_attr(&mut state, &path_lower, &kind, op.value.as_ref())?;
        }
    }

    Ok(ScimIdentityInput {
        external_id: state.external_id,
        user_name: state.user_name,
        email: state.email,
        firstname: state.firstname,
        lastname: state.lastname,
        active: state.active,
        raw_claims: serde_json::json!({ "patched": true }),
    })
}

fn is_ignored_scim_path(path_lower: &str) -> bool {
    path_lower == "groups"
        || path_lower.starts_with("groups[")
        || path_lower == "roles"
        || path_lower.starts_with("roles[")
        || path_lower == "entitlements"
        || path_lower == "admin"
        || path_lower == "department"
        || path_lower == "supervisor"
        || path_lower == "manager"
        || path_lower.starts_with("urn:ietf:params:scim:schemas:extension:enterprise:2.0:user")
}

fn apply_single_attr(
    state: &mut ScimUserState,
    path_lower: &str,
    op_kind: &str,
    value: Option<&Value>,
) -> Result<(), CoreError> {
    match path_lower {
        "active" => {
            if op_kind == "remove" {
                state.active = false;
            } else {
                let b = value
                    .and_then(|v| v.as_bool())
                    .ok_or_else(|| CoreError::BadRequest("active must be a boolean".into()))?;
                state.active = b;
            }
        }
        "username" => {
            if op_kind == "remove" {
                return Err(CoreError::BadRequest("Cannot remove required userName".into()));
            }
            let s = value
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CoreError::BadRequest("userName must be a non-empty string".into()))?;
            state.user_name = s.to_string();
        }
        "externalid" => {
            if op_kind == "remove" || value.is_some_and(Value::is_null) {
                state.external_id = None;
            } else {
                let s = value
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| CoreError::BadRequest("externalId must be a string".into()))?;
                state.external_id = Some(s.to_string());
            }
        }
        "name.givenname" => {
            if op_kind == "remove" {
                state.firstname = state.user_name.clone();
            } else {
                let s = value
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .ok_or_else(|| CoreError::BadRequest("name.givenName must be a string".into()))?;
                state.firstname = s.to_string();
            }
        }
        "name.familyname" => {
            if op_kind == "remove" {
                state.lastname = "User".to_string();
            } else {
                let s = value
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .ok_or_else(|| CoreError::BadRequest("name.familyName must be a string".into()))?;
                state.lastname = s.to_string();
            }
        }
        "name.formatted" | "displayname" => {
            if op_kind != "remove" {
                let s = value
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| CoreError::BadRequest("displayName must be a string".into()))?;
                let (f, l) = split_display_name(s);
                state.firstname = f;
                state.lastname = l;
            }
        }
        "name" => {
            if op_kind != "remove" {
                let obj = value
                    .and_then(|v| v.as_object())
                    .ok_or_else(|| CoreError::BadRequest("name must be a JSON object".into()))?;
                if let Some(g) = obj.get("givenName").and_then(|v| v.as_str()) {
                    state.firstname = g.trim().to_string();
                }
                if let Some(f) = obj.get("familyName").and_then(|v| v.as_str()) {
                    state.lastname = f.trim().to_string();
                }
            }
        }
        "emails" => {
            if op_kind != "remove" {
                let mut temp = Map::new();
                if let Some(v) = value {
                    temp.insert("emails".to_string(), v.clone());
                }
                if let Some(mail) = extract_email_from_scim(&temp) {
                    state.email = mail;
                }
            }
        }
        p if p.starts_with("emails[") && p.ends_with("].value") => {
            if op_kind != "remove" {
                let s = value
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| CoreError::BadRequest("email value must be a string".into()))?;
                state.email = s.to_string();
            }
        }
        _ => {
            return Err(CoreError::BadRequest(format!(
                "Unsupported SCIM PatchOp attribute path '{path_lower}'"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scim_token_generation_and_hash() {
        let t = generate_scim_token();
        assert!(t.plaintext.starts_with(SCIM_TOKEN_PREFIX));
        assert_eq!(t.token_hash, hash_scim_token(&t.plaintext));
        assert_ne!(t.plaintext, t.token_hash);
    }

    #[test]
    fn scim_filter_parsing() {
        assert_eq!(parse_scim_user_filter(None).unwrap(), ScimUserFilter::All);
        assert_eq!(
            parse_scim_user_filter(Some(r#"userName eq "alice""#)).unwrap(),
            ScimUserFilter::UserNameEq("alice".into())
        );
        assert_eq!(
            parse_scim_user_filter(Some(r#"externalId eq "ext-123""#)).unwrap(),
            ScimUserFilter::ExternalIdEq("ext-123".into())
        );
        assert_eq!(
            parse_scim_user_filter(Some(r#"(userName eq "alice")"#)).unwrap(),
            ScimUserFilter::UserNameEq("alice".into())
        );
        assert_eq!(
            parse_scim_user_filter(Some(r#"userName eq "a\"b\\c""#)).unwrap(),
            ScimUserFilter::UserNameEq(r#"a"b\c"#.into())
        );
        assert_eq!(
            parse_scim_user_filter(Some(r#"emails[primary eq true].value eq "a@b.com""#)).unwrap(),
            ScimUserFilter::EmailEq("a@b.com".into())
        );
        assert_eq!(
            parse_scim_user_filter(Some("active eq true")).unwrap(),
            ScimUserFilter::ActiveEq(true)
        );
        assert!(parse_scim_user_filter(Some("userName sw a")).is_err());
        assert!(parse_scim_user_filter(Some("invalidfilter")).is_err());
        assert!(
            parse_scim_user_filter(Some(r#"userName eq "foo" and externalId eq "bar""#)).is_err()
        );
        assert!(
            parse_scim_user_filter(Some(r#"(userName eq "foo") or (externalId eq "bar")"#))
                .is_err()
        );
        assert!(parse_scim_user_filter(Some(r#"userName eq "foo"extra"#)).is_err());
        assert!(parse_scim_user_filter(Some(r#"userName eq "unterminated"#)).is_err());
        assert!(parse_scim_user_filter(Some(r#"active eq true and userName eq "a""#)).is_err());
        assert!(parse_scim_user_filter(Some(r#"userName eq unquoted"#)).is_err());
    }

    #[test]
    fn scim_payload_and_patch_strip_groups_roles_and_enterprise_extension() {
        let payload = serde_json::json!({
            "schemas": ["urn:ietf:params:scim:schemas:core:2.0:User"],
            "userName": "bob.scim",
            "externalId": "scim-bob-1",
            "name": { "givenName": "Bob", "familyName": "Lee" },
            "emails": [{ "value": "bob@openhelm.local", "primary": true }],
            "active": true,
            "groups": [{ "value": "g1", "display": "Admins" }],
            "roles": [{ "value": "admin" }],
            "urn:ietf:params:scim:schemas:extension:enterprise:2.0:User": {
                "department": "Engineering",
                "manager": { "value": "boss" }
            }
        });
        let parsed = parse_scim_user_payload(&payload, true).unwrap();
        assert_eq!(parsed.user_name, "bob.scim");
        assert_eq!(parsed.email, "bob@openhelm.local");
        assert!(parsed.active);
        let raw_str = parsed.raw_claims.to_string();
        assert!(!raw_str.contains("Admins"));
        assert!(!raw_str.contains("Engineering"));
        assert!(!raw_str.contains("\"roles\""));

        let patched = apply_scim_patch_ops(
            ScimUserState {
                external_id: parsed.external_id,
                user_name: parsed.user_name,
                email: parsed.email,
                firstname: parsed.firstname,
                lastname: parsed.lastname,
                active: parsed.active,
            },
            &[
                ScimPatchOperation {
                    op: "Replace".into(),
                    path: Some("active".into()),
                    value: Some(Value::Bool(false)),
                },
                ScimPatchOperation {
                    op: "add".into(),
                    path: Some("groups".into()),
                    value: Some(serde_json::json!([{ "value": "admin-group" }])),
                },
                ScimPatchOperation {
                    op: "replace".into(),
                    path: None,
                    value: Some(serde_json::json!({
                        "name.familyName": "Ng",
                        "roles": ["admin"]
                    })),
                },
            ],
        )
        .unwrap();
        assert!(!patched.active);
        assert_eq!(patched.user_name, "bob.scim");
    }
}
