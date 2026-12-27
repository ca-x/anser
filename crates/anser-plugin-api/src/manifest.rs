//! Plugin protocol V2. Only the host adapts these contracts to a runtime.

use crate::{Capabilities, ChannelDirection, ReceiveProtocol, RouteInfo};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Wire protocol, independent of both the application and individual plugin releases.
pub const PLUGIN_PROTOCOL_VERSION: u16 = 2;

/// Static, side-effect free discovery. Never include live configuration or credentials.
pub trait Plugin: Send + Sync + 'static {
    fn manifest(&self) -> PluginManifest;
}

/// Identifies the job performed by a plugin, independently of its identifier.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginKind {
    Channel,
    Task,
    ContentTransform,
}

impl PluginKind {
    /// The stable segment used in service names and the HTTP inventory.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Channel => "channel",
            Self::Task => "task",
            Self::ContentTransform => "content_transform",
        }
    }
}

/// Shared by built-in registrations and Topic announcements.
pub fn valid_plugin_id(id: &str) -> bool {
    id.len() <= 96
        && id.split(['.', '_', '-']).all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// The complete discovery response. The host validates it before admitting any calls.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PluginManifest {
    pub protocol_version: u16,
    pub id: String,
    pub version: String,
    pub display_name: String,
    pub service: PluginService,
    pub config_schema: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor: Option<ConfigEditor>,
}

/// Each service exposes exactly one kind of invocation.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PluginService {
    Channel(ChannelSpec),
    Task {
        input: TaskInput,
    },
    ContentTransform {
        artifacts: bool,
        /// Dynamic field -> the only settings needed to discover its choices.
        options: BTreeMap<String, Vec<String>>,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskInput {
    None,
    Json,
}

/// Host-owned discovery methods, not arbitrary URLs or runtime method names.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceDiscovery {
    Blink1,
    Lazycat,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelSpec {
    pub delivery: Option<Capabilities>,
    pub receive: Option<ReceiveProtocol>,
    pub proxy: bool,
    pub devices: Option<DeviceDiscovery>,
}

impl ChannelSpec {
    pub fn direction(&self) -> ChannelDirection {
        match (&self.receive, &self.delivery) {
            (Some(_), Some(_)) => ChannelDirection::Bidirectional,
            (Some(_), None) => ChannelDirection::Ingress,
            _ => ChannelDirection::Egress,
        }
    }

    pub fn routes(&self) -> &[RouteInfo] {
        self.receive.as_ref().map_or(&[], |r| r.routes.as_slice())
    }
}

/// Only `fields` are readable. Omitted credentials may be reused only if their
/// bound endpoint and identity fields have not changed.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigEditor {
    pub fields: Vec<String>,
    pub credentials: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reset_on_credential_change: BTreeMap<String, Vec<String>>,
}

impl ConfigEditor {
    pub fn new(fields: &[&str]) -> Self {
        Self {
            fields: names(fields),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn credential(mut self, field: &str, bindings: &[&str]) -> Self {
        self.credentials.insert(field.into(), names(bindings));
        self
    }

    #[must_use]
    pub fn reset_on_change(mut self, credential: &str, fields: &[&str]) -> Self {
        self.reset_on_credential_change
            .insert(credential.into(), names(fields));
        self
    }
}

fn names(fields: &[&str]) -> Vec<String> {
    fields.iter().map(|name| (*name).into()).collect()
}

/// Public capability names; availability and authorization are separate checks.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginFeature {
    Send,
    Receive,
    Proxy,
    Devices,
    AccountEditor,
    Run,
    TaskInput,
    Transform,
    Artifacts,
    PersistentSettings,
    ConfigOptions,
}

impl PluginManifest {
    pub fn new(
        id: &str,
        display_name: &str,
        version: &str,
        service: PluginService,
        config_schema: Value,
    ) -> Self {
        Self {
            protocol_version: PLUGIN_PROTOCOL_VERSION,
            id: id.into(),
            version: version.into(),
            display_name: display_name.into(),
            service,
            config_schema,
            editor: None,
        }
    }

    #[must_use]
    pub fn with_editor(mut self, editor: ConfigEditor) -> Self {
        self.editor = Some(editor);
        self
    }

    pub const fn kind(&self) -> PluginKind {
        match self.service {
            PluginService::Channel(_) => PluginKind::Channel,
            PluginService::Task { .. } => PluginKind::Task,
            PluginService::ContentTransform { .. } => PluginKind::ContentTransform,
        }
    }

    pub fn channel(&self) -> Option<&ChannelSpec> {
        match &self.service {
            PluginService::Channel(spec) => Some(spec),
            _ => None,
        }
    }

    pub fn option_fields(&self, field: &str) -> Option<&[String]> {
        match &self.service {
            PluginService::ContentTransform { options, .. } => {
                options.get(field).map(Vec::as_slice)
            }
            _ => None,
        }
    }

    pub fn features(&self) -> Vec<PluginFeature> {
        use PluginFeature as F;
        let mut features = Vec::new();
        match &self.service {
            PluginService::Channel(spec) => {
                if spec.delivery.is_some() {
                    features.push(F::Send);
                }
                if spec.receive.is_some() {
                    features.push(F::Receive);
                }
                if spec.proxy {
                    features.push(F::Proxy);
                }
                if spec.devices.is_some() {
                    features.push(F::Devices);
                }
                if self.editor.is_some() {
                    features.push(F::AccountEditor);
                }
            }
            PluginService::Task { input } => {
                features.push(F::Run);
                if *input == TaskInput::Json {
                    features.push(F::TaskInput);
                }
            }
            PluginService::ContentTransform { artifacts, options } => {
                features.push(F::Transform);
                if *artifacts {
                    features.push(F::Artifacts);
                }
                if self.editor.is_some() {
                    features.push(F::PersistentSettings);
                }
                if !options.is_empty() {
                    features.push(F::ConfigOptions);
                }
            }
        }
        features
    }

    /// Keep existing Web, NSH and CLI consumers working. This is a one-way
    /// projection: presentation annotations never grant a host capability.
    pub fn client_schema(&self) -> Value {
        let mut schema = self.config_schema.clone();
        if let Some(editor) = &self.editor {
            schema["x-anser-ui"]["account_editor"] = json!(editor);
        }
        match &self.service {
            PluginService::Channel(spec) => {
                schema["x-anser-version"] = json!(self.version);
                match spec.devices {
                    Some(DeviceDiscovery::Lazycat) => {
                        schema["x-anser-ui"]["widget"] = json!("lazycat_devices")
                    }
                    Some(DeviceDiscovery::Blink1) => {
                        schema["properties"]["serial"]["x-anser-ui"]["dynamic_options"] =
                            json!({"fields": []})
                    }
                    None => {}
                }
            }
            PluginService::Task { input } => schema["x-anser-ui"]["task_input"] = json!(input),
            PluginService::ContentTransform { options, .. } => {
                if self.editor.is_some() {
                    schema["x-anser-ui"]["persistent_settings"] = json!(true);
                }
                for (name, fields) in options {
                    schema["properties"][name]["x-anser-ui"]["dynamic_options"] =
                        json!({"fields": fields});
                }
            }
        }
        schema
    }
}
