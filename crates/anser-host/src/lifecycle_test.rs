use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anser_core::MessageFormat;
use serde_json::json;
use tokio::sync::Notify;

use super::*;

#[derive(Default)]
struct Gate {
    entered: Notify,
    release: Notify,
    mounts: AtomicUsize,
    invalid: bool,
}

struct FixturePlugin;

impl rutis::Plugin for FixturePlugin {
    type Deps = Arc<Gate>;

    async fn apply(&self, ctx: &Ctx, gate: Arc<Gate>) -> rutis::Result {
        gate.mounts.fetch_add(1, Ordering::Relaxed);
        ctx.provide(Fixture(gate))?;
        Ok(())
    }
}

struct Fixture(Arc<Gate>);

#[rutis::service(name = "anser.channel.fixture")]
impl Fixture {
    pub fn manifest(&self) -> PluginManifest {
        let mut manifest = PluginManifest::new(
            "fixture",
            "Fixture",
            "1.0.0",
            anser_plugin_api::PluginService::Channel(ChannelSpec {
                delivery: Some(anser_plugin_api::Capabilities {
                    formats: vec![MessageFormat::Text],
                    ..Default::default()
                }),
                ..Default::default()
            }),
            json!({"type":"object","properties":{}}),
        );
        if self.0.invalid {
            manifest.protocol_version = 1;
        }
        manifest
    }

    pub async fn send(
        &self,
        _account: ChannelAccount,
        _message: Message,
    ) -> Result<SendOutcome, SendError> {
        self.0.entered.notify_one();
        self.0.release.notified().await;
        Ok(SendOutcome::Delivered)
    }
}

fn account() -> ChannelAccount {
    ChannelAccount { config: json!({}) }
}

#[tokio::test]
async fn suspend_drains_started_calls_then_resume_and_reload_restore_the_service() {
    let root = Ctx::root().unwrap();
    root.provide(Gate::default()).unwrap();
    let gate = root.get::<Gate>().unwrap();
    let host = Arc::new(
        ChannelHost::start_with(root, &[("fixture", |root| root.plugin(FixturePlugin))])
            .await
            .unwrap(),
    );
    assert!(host.available("fixture"));

    let sending = tokio::spawn({
        let host = host.clone();
        async move {
            host.test_send("fixture", account(), Message::default())
                .await
        }
    });
    tokio::time::timeout(Duration::from_secs(2), gate.entered.notified())
        .await
        .unwrap();

    let suspending = tokio::spawn({
        let host = host.clone();
        async move { host.set_channel("fixture", false).await }
    });
    tokio::time::timeout(Duration::from_secs(2), async {
        while host.available("fixture") {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!suspending.is_finished());
    assert!(matches!(
        host.test_send("fixture", account(), Message::default())
            .await,
        Err(HostError::Unavailable)
    ));

    gate.release.notify_one();
    assert_eq!(sending.await.unwrap().unwrap(), SendOutcome::Delivered);
    suspending.await.unwrap().unwrap();
    assert_eq!(host.ids(), ["fixture"]);
    assert!(!host.available("fixture"));
    assert_eq!(
        host.channel_manifest("fixture").unwrap().display_name,
        "Fixture"
    );
    assert!(matches!(
        host.reload_channel("fixture").await,
        Err(HostError::Unavailable)
    ));

    host.set_channel("fixture", true).await.unwrap();
    assert!(host.available("fixture"));
    host.reload_channel("fixture").await.unwrap();
    assert!(host.available("fixture"));
    assert!(!host.available("missing"));
    assert_eq!(gate.mounts.load(Ordering::Relaxed), 3);
    let host = Arc::into_inner(host).expect("fixture tasks returned");
    host.shutdown().await.unwrap();
}

#[tokio::test]
async fn rejects_obsolete_and_duplicate_services_before_admission() {
    let root = Ctx::root().unwrap();
    root.provide(Gate {
        invalid: true,
        ..Default::default()
    })
    .unwrap();
    let factory: Factory = |root| root.plugin(FixturePlugin);
    assert!(matches!(
        ChannelHost::start_with(root, &[("fixture", factory)]).await,
        Err(HostError::Manifest(
            _,
            anser_plugin_api::ManifestError::Protocol
        ))
    ));
    let root = Ctx::root().unwrap();
    root.provide(Gate::default()).unwrap();
    assert!(matches!(
        ChannelHost::start_with(root, &[("fixture", factory); 2]).await,
        Err(HostError::Registration(_))
    ));
}

#[tokio::test]
async fn service_cannot_claim_a_different_registration() {
    let root = Ctx::root().unwrap();
    root.provide(Gate::default()).unwrap();
    let host = ChannelHost::start_with(root, &[("fixture", |ctx| ctx.plugin(FixturePlugin))])
        .await
        .unwrap();
    for (kind, id) in [
        (PluginKind::Task, "fixture"),
        (PluginKind::Channel, "other"),
    ] {
        assert!(matches!(
            load_manifest(&host.root, "anser.channel.fixture", kind, id).await,
            Err(HostError::Registration(_))
        ));
    }
    host.shutdown().await.unwrap();
}
