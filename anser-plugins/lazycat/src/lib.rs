//! LazyCat application-to-device notifications.

#![cfg(unix)]

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anser_core::api::{LAZYCAT_DEVICE_LIMIT, LazycatDevice};
use anser_core::{ChannelAccount, Message, MessageFormat};
use anser_plugin_api::{
    Capabilities, ChannelService, ChannelSpec, DeviceDiscovery, Plugin, PluginManifest,
    PluginService, SendError, SendFuture, SendOutcome,
};
use futures_util::future::join_all;
use lzc_sdk::proto::common::{EndDevice, ListEndDeviceRequest};
use lzc_sdk::proto::localdevice::NotifyRequest;
use lzc_sdk::{ApiGateway, ClientCredentials, CredentialPaths, TokenProvider, with_real_uid};
use pulldown_cmark::{Event, Options, Parser, TagEnd};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{Mutex, OnceCell};
use tonic::transport::{Certificate, ClientTlsConfig, Endpoint, Identity};
use tonic::{Code, Request};
use url::Url;
use zeroize::Zeroizing;

const TITLE_LIMIT: u32 = 80;
const BODY_LIMIT: u32 = 240;
const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_CACHED_DEVICES: usize = 256;

#[derive(Default)]
pub struct Lazycat {
    runtime: OnceCell<Runtime>,
}

struct Runtime {
    gateway: ApiGateway,
    credentials: ClientCredentials,
    devices: Mutex<HashMap<String, Arc<TokenProvider>>>,
    device_tls: Option<ClientTlsConfig>,
}

struct Config {
    user_id: String,
    device_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigInput {
    user_id: String,
    device_id: Option<String>,
    device_ids: Option<Vec<String>>,
}

impl Config {
    fn parse(value: &Value) -> Result<Self, SendError> {
        if value.get("device_id").is_some() && value.get("device_ids").is_some() {
            return Err(invalid_config());
        }
        let input: ConfigInput =
            serde_json::from_value(value.clone()).map_err(|_| invalid_config())?;
        let device_ids = match (input.device_id, input.device_ids) {
            (Some(id), None) => vec![id],
            (None, Some(ids)) => ids,
            _ => return Err(invalid_config()),
        };
        if !valid_id(&input.user_id)
            || !(1..=LAZYCAT_DEVICE_LIMIT).contains(&device_ids.len())
            || !device_ids.iter().all(|id| valid_id(id))
            || device_ids
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != device_ids.len()
        {
            return Err(invalid_config());
        }
        Ok(Self {
            user_id: input.user_id,
            device_ids,
        })
    }
}

fn valid_id(id: &str) -> bool {
    (1..=256).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_graphic())
}

fn invalid_config() -> SendError {
    SendError::new(
        "lazycat_invalid_config",
        "provide a valid user_id and either device_id or 1 to 16 distinct device_ids",
        false,
    )
}

impl Plugin for Lazycat {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new(
            "lazycat",
            "懒猫微服通知",
            env!("CARGO_PKG_VERSION"),
            PluginService::Channel(ChannelSpec {
                delivery: Some(Capabilities {
                    formats: vec![MessageFormat::Text, MessageFormat::Markdown],
                    max_title_chars: Some(TITLE_LIMIT),
                    max_body_chars: Some(BODY_LIMIT),
                    attachments: false,
                    user_target: true,
                }),
                devices: Some(DeviceDiscovery::Lazycat),
                ..ChannelSpec::default()
            }),
            config_schema(),
        )
    }
}

fn config_schema() -> Value {
    let id = json!({"type": "string", "minLength": 1, "maxLength": 256, "pattern": "^[!-~]+$"});
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "x-anser-ui": {"label":{"en":"LazyCat Notifications","zh-CN":"懒猫微服通知"}},
        "properties": {
            "user_id": id,
            "device_id": id,
            "device_ids": {"type":"array", "items":id, "minItems":1, "maxItems":LAZYCAT_DEVICE_LIMIT, "uniqueItems":true}
        },
        "required": ["user_id"],
        "oneOf":[{"required":["device_id"]},{"required":["device_ids"]}],
        "additionalProperties": false
    })
}

impl ChannelService for Lazycat {
    fn validate_config(&self, config: &Value) -> Result<(), SendError> {
        Config::parse(config).map(|_| ())
    }

    fn send<'a>(&'a self, account: &'a ChannelAccount, message: &'a Message) -> SendFuture<'a> {
        Box::pin(async move {
            let config = Config::parse(&account.config)?;
            let request = notification(message)?;
            tokio::time::timeout(TIMEOUT, self.deliver(config, request))
                .await
                .map_err(|_| {
                    SendError::new("lazycat_timeout", "LazyCat delivery timed out", true)
                })??;
            // A successful Notify RPC means the device accepted the notification.
            Ok(SendOutcome::Delivered)
        })
    }
}

impl Lazycat {
    /// The caller supplies a platform UID authenticated by the application ingress.
    pub async fn devices(&self, user_id: &str) -> Result<Vec<LazycatDevice>, SendError> {
        if !valid_id(user_id) {
            return Err(invalid_config());
        }
        let registered = tokio::time::timeout(TIMEOUT, async {
            self.runtime().await?.registered_devices(user_id).await
        })
        .await
        .map_err(|_| {
            SendError::new("lazycat_timeout", "LazyCat device listing timed out", true)
        })??;
        let mut devices: Vec<_> = registered
            .into_iter()
            .filter(|device| valid_id(&device.unique_deivce_id))
            .map(|device| {
                let name = [&device.remark_name, &device.name, &device.model]
                    .into_iter()
                    .map(|label| limit(label, 128))
                    .find(|label| !label.is_empty())
                    .unwrap_or_else(|| device.unique_deivce_id.clone());
                LazycatDevice {
                    device_id: device.unique_deivce_id,
                    name,
                    online: device.is_online,
                }
            })
            .collect();
        devices.sort_by(|a, b| {
            b.online
                .cmp(&a.online)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.device_id.cmp(&b.device_id))
        });
        Ok(devices)
    }

    async fn runtime(&self) -> Result<&Runtime, SendError> {
        self.runtime
            .get_or_try_init(|| async {
                let paths = CredentialPaths::runtime();
                let legacy =
                    std::env::var_os("ANSER_LAZYCAT_LEGACY_TLS").is_some_and(|value| value == "1");
                let device_tls = if legacy {
                    None
                } else {
                    let ca = std::env::var_os("ANSER_LAZYCAT_DEVICE_CA")
                        .map(std::path::PathBuf::from)
                        .unwrap_or_else(|| paths.box_certificate.clone());
                    Some(verified_tls(&paths, &ca).await?)
                };
                let credentials = ClientCredentials::load(paths).await.map_err(sdk_error)?;
                // Some LazyCat runtimes supply an internal TCP gateway address.
                // The SDK selects the gateway transport independently of device TLS.
                let gateway = ApiGateway::connect_with(credentials.clone())
                    .await
                    .map_err(sdk_error)?;
                Ok(Runtime {
                    gateway,
                    credentials,
                    devices: Mutex::new(HashMap::new()),
                    device_tls,
                })
            })
            .await
    }

    async fn deliver(&self, config: Config, request: NotifyRequest) -> Result<(), SendError> {
        let runtime = self.runtime().await?;
        let devices = runtime.registered_devices(&config.user_id).await?;
        if let [id] = config.device_ids.as_slice() {
            return runtime
                .send_to_device(device_address(&devices, id)?, request)
                .await;
        }
        let results = join_all(config.device_ids.iter().map(|id| async {
            runtime
                .send_to_device(device_address(&devices, id)?, request.clone())
                .await
        }))
        .await;
        let mut failures = 0;
        let mut retryable = false;
        for error in results.into_iter().filter_map(Result::err) {
            failures += 1;
            retryable |= error.retryable;
        }
        if failures > 0 {
            return Err(SendError::new(
                "lazycat_group_delivery",
                &format!(
                    "LazyCat delivered to {} of {} devices",
                    config.device_ids.len() - failures,
                    config.device_ids.len()
                ),
                retryable,
            ));
        }
        Ok(())
    }
}

async fn notify(provider: &TokenProvider, request: NotifyRequest) -> Result<(), SendError> {
    // Fetch the token first so SDK authentication errors retain their status.
    provider.token().await.map_err(sdk_error)?;
    provider
        .notification()
        .notify(request)
        .await
        .map_err(|status| {
            if status.code() == Code::Unauthenticated {
                SendError::new(
                    "lazycat_auth_expired",
                    "device rejected the LazyCat authorization token",
                    false,
                )
            } else {
                grpc_error(status.code())
            }
        })?;
    Ok(())
}

impl Runtime {
    async fn registered_devices(&self, user_id: &str) -> Result<Vec<EndDevice>, SendError> {
        let mut request = Request::new(ListEndDeviceRequest {
            uid: user_id.to_owned(),
        });
        with_real_uid(&mut request, user_id).map_err(sdk_error)?;
        self.gateway
            .devices()
            .list_end_devices(request)
            .await
            .map(|reply| reply.into_inner().devices)
            .map_err(|status| grpc_error(status.code()))
    }

    async fn send_to_device(&self, address: &str, request: NotifyRequest) -> Result<(), SendError> {
        let provider = self.provider(address).await?;
        if let Err(error) = notify(&provider, request.clone()).await {
            if error.code != "lazycat_auth_expired" {
                return Err(error);
            }
            let mut devices = self.devices.lock().await;
            if devices
                .get(address)
                .is_some_and(|current| Arc::ptr_eq(current, &provider))
            {
                devices.remove(address);
            }
            drop(devices);
            // The rejected request did not send a notification.
            let provider = self.provider(address).await?;
            notify(&provider, request).await?;
        }
        Ok(())
    }

    async fn provider(&self, address: &str) -> Result<Arc<TokenProvider>, SendError> {
        if let Some(provider) = self.devices.lock().await.get(address).cloned() {
            return Ok(provider);
        }
        let provider = match &self.device_tls {
            Some(tls) => {
                let channel = verified_endpoint(address, tls.clone())?
                    .connect()
                    .await
                    .map_err(|_| {
                        SendError::new(
                            "lazycat_device_tls",
                            "could not establish verified TLS to the LazyCat device",
                            true,
                        )
                    })?;
                TokenProvider::new(channel, self.credentials.clone())
            }
            None => TokenProvider::connect(address, self.credentials.clone())
                .await
                .map_err(sdk_error)?,
        };
        let mut devices = self.devices.lock().await;
        if let Some(existing) = devices.get(address) {
            return Ok(existing.clone());
        }
        let provider = Arc::new(provider);
        if devices.len() < MAX_CACHED_DEVICES {
            devices.insert(address.to_owned(), provider.clone());
        }
        Ok(provider)
    }
}

async fn verified_tls(
    paths: &CredentialPaths,
    ca_path: &std::path::Path,
) -> Result<ClientTlsConfig, SendError> {
    let ca = tokio::fs::read(ca_path)
        .await
        .map_err(|_| credential_error())?;
    let cert = tokio::fs::read(&paths.application_certificate)
        .await
        .map_err(|_| credential_error())?;
    let key = Zeroizing::new(
        tokio::fs::read(&paths.application_private_key)
            .await
            .map_err(|_| credential_error())?,
    );
    Ok(ClientTlsConfig::new()
        .ca_certificate(Certificate::from_pem(ca))
        .identity(Identity::from_pem(cert, &*key)))
}

fn verified_endpoint(address: &str, tls: ClientTlsConfig) -> Result<Endpoint, SendError> {
    let invalid_address = || {
        SendError::new(
            "lazycat_device_address",
            "invalid LazyCat device API address",
            false,
        )
    };
    let url = Url::parse(address).map_err(|_| invalid_address())?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(invalid_address());
    }
    let host = url.host().ok_or_else(invalid_address)?;
    let port = url.port_or_known_default().ok_or_else(invalid_address)?;
    Endpoint::from_shared(format!("https://{host}:{port}"))
        .and_then(|endpoint| endpoint.tls_config(tls))
        .map_err(|_| invalid_address())
}

fn credential_error() -> SendError {
    SendError::new(
        "lazycat_runtime_config",
        "check LazyCat application credentials and runtime configuration",
        false,
    )
}

fn device_address<'a>(devices: &'a [EndDevice], id: &str) -> Result<&'a str, SendError> {
    let device = devices
        .iter()
        .find(|device| device.unique_deivce_id == id)
        .ok_or_else(|| {
            SendError::new(
                "lazycat_device_not_found",
                "device is not registered for the user",
                false,
            )
        })?;
    let address = device.device_api_url.trim();
    if !device.is_online || address.is_empty() {
        return Err(SendError::new(
            "lazycat_device_unavailable",
            "device is offline or its API is unavailable",
            true,
        ));
    }
    Ok(address)
}

fn notification(message: &Message) -> Result<NotifyRequest, SendError> {
    let text = match message.format {
        MessageFormat::Text => Cow::Borrowed(message.body.as_str()),
        MessageFormat::Markdown => {
            let mut text = String::new();
            for event in Parser::new_ext(&message.body, Options::empty()) {
                match event {
                    Event::Text(part) | Event::Code(part) => text.push_str(&part),
                    Event::SoftBreak
                    | Event::HardBreak
                    | Event::End(TagEnd::Paragraph | TagEnd::Item | TagEnd::Heading(_)) => {
                        text.push('\n')
                    }
                    _ => {}
                }
                if text.len() >= BODY_LIMIT as usize * 4 {
                    break;
                }
            }
            Cow::Owned(text)
        }
        MessageFormat::Html => {
            return Err(SendError::new(
                "lazycat_unsupported_format",
                "use text or Markdown",
                false,
            ));
        }
    };
    let title = limit(&message.title, TITLE_LIMIT);
    let title = if title.is_empty() {
        limit(
            text.trim_start().lines().next().unwrap_or_default(),
            TITLE_LIMIT,
        )
    } else {
        title
    };
    if title.is_empty() {
        return Err(SendError::new(
            "lazycat_invalid_message",
            "notification needs a title or a line of readable text",
            false,
        ));
    }
    Ok(NotifyRequest {
        title,
        body: limit(&text, BODY_LIMIT),
        deeplink_url: None,
    })
}

fn limit(value: &str, max_chars: u32) -> String {
    let mut text = String::new();
    let mut pending_space = false;
    let mut count = 0;
    for ch in value.chars() {
        if ch.is_whitespace() {
            pending_space = !text.is_empty();
        } else if !ch.is_control() {
            if pending_space {
                text.push(' ');
                count += 1;
                pending_space = false;
            }
            text.push(ch);
            count += 1;
            if count > max_chars {
                // Include an ellipsis within the provider's character limit.
                return text
                    .chars()
                    .take(max_chars as usize - 1)
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
                    + "…";
            }
        }
    }
    text
}

fn sdk_error(error: lzc_sdk::Error) -> SendError {
    match error {
        lzc_sdk::Error::GrpcStatus(status) => grpc_error(status.code()),
        lzc_sdk::Error::Transport(_) => {
            SendError::new("lazycat_transport", "could not connect to LazyCat", true)
        }
        _ => credential_error(),
    }
}

fn grpc_error(code: Code) -> SendError {
    let (code, message, retryable) = match code {
        Code::Unauthenticated | Code::PermissionDenied => (
            "lazycat_auth",
            "LazyCat rejected the application identity or permissions",
            false,
        ),
        Code::InvalidArgument | Code::NotFound | Code::Unimplemented => (
            "lazycat_rejected",
            "LazyCat rejected the target or notification",
            false,
        ),
        Code::ResourceExhausted => ("lazycat_rate_limited", "LazyCat rate limit reached", true),
        Code::Cancelled
        | Code::Unavailable
        | Code::DeadlineExceeded
        | Code::Aborted
        | Code::Unknown
        | Code::Internal => (
            "lazycat_unavailable",
            "LazyCat temporarily failed to process the request",
            true,
        ),
        _ => ("lazycat_rejected", "LazyCat rejected the request", false),
    };
    SendError::new(code, message, retryable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_target_without_allowing_custom_urls() {
        let channel = Lazycat::default();
        assert!(
            channel
                .validate_config(&json!({"user_id": "alice", "device_id": "device-1"}))
                .is_ok()
        );
        assert!(channel.validate_config(&json!({"user_id": "alice", "device_id": "device-1", "url": "http://example.invalid"})).is_err());
        assert!(
            channel
                .validate_config(&json!({"user_id": "alice\n", "device_id": "device-1"}))
                .is_err()
        );
    }

    #[test]
    fn validates_distinct_device_groups_and_accepts_legacy_targets() {
        let sample = json!({"user_id":"alice", "device_ids":["phone","laptop"]});
        assert_eq!(
            Config::parse(&sample).unwrap().device_ids,
            ["phone", "laptop"]
        );
        for ids in [
            json!([]),
            json!(["phone", "phone"]),
            json!([""]),
            json!(vec!["phone"; 17]),
        ] {
            let bad = json!({"user_id":"alice", "device_ids":ids});
            assert!(Config::parse(&bad).is_err());
        }
        let mixed = json!({"user_id":"alice","device_id":"old","device_ids":["new"]});
        assert!(Config::parse(&mixed).is_err());
    }

    #[test]
    fn picks_only_the_configured_online_device() {
        let devices = [
            EndDevice {
                unique_deivce_id: "offline".into(),
                ..Default::default()
            },
            EndDevice {
                unique_deivce_id: "active".into(),
                is_online: true,
                device_api_url: "https://device.invalid".into(),
                ..Default::default()
            },
        ];
        assert_eq!(
            device_address(&devices, "active").unwrap(),
            "https://device.invalid"
        );
        assert!(!device_address(&devices, "missing").unwrap_err().retryable);
        assert!(device_address(&devices, "offline").unwrap_err().retryable);
    }

    #[test]
    fn renders_markdown_and_limits_unicode() {
        let result = notification(&Message {
            title: "雁".repeat(81),
            format: MessageFormat::Markdown,
            body: "**hello**\n\n[world](https://example.invalid)".into(),
            ..Message::default()
        })
        .unwrap();
        assert_eq!(result.title.chars().count(), 80);
        assert!(result.title.ends_with('…'));
        assert_eq!(result.body, "hello world");
    }

    #[test]
    fn classifies_provider_failures_without_echoing_provider_text() {
        let error = sdk_error(lzc_sdk::Error::GrpcStatus(
            tonic::Status::permission_denied("secret fixture"),
        ));
        assert!(!error.retryable);
        assert!(!error.to_string().contains("secret fixture"));
        assert!(grpc_error(Code::ResourceExhausted).retryable);
        assert!(grpc_error(Code::Unavailable).retryable);
    }
}

#[cfg(test)]
mod transport_test;
