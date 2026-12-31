//! A bounded, data-only subset of JSON Forms. No external references or scripts.
use super::InvalidMcd;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[test]
fn validates_visible_required_fields_and_rejects_unknown_controls() {
    let form:JsonForms=serde_json::from_value(serde_json::json!({"schema":{"type":"object","required":["mode","count"],"properties":{"mode":{"type":"string","enum":["prod","dev"]},"count":{"type":"integer","minimum":1,"showIf":{"field":"mode","equals":"prod"}},"date":{"type":"string","format":"date"}}}})).unwrap();
    form.validate().unwrap();
    for (value, valid) in [
        (serde_json::json!({"mode":"dev"}), true),
        (serde_json::json!({"mode":"prod","count":1}), true),
        (serde_json::json!({"mode":"prod","count":0}), false),
        (serde_json::json!({"mode":"dev","count":2}), false),
        (serde_json::json!({"mode":"dev","date":"2026-02-29"}), false),
        (serde_json::json!({"mode":"dev","admin":true}), false),
    ] {
        assert_eq!(form.accepts(&value), valid, "{value}");
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JsonForms {
    schema: Schema,
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Schema {
    r#type: String,
    properties: BTreeMap<String, Field>,
    #[serde(default)]
    required: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Field {
    r#type: String,
    title: Option<String>,
    description: Option<String>,
    format: Option<String>,
    group: Option<String>,
    #[serde(rename = "enum")]
    options: Option<Vec<String>>,
    items: Option<Items>,
    minimum: Option<serde_json::Number>,
    maximum: Option<serde_json::Number>,
    min_length: Option<usize>,
    max_length: Option<usize>,
    show_if: Option<Condition>,
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Items {
    r#type: String,
    #[serde(rename = "enum")]
    options: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Condition {
    field: String,
    equals: Value,
}
fn choices(v: &[String]) -> bool {
    (1..=24).contains(&v.len())
        && v.iter()
            .enumerate()
            .all(|(i, s)| !s.trim().is_empty() && s.len() <= 128 && !v[..i].contains(s))
}
impl JsonForms {
    pub(super) fn validate(&self) -> Result<(), InvalidMcd> {
        let s = &self.schema;
        if s.r#type != "object"
            || !(1..=24).contains(&s.properties.len())
            || s.required.iter().any(|k| !s.properties.contains_key(k))
            || serde_json::to_vec(self).map_err(|_| InvalidMcd)?.len() > 24576
        {
            return Err(InvalidMcd);
        }
        for (name, f) in &s.properties {
            if name.is_empty()
                || name.len() > 64
                || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                || matches!(
                    name.as_str(),
                    "constructor"
                        | "prototype"
                        | "__proto__"
                        | "toString"
                        | "valueOf"
                        | "hasOwnProperty"
                )
                || !f.valid()
                || f.show_if.as_ref().is_some_and(|c| {
                    !s.properties.get(&c.field).is_some_and(|p| {
                        p.show_if.is_none() && !c.equals.is_array() && p.accepts(&c.equals)
                    })
                })
            {
                return Err(InvalidMcd);
            }
        }
        Ok(())
    }
    pub(super) fn accepts(&self, value: &Value) -> bool {
        let Some(map) = value.as_object() else {
            return false;
        };
        map.keys().all(|k| self.schema.properties.contains_key(k))
            && self.schema.properties.iter().all(|(k, f)| {
                if f.show_if
                    .as_ref()
                    .is_some_and(|c| map.get(&c.field) != Some(&c.equals))
                {
                    return !map.contains_key(k);
                }
                let required = self.schema.required.contains(k);
                match map.get(k) {
                    None => !required,
                    Some(v) => {
                        f.accepts(v)
                            && (!required
                                || (!v.as_str().is_some_and(|s| s.trim().is_empty())
                                    && !v.as_array().is_some_and(Vec::is_empty)))
                    }
                }
            })
    }
}
impl Field {
    fn valid(&self) -> bool {
        let text = self.r#type == "string";
        let number = matches!(self.r#type.as_str(), "integer" | "number");
        (text || number || matches!(self.r#type.as_str(), "boolean" | "array"))
            && (number || (self.minimum.is_none() && self.maximum.is_none()))
            && self
                .minimum
                .as_ref()
                .and_then(|v| v.as_f64())
                .unwrap_or(f64::MIN)
                <= self
                    .maximum
                    .as_ref()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(f64::MAX)
            && (text
                || (self.options.is_none()
                    && self.format.is_none()
                    && self.min_length.is_none()
                    && self.max_length.is_none()))
            && self.min_length.unwrap_or(0) <= self.max_length.unwrap_or(4096)
            && self.max_length.unwrap_or(4096) <= 4096
            && self.options.as_ref().is_none_or(|v| choices(v))
            && match self.format.as_deref() {
                None => true,
                Some("date" | "time" | "textarea") => self.options.is_none(),
                Some("radio") => self.options.is_some(),
                _ => false,
            }
            && match &self.items {
                None => self.r#type != "array",
                Some(i) => self.r#type == "array" && i.r#type == "string" && choices(&i.options),
            }
    }
    fn accepts(&self, v: &Value) -> bool {
        match self.r#type.as_str() {
            "boolean" => v.is_boolean(),
            "array" => self.items.as_ref().is_some_and(|i| {
                v.as_array().is_some_and(|a| {
                    a.len() <= i.options.len()
                        && a.iter()
                            .enumerate()
                            .all(|(n, x)| !a[..n].contains(x) && i.options.iter().any(|o| x == o))
                })
            }),
            "number" | "integer" => v.as_f64().is_some_and(|n| {
                (self.r#type != "integer" || (n.fract() == 0.0 && n.abs() <= 9007199254740991.0))
                    && self
                        .minimum
                        .as_ref()
                        .and_then(|v| v.as_f64())
                        .is_none_or(|min| n >= min)
                    && self
                        .maximum
                        .as_ref()
                        .and_then(|v| v.as_f64())
                        .is_none_or(|max| n <= max)
            }),
            "string" => v.as_str().is_some_and(|s| {
                (self.min_length.unwrap_or(0)..=self.max_length.unwrap_or(4096))
                    .contains(&s.chars().count())
                    && self
                        .options
                        .as_ref()
                        .is_none_or(|a| a.iter().any(|o| o == s))
                    && match self.format.as_deref() {
                        Some("date") => {
                            s.len() == 10
                                && chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
                        }
                        Some("time") => {
                            s.len() == 5 && chrono::NaiveTime::parse_from_str(s, "%H:%M").is_ok()
                        }
                        _ => true,
                    }
            }),
            _ => false,
        }
    }
}
