use anser_core::MessageFormat;
use anser_plugin_api::{
    Capabilities, ChannelDirection, ChannelSpec, ConfigEditor, DeviceDiscovery, IngressRoute,
    ManifestError, PluginFeature, PluginManifest, PluginService, ReceiveProtocol, TaskInput,
};
use serde_json::{Value, json};

fn channel() -> PluginManifest {
    PluginManifest::new(
        "sample-1",
        "Sample",
        "1.2.0",
        PluginService::Channel(ChannelSpec {
            delivery: Some(Capabilities {
                formats: vec![MessageFormat::Text],
                ..Default::default()
            }),
            ..Default::default()
        }),
        json!({"type":"object", "properties": {
            "endpoint":{"type":"string"}, "token":{"type":"string","writeOnly":true},
            "model":{"type":"string"}
        }}),
    )
    .with_editor(ConfigEditor::new(&["endpoint", "model"]).credential("token", &["endpoint"]))
}

#[test]
fn strict_discovery_round_trip_and_client_projection() {
    let original = channel();
    let wire = json!(original);
    let manifest: PluginManifest = serde_json::from_value(wire.clone()).unwrap();
    manifest.validate().unwrap();
    assert_eq!(json!(manifest), wire);
    assert_eq!(
        manifest.features(),
        [PluginFeature::Send, PluginFeature::AccountEditor]
    );
    let client = manifest.client_schema();
    assert_eq!(client["x-anser-version"], "1.2.0");
    assert_eq!(client["x-anser-ui"]["account_editor"], wire["editor"]);
    assert_eq!(json!(manifest), wire);
    for (key, value) in [("kind", json!("unknown")), ("run", json!(true))] {
        let mut bad = wire.clone();
        bad["service"][key] = value;
        assert!(serde_json::from_value::<PluginManifest>(bad).is_err());
    }
}

#[test]
fn rejects_unstable_identity_and_unsupported_protocol() {
    for id in ["", "Example", "a--b", "../other", &"a".repeat(97)] {
        let mut m = channel();
        m.id = id.into();
        assert_eq!(m.validate(), Err(ManifestError::Identity));
    }
    for version in ["1.0", "1.01.0", "v1.2.0", "1.0.0-beta", "1.0.0+build"] {
        let mut m = channel();
        m.version = version.into();
        assert_eq!(m.validate(), Err(ManifestError::Identity));
    }
    let mut m = channel();
    m.protocol_version += 1;
    assert_eq!(m.validate(), Err(ManifestError::Protocol));
}

#[test]
fn editor_bindings_cannot_expose_or_retarget_credentials() {
    for editor in [
        ConfigEditor::new(&["token"]),
        ConfigEditor::new(&["model", "model"]),
        ConfigEditor::new(&[]).credential("model", &[]),
        ConfigEditor::new(&[]).credential("token", &["endpoint"]),
        ConfigEditor::new(&[]).credential("token", &["token"]),
        ConfigEditor::new(&[]).reset_on_change("token", &["model"]),
        ConfigEditor::new(&[])
            .credential("token", &[])
            .reset_on_change("token", &["token"]),
    ] {
        assert_eq!(
            channel().with_editor(editor).validate(),
            Err(ManifestError::Editor)
        );
    }
}

#[test]
fn schema_cannot_grant_permissions_or_supply_secrets() {
    for ui in [
        json!({"account_editor":{"fields":["token"]}}),
        json!({"persistent_settings":true}),
        json!({"widget":"lazycat_devices"}),
        json!({"help":{"en":[]}}),
        json!({"form_fields":["missing"]}),
        json!({"presets":[{"label":{"en":"preset"},"values":{"token":"example"}}]}),
    ] {
        let mut m = channel();
        m.config_schema["x-anser-ui"] = ui;
        assert_eq!(m.validate(), Err(ManifestError::Schema));
    }
    for field in [
        json!({"writeOnly":true,"default":"example"}),
        json!({"format":"password"}),
        json!({"x-anser-ui":{"dynamic_options":{"fields":["token"]}}}),
        json!({"x-anser-ui":{"visible_when":{"field":"token","equals":""}}}),
        json!({"x-anser-ui":{"links":[{"label":{"en":"help"},"url":"http://example.org"}]}}),
    ] {
        let mut m = channel();
        m.config_schema["properties"]["model"] = field;
        assert_eq!(m.validate(), Err(ManifestError::Schema));
    }
    let mut m = channel();
    m.config_schema = m.client_schema();
    assert_eq!(m.validate(), Err(ManifestError::Schema));
}

fn receive() -> ReceiveProtocol {
    ReceiveProtocol::new(
        &[IngressRoute {
            method: "POST",
            path: "/{topic}.send",
            description: "Send",
            example: "",
        }],
        &["title"],
        Some("token"),
    )
}

#[test]
fn directions_come_only_from_valid_service_declarations() {
    let mut m = channel();
    let mut spec = m.channel().unwrap().clone();
    spec.receive = Some(receive());
    m.service = PluginService::Channel(spec.clone());
    m.validate().unwrap();
    assert_eq!(spec.direction(), ChannelDirection::Bidirectional);
    spec.delivery = None;
    m.editor = None;
    m.service = PluginService::Channel(spec.clone());
    m.validate().unwrap();
    assert_eq!(spec.direction(), ChannelDirection::Ingress);
    assert_eq!(m.features(), [PluginFeature::Receive]);
    spec.receive = None;
    m.service = PluginService::Channel(spec);
    assert_eq!(m.validate(), Err(ManifestError::Service));

    let mut m = channel();
    let mut spec = m.channel().unwrap().clone();
    spec.proxy = true;
    m.service = PluginService::Channel(spec.clone());
    assert_eq!(m.validate(), Err(ManifestError::Service));
    m.config_schema["properties"]["proxy"] = json!({"type":"string","writeOnly":true});
    m.validate().unwrap();
    spec.devices = Some(DeviceDiscovery::Lazycat);
    m.service = PluginService::Channel(spec);
    assert_eq!(m.validate(), Err(ManifestError::Service));
}

#[test]
fn routes_and_message_headers_have_an_unambiguous_allowlist() {
    let check = |protocol| {
        let mut m = channel();
        m.service = PluginService::Channel(ChannelSpec {
            receive: Some(protocol),
            ..Default::default()
        });
        m.validate()
    };
    let mut r = receive();
    r.routes[0].path = "/".into();
    check(r.clone()).unwrap();
    r.routes.push(r.routes[0].clone());
    assert_eq!(check(r), Err(ManifestError::Receive));
    for (method, path) in [
        ("GET", "/"),
        ("POST", "relative"),
        ("POST", "/../x"),
        ("PUT", "/{}"),
        ("POST", "/{a}{b}"),
    ] {
        let mut r = receive();
        r.routes[0].method = method.into();
        r.routes[0].path = path.into();
        assert_eq!(check(r), Err(ManifestError::Receive));
    }
    for header in [
        "title",
        "token",
        "authorization",
        "x-anser-key",
        "x-forwarded-for",
        "cookie",
    ] {
        let mut r = receive();
        r.headers.push(header.into());
        assert_eq!(check(r), Err(ManifestError::Receive));
    }
}

#[test]
fn transform_choices_must_use_declared_settings_and_a_readable_target() {
    let mut m = channel();
    m.service = PluginService::ContentTransform {
        artifacts: true,
        options: [("model".into(), vec!["endpoint".into(), "token".into()])].into(),
    };
    m.validate().unwrap();
    assert_eq!(
        json!(m.features()),
        json!([
            "transform",
            "artifacts",
            "persistent_settings",
            "config_options"
        ])
    );
    let schema = m.client_schema();
    assert_eq!(
        schema["properties"]["model"]["x-anser-ui"]["dynamic_options"]["fields"],
        json!(["endpoint", "token"])
    );
    assert!(m.option_fields("token").is_none());
    for (target, dep) in [
        ("model", "model"),
        ("model", "unknown"),
        ("token", "endpoint"),
    ] {
        m.service = PluginService::ContentTransform {
            artifacts: false,
            options: [(target.into(), vec![dep.into()])].into(),
        };
        assert_eq!(m.validate(), Err(ManifestError::Service));
    }
    m.service = PluginService::Task {
        input: TaskInput::Json,
    };
    assert_eq!(m.validate(), Err(ManifestError::Service));
    m.editor = None;
    m.validate().unwrap();
    assert_eq!(m.features(), [PluginFeature::Run, PluginFeature::TaskInput]);
    assert_eq!(
        m.client_schema()["x-anser-ui"]["task_input"],
        Value::from("json")
    );
}
