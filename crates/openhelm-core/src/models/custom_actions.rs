use crate::{CoreError, CustomActionId, OrgId};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustomActionConditions {
    #[serde(default)]
    pub project_ids: Vec<i64>,
    #[serde(default)]
    pub role_ids: Vec<i64>,
    #[serde(default)]
    pub type_ids: Vec<i64>,
    #[serde(default)]
    pub status_ids: Vec<i64>,
}

impl CustomActionConditions {
    pub fn matches(
        &self,
        project_id: i64,
        type_id: i64,
        status_id: i64,
        user_role_ids: &[i64],
        is_admin: bool,
    ) -> bool {
        if !self.project_ids.is_empty() && !self.project_ids.contains(&project_id) {
            return false;
        }
        if !self.type_ids.is_empty() && !self.type_ids.contains(&type_id) {
            return false;
        }
        if !self.status_ids.is_empty() && !self.status_ids.contains(&status_id) {
            return false;
        }
        if !is_admin
            && !self.role_ids.is_empty()
            && !self.role_ids.iter().any(|r| user_role_ids.contains(r))
        {
            return false;
        }
        true
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustomActionActions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority_id: Option<Option<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigned_to_id: Option<Option<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub responsible_id: Option<Option<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_id: Option<Option<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<Option<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_ratio: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_date: Option<Option<NaiveDate>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<Option<NaiveDate>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_data: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_internal: Option<bool>,
}

impl CustomActionActions {
    pub fn from_json_value(value: &Value) -> Result<Self, CoreError> {
        let mut merged = Map::new();
        match value {
            Value::Object(obj) => {
                Self::merge_object_into(&mut merged, obj)?;
            }
            Value::Array(items) => {
                for item in items {
                    let Some(obj) = item.as_object() else {
                        return Err(CoreError::validation(
                            "custom action array items must be JSON objects",
                        ));
                    };
                    if let Some(field) = obj
                        .get("field")
                        .or_else(|| obj.get("key"))
                        .and_then(|v| v.as_str())
                    {
                        let val = obj
                            .get("value")
                            .cloned()
                            .or_else(|| obj.get("values").and_then(|a| a.as_array()).and_then(|a| a.first().cloned()))
                            .unwrap_or(Value::Null);
                        Self::apply_kv(&mut merged, field, val)?;
                    } else {
                        Self::merge_object_into(&mut merged, obj)?;
                    }
                }
            }
            _ => {
                return Err(CoreError::validation(
                    "custom action 'actions' must be a JSON object or array",
                ));
            }
        }

        if merged.is_empty() {
            return Err(CoreError::validation(
                "custom action must specify at least one action",
            ));
        }

        let val = Value::Object(merged);
        Self::parse_normalized_object(&val)
    }

    fn merge_object_into(target: &mut Map<String, Value>, src: &Map<String, Value>) -> Result<(), CoreError> {
        for (k, v) in src {
            Self::apply_kv(target, k, v.clone())?;
        }
        Ok(())
    }

    fn is_cf_alias_key(key: &str) -> bool {
        if let Some(rest) = key.strip_prefix("cf_") {
            !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
        } else if let Some(rest) = key.strip_prefix("custom_field_") {
            !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
        } else {
            false
        }
    }

    fn is_allowed_action_key(key: &str) -> bool {
        matches!(
            key,
            "status_id"
                | "type_id"
                | "priority_id"
                | "assigned_to_id"
                | "responsible_id"
                | "version_id"
                | "category_id"
                | "done_ratio"
                | "start_date"
                | "due_date"
                | "subject"
                | "description"
                | "custom_data"
                | "comment"
                | "is_internal"
        ) || Self::is_cf_alias_key(key)
    }

    fn apply_kv(target: &mut Map<String, Value>, key: &str, val: Value) -> Result<(), CoreError> {
        if !Self::is_allowed_action_key(key) {
            return Err(CoreError::validation(format!(
                "Unknown custom action key '{key}'"
            )));
        }
        if Self::is_cf_alias_key(key) {
            let entry = target
                .entry("custom_data".to_string())
                .or_insert_with(|| Value::Object(Map::new()));
            if let Some(cf_map) = entry.as_object_mut() {
                cf_map.insert(key.to_string(), val);
            }
            return Ok(());
        }
        if key == "custom_data" {
            if let Some(incoming_cf) = val.as_object() {
                let entry = target
                    .entry("custom_data".to_string())
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Some(cf_map) = entry.as_object_mut() {
                    for (ck, cv) in incoming_cf {
                        cf_map.insert(ck.clone(), cv.clone());
                    }
                }
                return Ok(());
            } else {
                return Err(CoreError::validation("custom_data must be a JSON object"));
            }
        }
        target.insert(key.to_string(), val);
        Ok(())
    }

    fn parse_normalized_object(val: &Value) -> Result<Self, CoreError> {
        let obj = val
            .as_object()
            .ok_or_else(|| CoreError::validation("actions must be a JSON object"))?;

        let parse_opt_id = |k: &str| -> Result<Option<i64>, CoreError> {
            match obj.get(k) {
                None | Some(Value::Null) => Ok(None),
                Some(v) => v
                    .as_i64()
                    .map(Some)
                    .ok_or_else(|| CoreError::validation(format!("{k} must be an integer"))),
            }
        };

        let parse_dbl_id = |k: &str| -> Result<Option<Option<i64>>, CoreError> {
            match obj.get(k) {
                None => Ok(None),
                Some(Value::Null) => Ok(Some(None)),
                Some(v) => v
                    .as_i64()
                    .map(|id| Some(Some(id)))
                    .ok_or_else(|| CoreError::validation(format!("{k} must be an integer or null"))),
            }
        };

        let parse_dbl_date = |k: &str| -> Result<Option<Option<NaiveDate>>, CoreError> {
            match obj.get(k) {
                None => Ok(None),
                Some(Value::Null) => Ok(Some(None)),
                Some(Value::String(s)) => {
                    let s = s.trim();
                    if s.is_empty() {
                        Ok(Some(None))
                    } else {
                        let d = NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| {
                            CoreError::validation(format!("{k} must be YYYY-MM-DD"))
                        })?;
                        Ok(Some(Some(d)))
                    }
                }
                _ => Err(CoreError::validation(format!(
                    "{k} must be a date string or null"
                ))),
            }
        };

        let done_ratio = match obj.get("done_ratio") {
            None | Some(Value::Null) => None,
            Some(v) => {
                let n = v
                    .as_i64()
                    .ok_or_else(|| CoreError::validation("done_ratio must be an integer"))?;
                if !(0..=100).contains(&n) {
                    return Err(CoreError::validation("done_ratio must be between 0 and 100"));
                }
                Some(n as i32)
            }
        };

        let subject = match obj.get("subject") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => {
                let t = s.trim();
                if t.is_empty() {
                    return Err(CoreError::validation("subject cannot be empty"));
                }
                Some(t.to_string())
            }
            _ => return Err(CoreError::validation("subject must be a string")),
        };

        let description = match obj.get("description") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::String(s)) => Some(Some(s.clone())),
            _ => return Err(CoreError::validation("description must be a string or null")),
        };

        let comment = match obj.get("comment") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            _ => return Err(CoreError::validation("comment must be a string")),
        };

        let is_internal = match obj.get("is_internal") {
            None | Some(Value::Null) => None,
            Some(Value::Bool(b)) => Some(*b),
            _ => return Err(CoreError::validation("is_internal must be a boolean")),
        };

        let custom_data = match obj.get("custom_data") {
            None | Some(Value::Null) => None,
            Some(v) if v.is_object() => Some(v.clone()),
            _ => return Err(CoreError::validation("custom_data must be a JSON object")),
        };

        Ok(Self {
            status_id: parse_opt_id("status_id")?,
            type_id: parse_opt_id("type_id")?,
            priority_id: parse_dbl_id("priority_id")?,
            assigned_to_id: parse_dbl_id("assigned_to_id")?,
            responsible_id: parse_dbl_id("responsible_id")?,
            version_id: parse_dbl_id("version_id")?,
            category_id: parse_dbl_id("category_id")?,
            done_ratio,
            start_date: parse_dbl_date("start_date")?,
            due_date: parse_dbl_date("due_date")?,
            subject,
            description,
            custom_data,
            comment,
            is_internal,
        })
    }

    pub fn to_normalized_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| Value::Object(Map::new()))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustomAction {
    pub id: CustomActionId,
    pub org_id: OrgId,
    pub name: String,
    pub description: Option<String>,
    pub position: i32,
    pub conditions: CustomActionConditions,
    pub actions: CustomActionActions,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum BulkWorkPackageAction {
    Edit,
    Move,
    Delete,
}

impl TryFrom<&str> for BulkWorkPackageAction {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value.trim() {
            "edit" => Ok(Self::Edit),
            "move" => Ok(Self::Move),
            "delete" => Ok(Self::Delete),
            other => Err(CoreError::validation(format!(
                "Invalid bulk action '{other}'; expected edit, move, or delete"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions_match_empty_and_scoped() {
        let any = CustomActionConditions::default();
        assert!(any.matches(1, 2, 3, &[], false));

        let scoped = CustomActionConditions {
            project_ids: vec![10],
            role_ids: vec![5],
            type_ids: vec![2],
            status_ids: vec![3],
        };
        assert!(scoped.matches(10, 2, 3, &[5], false));
        assert!(!scoped.matches(11, 2, 3, &[5], false));
        assert!(!scoped.matches(10, 9, 3, &[5], false));
        assert!(!scoped.matches(10, 2, 9, &[5], false));
        assert!(!scoped.matches(10, 2, 3, &[6], false));
        // Admin bypasses role_ids check, still enforces project/type/status
        assert!(scoped.matches(10, 2, 3, &[], true));
        assert!(!scoped.matches(11, 2, 3, &[], true));
    }

    #[test]
    fn actions_parse_object_and_array() {
        let obj = serde_json::json!({
            "status_id": 4,
            "assigned_to_id": null,
            "cf_12": "ok",
            "comment": "Automated"
        });
        let parsed = CustomActionActions::from_json_value(&obj).unwrap();
        assert_eq!(parsed.status_id, Some(4));
        assert_eq!(parsed.assigned_to_id, Some(None));
        assert_eq!(
            parsed.custom_data,
            Some(serde_json::json!({ "cf_12": "ok" }))
        );
        assert_eq!(parsed.comment.as_deref(), Some("Automated"));

        let arr = serde_json::json!([
            { "field": "status_id", "value": 7 },
            { "comment": "Done via array" }
        ]);
        let parsed_arr = CustomActionActions::from_json_value(&arr).unwrap();
        assert_eq!(parsed_arr.status_id, Some(7));
        assert_eq!(parsed_arr.comment.as_deref(), Some("Done via array"));
    }

    #[test]
    fn rejects_unknown_action_keys_and_empty_actions() {
        assert!(CustomActionActions::from_json_value(&serde_json::json!({})).is_err());
        assert!(CustomActionActions::from_json_value(&serde_json::json!([])).is_err());
        assert!(
            CustomActionActions::from_json_value(&serde_json::json!({ "unknown_field": 123 }))
                .is_err()
        );
        assert!(
            CustomActionActions::from_json_value(&serde_json::json!({
                "status_id": 4,
                "unknown_field": 123
            }))
            .is_err()
        );
        assert!(
            CustomActionActions::from_json_value(&serde_json::json!([
                { "field": "unknown_field", "value": 123 }
            ]))
            .is_err()
        );
        assert!(
            CustomActionActions::from_json_value(&serde_json::json!({ "cf_abc": "bad" })).is_err()
        );
        assert!(CustomActionActions::from_json_value(&serde_json::json!({
            "custom_field_9": "ok"
        }))
        .is_ok());
    }
}
