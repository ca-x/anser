//! Rutis registration and invocation for on-demand plugins.

use anser_core::Message;
use anser_plugin_api::{ConfigOption, PluginKind, PluginManifest, TaskOutput, TransformOutput};
use rutis::Ctx;
use rutis_bridge::session::call_service;
use serde_json::Value;

use super::{HostError, channel_error};
use crate::lifecycle::{Factory, Lifecycle};

struct Registration {
    kind: PluginKind,
    id: &'static str,
    factory: Factory,
}

// Register each action once. Only transform services expose settings RPCs.
macro_rules! actions {
    ($(#[$attr:meta] $kind:ident, $module:ident, $id:literal, $name:literal, $plugin:ty;)*) => {
        $(#[$attr] actions!(@adapter $kind, $module, $name, $plugin);)*
        const BUILT_INS: &[Registration] = &[
            $(#[$attr] Registration {
                kind: PluginKind::$kind,
                id: $id,
                factory: |root| root.plugin($module::Plugin),
            },)*
        ];
    };
    (@adapter $kind:ident, $module:ident, $name:literal, $plugin:ty) => {
        mod $module {
            use anser_plugin_api::{Plugin as _, PluginManifest, PluginError};
            use rutis::Ctx;
            use serde_json::Value;

            pub(super) struct Plugin;

            impl rutis::Plugin for Plugin {
                type Deps = ();

                async fn apply(&self, ctx: &Ctx, _: ()) -> rutis::Result {
                    ctx.provide(Service(<$plugin>::default()))?;
                    Ok(())
                }
            }

            struct Service($plugin);
            actions!(@methods $kind, $name);
        }
    };
    (@methods Task, $name:literal) => {
        use anser_plugin_api::TaskService;

        #[rutis::service(name = $name)]
        impl Service {
            pub fn manifest(&self) -> PluginManifest {
                self.0.manifest()
            }

            pub async fn run(&self, config: Value, input: Value) -> Result<anser_plugin_api::TaskOutput, PluginError> {
                self.0.run(&config, &input).await
            }
        }
    };
    (@methods ContentTransform, $name:literal) => {
        use anser_plugin_api::ContentTransformService;

        #[rutis::service(name = $name)]
        impl Service {
            pub fn manifest(&self) -> PluginManifest {
                self.0.manifest()
            }

            pub async fn transform(&self, config: Value, message: anser_core::Message) -> Result<anser_plugin_api::TransformOutput, PluginError> {
                self.0.transform(&config, message).await
            }

            pub fn validate_settings(&self, config: Value) -> Result<(), PluginError> {
                self.0.validate_settings(&config)
            }

            pub async fn config_options(&self, field: String, config: Value) -> Result<Vec<anser_plugin_api::ConfigOption>, PluginError> {
                self.0.config_options(&field, &config).await
            }
        }
    };
}

actions! {
    #[cfg(feature = "certificate-expiration")]
    Task, certificate_expiration, "certificate-expiration", "anser.task.certificate-expiration", anser_plugin_certificate_expiration::CertificateExpiration;
    #[cfg(feature = "weather-wttr")]
    Task, wttr_weather, "wttr-weather", "anser.task.wttr-weather", anser_plugin_weather_wttr::WttrWeather;
    #[cfg(feature = "weather-open-meteo")]
    Task, open_meteo_weather, "open-meteo-weather", "anser.task.open-meteo-weather", anser_plugin_weather_open_meteo::OpenMeteoWeather;
    #[cfg(test)]
    ContentTransform, text_affix, "text-affix", "anser.content_transform.text-affix", super::tests::TextAffix;
    #[cfg(feature = "neutts")]
    ContentTransform, neutts, "neutts", "anser.content_transform.neutts", anser_plugin_neutts::NeuTts;
    #[cfg(feature = "openai-tts")]
    ContentTransform, openai_tts, "openai-tts", "anser.content_transform.openai-tts", anser_plugin_openai_tts::OpenAiTts;
}

pub(super) struct Action {
    pub manifest: PluginManifest,
    lifecycle: Lifecycle,
    service: String,
}

impl Action {
    pub fn available(&self) -> bool {
        self.lifecycle.admit().is_ok()
    }
}

pub(super) struct Actions(Vec<Action>);

impl Actions {
    pub async fn mount(root: &Ctx) -> Result<Self, HostError> {
        let mut actions: Vec<Action> = Vec::with_capacity(BUILT_INS.len());
        for registration in BUILT_INS {
            let Registration { kind, id, factory } = *registration;
            let service = format!("anser.{}.{id}", kind.as_str());
            if actions.iter().any(|action| action.service == service) {
                return Err(HostError::Registration(service));
            }
            let lifecycle = Lifecycle::mount(root, factory)
                .await
                .map_err(|_| HostError::Startup)?;
            let manifest = super::load_manifest(root, &service, kind, id).await?;
            actions.push(Action {
                manifest,
                lifecycle,
                service,
            });
        }
        Ok(Self(actions))
    }

    pub fn installed(&self) -> &[Action] {
        &self.0
    }

    fn find(&self, kind: PluginKind, id: &str) -> Result<&Action, HostError> {
        self.0
            .iter()
            .find(|action| action.manifest.kind() == kind && action.manifest.id == id)
            .ok_or(HostError::PluginNotFound)
    }

    pub async fn run(
        &self,
        root: &Ctx,
        id: &str,
        config: Value,
        input: Value,
    ) -> Result<TaskOutput, HostError> {
        let action = self.find(PluginKind::Task, id)?;
        let _admission = action.lifecycle.admit()?;
        call_service(root, &action.service, "run", (config, input))
            .await
            .map_err(channel_error)
    }

    pub async fn transform(
        &self,
        root: &Ctx,
        id: &str,
        config: Value,
        message: Message,
    ) -> Result<TransformOutput, HostError> {
        let action = self.find(PluginKind::ContentTransform, id)?;
        let _admission = action.lifecycle.admit()?;
        let output: TransformOutput =
            call_service(root, &action.service, "transform", (config, message))
                .await
                .map_err(channel_error)?;
        if !output.artifacts.is_empty()
            && !matches!(
                action.manifest.service,
                anser_plugin_api::PluginService::ContentTransform {
                    artifacts: true,
                    ..
                }
            )
        {
            return Err(HostError::Registration(action.service.clone()));
        }
        Ok(output)
    }

    pub async fn validate_transform_settings(
        &self,
        root: &Ctx,
        id: &str,
        config: &Value,
    ) -> Result<(), HostError> {
        let action = self.find(PluginKind::ContentTransform, id)?;
        if action.manifest.editor.is_none() {
            return Err(HostError::PluginNotFound);
        }
        let _admission = action.lifecycle.admit()?;
        call_service(root, &action.service, "validateSettings", (config,))
            .await
            .map_err(channel_error)
    }

    pub async fn transform_options(
        &self,
        root: &Ctx,
        id: &str,
        field: &str,
        config: &Value,
    ) -> Result<Vec<ConfigOption>, HostError> {
        let action = self.find(PluginKind::ContentTransform, id)?;
        let fields = action
            .manifest
            .option_fields(field)
            .ok_or(HostError::PluginNotFound)?;
        let config = Value::Object(
            fields
                .iter()
                .filter_map(|key| Some((key.clone(), config.get(key)?.clone())))
                .collect(),
        );
        let _admission = action.lifecycle.admit()?;
        call_service(root, &action.service, "configOptions", (field, config))
            .await
            .map_err(channel_error)
    }
}

#[cfg(test)]
mod tests {
    use anser_core::Message;
    use anser_plugin_api::{
        ContentTransformService, PluginFuture, PluginKind, PluginManifest, TransformOutput,
    };
    use serde_json::{Value, json};

    use crate::{ChannelHost, HostError};

    #[derive(Default)]
    pub(super) struct TextAffix;

    impl anser_plugin_api::Plugin for TextAffix {
        fn manifest(&self) -> PluginManifest {
            PluginManifest::new(
                "text-affix",
                "Title prefix fixture",
                "1.0.0",
                anser_plugin_api::PluginService::ContentTransform {
                    artifacts: false,
                    options: Default::default(),
                },
                json!({"type":"object","properties":{"title_prefix":{"type":"string"}}}),
            )
        }
    }

    impl ContentTransformService for TextAffix {
        fn transform<'a>(
            &'a self,
            config: &'a Value,
            mut message: Message,
        ) -> PluginFuture<'a, TransformOutput> {
            Box::pin(async move {
                message
                    .title
                    .insert_str(0, config["title_prefix"].as_str().unwrap());
                Ok(TransformOutput {
                    message,
                    artifacts: Vec::new(),
                })
            })
        }
    }

    #[tokio::test]
    async fn dispatches_installed_plugins_by_capability() {
        let host = ChannelHost::start().await.unwrap();
        assert!(host.actions().any(|(plugin, available)| {
            available && plugin.kind() == PluginKind::ContentTransform && plugin.id == "text-affix"
        }));
        assert!(matches!(
            host.transform_options("text-affix", "title_prefix", &json!({}))
                .await,
            Err(HostError::PluginNotFound)
        ));
        assert!(matches!(
            host.validate_transform_settings("text-affix", &json!({}))
                .await,
            Err(HostError::PluginNotFound)
        ));
        let transformed = host
            .transform(
                "text-affix",
                json!({"title_prefix": "[Today] "}),
                Message {
                    title: "Check backup".into(),
                    ..Message::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(transformed.message.title, "[Today] Check backup");
        assert!(matches!(
            host.run_task("text-affix", json!({}), Value::Null).await,
            Err(HostError::PluginNotFound)
        ));
        #[cfg(feature = "certificate-expiration")]
        assert!(matches!(
            host.run_task("certificate-expiration", json!({"urls": ["http://example.invalid/"]}), Value::Null).await,
            Err(HostError::Send(error)) if error.code == "certificate_url"
        ));
        host.shutdown().await.unwrap();
    }
}
