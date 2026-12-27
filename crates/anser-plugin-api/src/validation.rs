//! Validate the parts of the schema interpreted by Anser. Provider-specific
//! configuration constraints are still enforced by the plugin at invocation.
use std::collections::HashSet;

use serde_json::{Map, Value};

use crate::{
    ChannelSpec, ConfigEditor, DeviceDiscovery, PLUGIN_PROTOCOL_VERSION, PluginManifest,
    PluginService, ReceiveProtocol, valid_plugin_id,
};

/// Static diagnostics: never echo a plugin response or a credential.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ManifestError {
    #[error("unsupported plugin protocol version")]
    Protocol,
    #[error("invalid plugin identity or release version")]
    Identity,
    #[error("invalid configuration schema or UI annotations")]
    Schema,
    #[error("invalid editor or credential bindings")]
    Editor,
    #[error("invalid service capability declaration")]
    Service,
    #[error("invalid receive routes or headers")]
    Receive,
}

type Properties = Map<String, Value>;

impl PluginManifest {
    /// Validate discovery before making a plugin available, even if disabled.
    ///
    /// # Errors
    /// Returns the category of the first incompatible declaration.
    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.protocol_version != PLUGIN_PROTOCOL_VERSION {
            return Err(ManifestError::Protocol);
        }
        if !valid_plugin_id(&self.id)
            || self.display_name.trim().is_empty()
            || self.display_name.chars().any(char::is_control)
            || !semver::Version::parse(&self.version)
                .is_ok_and(|v| v.pre.is_empty() && v.build.is_empty())
        {
            return Err(ManifestError::Identity);
        }
        let schema = &self.config_schema;
        let properties = schema["properties"]
            .as_object()
            .ok_or(ManifestError::Schema)?;
        if schema["type"] != "object"
            || schema.get("x-anser-version").is_some()
            || !valid_schema(schema, properties)
        {
            return Err(ManifestError::Schema);
        }
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| !editor.valid(properties))
        {
            return Err(ManifestError::Editor);
        }
        match &self.service {
            PluginService::Channel(spec) => spec.validate(&self.id, properties)?,
            PluginService::Task { .. } if self.editor.is_some() => {
                return Err(ManifestError::Service);
            }
            PluginService::ContentTransform { options, .. } => {
                for (field, dependencies) in options {
                    let editor = self.editor.as_ref().ok_or(ManifestError::Service)?;
                    if !editor.fields.contains(field) || !editor.valid_bindings(field, dependencies)
                    {
                        return Err(ManifestError::Service);
                    }
                }
            }
            PluginService::Task { .. } => {}
        }
        Ok(())
    }
}

fn unique<T: Eq + std::hash::Hash>(items: &[T]) -> bool {
    let mut seen = HashSet::new();
    items.iter().all(|item| seen.insert(item))
}

fn readable(properties: &Properties, key: &str) -> bool {
    key != "proxy"
        && properties
            .get(key)
            .is_some_and(|field| field["writeOnly"] != true && field["format"] != "password")
}

impl ConfigEditor {
    fn valid_bindings(&self, field: &str, bindings: &[String]) -> bool {
        unique(bindings)
            && bindings.iter().all(|key| {
                key != field && (self.fields.contains(key) || self.credentials.contains_key(key))
            })
    }

    fn valid(&self, properties: &Properties) -> bool {
        unique(&self.fields)
            && self.fields.iter().all(|key| readable(properties, key))
            && self.credentials.iter().all(|(key, bindings)| {
                key != "proxy"
                    && properties.get(key).is_some_and(|v| v["writeOnly"] == true)
                    && self.valid_bindings(key, bindings)
            })
            && self.reset_on_credential_change.iter().all(|(key, fields)| {
                self.credentials.contains_key(key)
                    && unique(fields)
                    && fields.iter().all(|name| readable(properties, name))
            })
    }
}

fn localized(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|labels| !labels.is_empty() && labels.values().all(Value::is_string))
}

fn valid_schema(schema: &Value, properties: &Properties) -> bool {
    // Whole-object examples and defaults bypass the field-level secret checks.
    if ["default", "example", "examples", "const", "enum"]
        .iter()
        .any(|key| schema.get(key).is_some())
    {
        return false;
    }
    if let Some(ui) = schema.get("x-anser-ui") {
        if !ui.as_object().is_some_and(|object| {
            object.iter().all(|(key, value)| match key.as_str() {
                "label" | "help" => localized(value),
                "form_fields" | "presets" => true,
                _ => false,
            })
        }) {
            return false;
        }
        if let Some(presets) = ui.get("presets")
            && !presets.as_array().is_some_and(|list| {
                list.iter().all(|preset| {
                    localized(&preset["label"])
                        && preset.get("description").is_none_or(localized)
                        && preset["values"]
                            .as_object()
                            .is_some_and(|values| values.keys().all(|k| readable(properties, k)))
                })
            })
        {
            return false;
        }
    }
    for fields in [
        schema.get("required"),
        schema["x-anser-ui"].get("form_fields"),
    ]
    .into_iter()
    .flatten()
    {
        if !fields.as_array().is_some_and(|list| {
            unique(list)
                && list.iter().all(|key| {
                    key.as_str()
                        .is_some_and(|name| name != "proxy" && properties.contains_key(name))
                })
        }) {
            return false;
        }
    }
    properties.iter().all(|(name, field)| {
        field.is_object()
            && !name.is_empty()
            && !matches!(name.as_str(), "__proto__" | "constructor" | "prototype")
            && field.get("writeOnly").is_none_or(Value::is_boolean)
            && (field["format"] != "password" || field["writeOnly"] == true)
            && (readable(properties, name)
                || ["default", "examples", "example", "enum", "const"]
                    .iter()
                    .all(|k| field.get(k).is_none()))
            && field
                .get("x-anser-ui")
                .is_none_or(|ui| valid_field_ui(ui, properties))
    })
}

fn valid_field_ui(ui: &Value, properties: &Properties) -> bool {
    let Some(annotations) = ui.as_object() else {
        return false;
    };
    annotations.iter().all(|(name, value)| match name.as_str() {
        "label" | "description" => localized(value),
        "option_labels" => value
            .as_object()
            .is_some_and(|labels| labels.values().all(localized)),
        "widget" => value == "color",
        "visible_when" | "required_when" => {
            value["field"]
                .as_str()
                .is_some_and(|name| readable(properties, name))
                && (value.get("equals").is_some() ^ value["one_of"].is_array())
        }
        "links" => value.as_array().is_some_and(|links| {
            links.iter().all(|link| {
                localized(&link["label"])
                    && link["url"]
                        .as_str()
                        .and_then(|href| url::Url::parse(href).ok())
                        .is_some_and(|url| {
                            url.scheme() == "https"
                                && url.username().is_empty()
                                && url.password().is_none()
                        })
            })
        }),
        _ => false,
    })
}

impl ChannelSpec {
    fn validate(&self, id: &str, properties: &Properties) -> Result<(), ManifestError> {
        if self.delivery.is_none() && self.receive.is_none()
            || self.delivery.as_ref().is_some_and(|d| d.formats.is_empty())
            || self.proxy != properties.contains_key("proxy")
            || self.proxy && (self.delivery.is_none() || properties["proxy"]["writeOnly"] != true)
            || self.delivery.is_none() && self.devices.is_some()
            || match self.devices {
                Some(DeviceDiscovery::Lazycat) => id != "lazycat",
                Some(DeviceDiscovery::Blink1) => id != "blink1" || !readable(properties, "serial"),
                None => false,
            }
        {
            return Err(ManifestError::Service);
        }
        if self.receive.as_ref().is_some_and(|r| !r.valid()) {
            return Err(ManifestError::Receive);
        }
        Ok(())
    }
}

impl ReceiveProtocol {
    fn valid(&self) -> bool {
        let mut seen = HashSet::new();
        self.valid_headers()
            && unique(&self.headers)
            && !self.routes.is_empty()
            && self.routes.iter().all(|route| {
                matches!(route.method.as_str(), "POST" | "PUT")
                    && valid_path(&route.path)
                    && seen.insert((&route.method, &route.path))
            })
    }
}

fn valid_path(path: &str) -> bool {
    let literal = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
    };
    path == "/"
        || path.strip_prefix('/').is_some_and(|path| {
            path.split('/').all(|part| {
                if let Some((prefix, rest)) = part.split_once('{') {
                    rest.split_once('}').is_some_and(|(name, suffix)| {
                        literal(prefix) && literal(suffix) && valid_plugin_id(name)
                    })
                } else {
                    !matches!(part, "" | "." | "..") && literal(part)
                }
            })
        })
}
