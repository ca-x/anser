// A single table generates both the Rutis adapters and the compiled registry.
macro_rules! channels {
    ($( $(#[$attr:meta])* $module:ident, $feature:literal $(, $name:literal, $plugin:ty $(, $devices:ident)?)?; )*) => {
        $($(channels!(@adapter $module, $feature, $name, $plugin $(, $devices)?);)?)*

        pub(super) const CHANNELS: &[(&str, super::lifecycle::Factory)] = &[
            $($(#[$attr])* #[cfg(feature = $feature)]
                ($feature, |root| root.plugin($module::Plugin)),)*
        ];
    };
    (@adapter $module:ident, $feature:literal, $name:literal, $plugin:ty $(, $devices:ident)?) => {
        #[cfg(feature = $feature)]
        mod $module {
            use anser_core::{ChannelAccount, Message};
            use anser_plugin_api::{Plugin as _, PluginManifest, ChannelService, SendError, SendOutcome};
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

            #[rutis::service(name = $name)]
            impl Service {
                $(
                    pub async fn $devices(&self) -> Result<Vec<String>, SendError> {
                        self.0.$devices().await
                    }
                )?

                pub fn manifest(&self) -> PluginManifest {
                    self.0.manifest()
                }

                pub fn decode_ingress(
                    &self,
                    method: String,
                    path: String,
                    headers: std::collections::BTreeMap<String, String>,
                    body: Vec<u8>,
                ) -> Result<anser_plugin_api::IngressMessage, SendError> {
                    self.0
                        .decode_ingress(anser_plugin_api::IngressRequest {
                            method: &method,
                            path: &path,
                            headers: &headers,
                            body: &body,
                        })
                        .map_err(|error| SendError::new("invalid_receive_request", error, false))
                }
                pub fn ingress_response(
                    &self,
                    message: anser_plugin_api::IngressMessage,
                    receipt: anser_core::api::Receipt,
                ) -> Value {
                    self.0.ingress_response(&message, &receipt)
                }
                pub fn validate_config(&self, config: Value) -> Result<(), SendError> {
                    self.0.validate_config(&config)
                }

                pub async fn send(
                    &self,
                    account: ChannelAccount,
                    message: Message,
                ) -> Result<SendOutcome, SendError> {
                    self.0.send(&account, &message).await
                }
            }
        }
    };
}

#[cfg(all(unix, feature = "lazycat"))]
use super::lazycat;

channels! {
    bark, "bark", "anser.channel.bark", anser_plugin_bark::Bark;
    blink1, "blink1", "anser.channel.blink1", anser_plugin_blink1::Blink1Control, devices;
    chanify, "chanify", "anser.channel.chanify", anser_plugin_chanify::Chanify;
    dingtalk, "dingtalk", "anser.channel.dingtalk", anser_plugin_dingtalk::Dingtalk;
    discord, "discord", "anser.channel.discord", anser_plugin_discord::Discord;
    email, "email", "anser.channel.email", anser_plugin_email::Email;
    feishu, "feishu", "anser.channel.feishu", anser_plugin_feishu::Feishu;
    gotify, "gotify", "anser.channel.gotify", anser_plugin_gotify::Gotify;
    ifttt, "ifttt", "anser.channel.ifttt", anser_plugin_ifttt::Ifttt;
    #[cfg(unix)] lazycat, "lazycat";
    ntfy, "ntfy", "anser.channel.ntfy", anser_plugin_ntfy::Ntfy;
    qqbot, "qqbot", "anser.channel.qqbot", anser_plugin_qqbot::Qqbot;
    serverchan, "serverchan", "anser.channel.serverchan", anser_plugin_serverchan::Serverchan;
    slack, "slack", "anser.channel.slack", anser_plugin_slack::Slack;
    telegram, "telegram", "anser.channel.telegram", anser_plugin_telegram::Telegram;
    wechat_mp, "wechat-mp", "anser.channel.wechat-mp", anser_plugin_wechat_mp::WechatMp;
    wecom, "wecom", "anser.channel.wecom", anser_plugin_wecom::Wecom;
}
