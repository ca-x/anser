//! Deliver a notification by playing an effect on a server-attached blink(1).

use anser_blink1::Settings;
use anser_core::{ChannelAccount, Message, MessageFormat};
use anser_plugin_api::{
    Capabilities, ChannelService, ChannelSpec, ConfigEditor, DeviceDiscovery, Plugin,
    PluginManifest, PluginService, SendError, SendFuture, SendOutcome,
};
use serde_json::Value;

/// An outbound channel for a USB notification light.
#[derive(Debug, Default)]
pub struct Blink1Control;

fn channel_error(error: anser_blink1::Error) -> SendError {
    SendError::new(error.code(), &error.to_string(), error.retryable())
}

fn worker_error(_: tokio::task::JoinError) -> SendError {
    SendError::new("blink1_worker", "The USB worker stopped", true)
}

impl Blink1Control {
    /// Enumerates the serial numbers of lights attached to this host.
    ///
    /// # Errors
    ///
    /// Returns a channel error if HID enumeration fails.
    pub async fn devices(&self) -> Result<Vec<String>, SendError> {
        tokio::task::spawn_blocking(anser_blink1::devices)
            .await
            .map_err(worker_error)?
            .map_err(channel_error)
    }
}

impl Plugin for Blink1Control {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new(
            "blink1",
            "blink(1) Control",
            env!("CARGO_PKG_VERSION"),
            PluginService::Channel(ChannelSpec {
                delivery: Some(Capabilities {
                    formats: vec![
                        MessageFormat::Text,
                        MessageFormat::Markdown,
                        MessageFormat::Html,
                    ],
                    ..Capabilities::default()
                }),
                devices: Some(DeviceDiscovery::Blink1),
                ..ChannelSpec::default()
            }),
            config_schema(),
        )
        .with_editor(ConfigEditor::new(&[
            "serial",
            "effect",
            "color",
            "brightness",
            "duration_ms",
            "step_ms",
            "repeats",
            "led",
        ]))
    }
}

fn config_schema() -> Value {
    serde_json::from_str(include_str!("../schema.json"))
        .expect("the bundled blink(1) schema must be valid JSON")
}

impl ChannelService for Blink1Control {
    fn validate_config(&self, config: &Value) -> Result<(), SendError> {
        Settings::parse(config).map(|_| ()).map_err(channel_error)
    }

    fn send<'a>(&'a self, account: &'a ChannelAccount, _: &'a Message) -> SendFuture<'a> {
        Box::pin(async move {
            let settings = Settings::parse(&account.config).map_err(channel_error)?;
            tokio::task::spawn_blocking(move || settings.play())
                .await
                .map_err(worker_error)?
                .map_err(channel_error)?;
            Ok(SendOutcome::Delivered)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn documented_defaults_and_example_are_valid_without_usb() {
        let schema = Blink1Control.manifest().client_schema();
        let defaults = schema["properties"]
            .as_object()
            .unwrap()
            .iter()
            .filter_map(|(key, field)| Some((key.clone(), field.get("default")?.clone())))
            .collect();
        Blink1Control
            .validate_config(&Value::Object(defaults))
            .unwrap();
        let example = serde_json::from_str(include_str!("../example.json")).unwrap();
        Blink1Control.validate_config(&example).unwrap();
    }

    #[tokio::test]
    async fn delivery_rejects_invalid_account_settings_before_opening_usb() {
        let account = ChannelAccount {
            config: json!({"repeats": 99}),
        };
        let error = Blink1Control
            .send(&account, &Message::default())
            .await
            .unwrap_err();
        assert!(!error.retryable);
    }
}
