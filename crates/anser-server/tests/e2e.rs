use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use reqwest::{Client, Method, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const BOOTSTRAP_USER: &str = "admin";
const BOOTSTRAP_PASSWORD: &str = "fixture-admin-passphrase";
const BOOTSTRAP_KEY: &str = "fixture-bootstrap-key-only-for-server-e2e-tests";
const ACCOUNT_PASSWORD: &str = "fixture-user-passphrase";
const TOPIC_PASSWORD: &str = "fixture-topic-passphrase";

struct Server {
    child: Child,
    address: SocketAddr,
    stderr_reader: Option<thread::JoinHandle<()>>,
    client: Client,
}

impl Server {
    fn start(database: &Path) -> Self {
        Self::with_outbound_hosts(database, "")
    }

    fn with_outbound_hosts(database: &Path, outbound_hosts: &str) -> Self {
        Self::with_environment(database, outbound_hosts, &[])
    }

    fn with_environment(database: &Path, outbound_hosts: &str, extra: &[(&str, &str)]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_anser"))
            .args(["serve", "--bind", "127.0.0.1:0", "--workers", "1"])
            .arg("--database")
            .arg(database)
            .env_clear()
            .env("ANSER_BOOTSTRAP_USERNAME", BOOTSTRAP_USER)
            .env("ANSER_BOOTSTRAP_PASSWORD", BOOTSTRAP_PASSWORD)
            .env("ANSER_BOOTSTRAP_API_KEY", BOOTSTRAP_KEY)
            .env("ANSER_ALLOW_PRIVATE_NETWORK", "1")
            .env("ANSER_OUTBOUND_ALLOW_HOSTS", outbound_hosts)
            .envs(extra.iter().copied())
            .env("RUST_LOG", "warn")
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start the Anser test process");

        let mut stderr = BufReader::new(child.stderr.take().expect("pipe Anser stderr"));
        let (ready, started) = mpsc::sync_channel(1);
        let reader = thread::spawn(move || {
            let mut line = String::new();
            let mut diagnostic = String::new();
            loop {
                line.clear();
                match stderr.read_line(&mut line) {
                    Ok(0) | Err(_) => {
                        let _ = ready.send(Err(diagnostic));
                        return;
                    }
                    Ok(_) => {}
                }
                if let Some(address) = line.trim().strip_prefix("Anser listening on ") {
                    let address = address.parse().map_err(|_| line.trim().to_owned());
                    let _ = ready.send(address);
                    // Keep draining so a full pipe cannot block the server.
                    let _ = std::io::copy(&mut stderr, &mut std::io::sink());
                    return;
                }
                if diagnostic.len() < 16_384 {
                    diagnostic.push_str(&line);
                }
            }
        });

        let mut server = Self {
            child,
            address: SocketAddr::from(([127, 0, 0, 1], 0)),
            stderr_reader: Some(reader),
            client: Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(3))
                .build()
                .expect("build loopback HTTP client"),
        };
        server.address = started
            .recv_timeout(Duration::from_secs(30))
            .expect("Anser did not print its listening address")
            .unwrap_or_else(|diagnostic| panic!("Anser failed to start: {diagnostic}"));
        server
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    fn request(&self, method: Method, path: &str, token: Option<&str>) -> RequestBuilder {
        let request = self.client.request(method, self.url(path));
        if let Some(token) = token {
            request.bearer_auth(token)
        } else {
            request
        }
    }

    async fn json<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Value,
        expected: StatusCode,
    ) -> T {
        let response = self
            .request(method, path, token)
            .json(&body)
            .send()
            .await
            .expect("submit JSON request");
        checked_json(response, expected).await
    }

    async fn get<T: DeserializeOwned>(&self, path: &str, token: Option<&str>) -> T {
        let response = self
            .request(Method::GET, path, token)
            .send()
            .await
            .expect("submit GET request");
        checked_json(response, StatusCode::OK).await
    }

    async fn login(&self, user: &str, password: &str) -> String {
        let session: Value = self
            .json(
                Method::POST,
                "/v1/auth/login",
                None,
                json!({"username":user, "password":password}),
                StatusCode::OK,
            )
            .await;
        assert_eq!(session["user"]["username"], user);
        json_string(&session, "token").to_owned()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.stderr_reader.take() {
            let _ = reader.join();
        }
    }
}

async fn checked_json<T: DeserializeOwned>(response: Response, expected: StatusCode) -> T {
    let status = response.status();
    let body = response.bytes().await.expect("read HTTP response");
    assert_eq!(
        status,
        expected,
        "HTTP response: {}",
        String::from_utf8_lossy(&body)
    );
    serde_json::from_slice(&body).expect("parse JSON response")
}

fn json_string<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("missing string field {key}"))
}

#[tokio::test]
#[cfg(feature = "email")]
async fn smtp_editor_returns_safe_fields_and_preserves_only_credentials_for_the_same_connection() {
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("smtp.sqlite3"));
    let admin = Some(BOOTSTRAP_KEY);
    let account: Value = server
        .json(
            Method::POST, "/v1/accounts", admin,
            json!({"name":"Mail","channel":"email","config":{
                "host":"smtp.example.org","username":"sender@example.org","password":"smtp-fixture-secret",
                "from":"sender@example.org","to":["reader@example.org"]
            }}),
            StatusCode::CREATED,
        )
        .await;
    let path = format!("/v1/accounts/{}", json_string(&account, "id"));
    let settings = format!("{path}/config");
    let unavailable = server
        .request(Method::GET, &settings, None)
        .send()
        .await
        .unwrap();
    assert_eq!(unavailable.status(), StatusCode::UNAUTHORIZED);
    let response = server
        .request(Method::GET, &settings, admin)
        .send()
        .await
        .unwrap();
    assert_eq!(response.headers()["cache-control"], "no-store");
    let original: Value = checked_json(response, StatusCode::OK).await;
    assert!(!original.to_string().contains("smtp-fixture-secret"));
    assert_eq!(original["saved_credentials"], json!(["password"]));
    let mut config = original["config"].clone();
    assert_eq!(config["host"], "smtp.example.org");
    config["from_name"] = json!("雁字提醒");
    config["email_style"] = json!("plain");
    let revision = json_string(&original, "revision");
    let _: Value = server
        .json(
            Method::PUT,
            &path,
            admin,
            json!({"config":config,"config_revision":revision}),
            StatusCode::OK,
        )
        .await;
    let updated: Value = server.get(&settings, admin).await;
    assert_eq!(updated["config"], config);
    assert_eq!(updated["saved_credentials"], json!(["password"]));
    let _: Value = server
        .json(
            Method::PUT,
            &path,
            admin,
            json!({"config":config,"config_revision":revision}),
            StatusCode::CONFLICT,
        )
        .await;
    config["host"] = json!("smtp.other.example.org");
    let rejected = server
        .request(Method::PUT, &path, admin)
        .json(&json!({
            "config":config,"config_revision":updated["revision"]
        }))
        .send()
        .await
        .unwrap();
    assert!(rejected.status().is_client_error());
    assert_eq!(server.get::<Value>(&settings, admin).await, updated);
    config["password"] = json!("new-fixture-password");
    let _: Value = server
        .json(
            Method::PUT,
            &path,
            admin,
            json!({
                "config":config,"config_revision":updated["revision"]
            }),
            StatusCode::OK,
        )
        .await;
    let changed: Value = server.get(&settings, admin).await;
    assert_eq!(changed["config"]["host"], "smtp.other.example.org");
    assert_eq!(changed["saved_credentials"], json!(["password"]));
    assert!(!changed.to_string().contains("new-fixture-password"));
}

#[tokio::test]
#[cfg(feature = "serverchan")]
async fn serverchan_editor_only_requests_sendkey_and_accepts_switching_editions() {
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("serverchan.sqlite3"));
    let admin = Some(BOOTSTRAP_KEY);
    let channel: Value = server.get("/v1/channels/serverchan", admin).await;
    let schema = &channel["config_schema"];
    assert_eq!(schema["x-anser-ui"]["form_fields"], json!(["sendkey"]));
    let links = schema["properties"]["sendkey"]["x-anser-ui"]["links"]
        .as_array()
        .unwrap();
    assert_eq!(links[0]["url"], "https://sct.ftqq.com/sendkey");
    assert_eq!(links[1]["url"], "https://sc3.ft07.com/sendkey");
    let account: Value = server
        .json(
            Method::POST,
            "/v1/accounts",
            admin,
            json!({"name":"ServerChan","channel":"serverchan","config":{
                "sendkey":"SCT_Fixture","version":"turbo","channel":"9","short":"Keep this"
            }}),
            StatusCode::CREATED,
        )
        .await;
    let path = format!("/v1/accounts/{}", json_string(&account, "id"));
    let settings = format!("{path}/config");
    let edit: Value = server.get(&settings, admin).await;
    assert_eq!(edit["config"], json!({}));
    assert_eq!(edit["saved_credentials"], json!(["sendkey"]));
    let _: Value = server
        .json(
            Method::PUT,
            &path,
            admin,
            json!({"config":{"sendkey":"sctp123tFixture"},"config_revision":edit["revision"]}),
            StatusCode::OK,
        )
        .await;
}

#[tokio::test]
async fn draft_proxy_test_requires_admin_and_never_creates_a_profile() {
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("proxy-draft.sqlite3"));
    let path = "/v1/proxies/test";
    let admin = Some(BOOTSTRAP_KEY);
    let draft =
        json!({"proxy_url":"http://proxy.example.org:3128","url":"http://example.org/trace"});
    let _: Value = server
        .json(
            Method::POST,
            path,
            None,
            draft.clone(),
            StatusCode::UNAUTHORIZED,
        )
        .await;
    let _: Value = server
        .json(Method::POST, path, admin, draft, StatusCode::BAD_REQUEST)
        .await;
    let _: Value = server
        .json(
            Method::POST,
            path,
            admin,
            json!({
                "proxy_url":"http://proxy.example.org:3128","username":"only-one-field"
            }),
            StatusCode::BAD_REQUEST,
        )
        .await;
    let saved: Value = server.get("/v1/proxies", admin).await;
    assert_eq!(saved["items"], json!([]));
}

#[tokio::test]
async fn compiled_plugins_declare_safe_account_forms_and_own_their_capability_schema() {
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("catalog.sqlite3"));
    let catalog: Value = server.get("/v1/plugins", Some(BOOTSTRAP_KEY)).await;
    let channels: Value = server.get("/v1/channels", Some(BOOTSTRAP_KEY)).await;
    let channels = channels["items"].as_array().unwrap();
    let installed = catalog["items"].as_array().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_anser"))
        .arg("plugin-manifests")
        .output()
        .unwrap();
    assert!(output.status.success());
    let manifests: Vec<anser_plugin_api::PluginManifest> =
        serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(manifests.len(), installed.len());
    if cfg!(feature = "default") {
        assert_eq!(channels.len(), if cfg!(unix) { 17 } else { 16 });
        assert_eq!(installed.len(), channels.len() + 5);
    }
    for (plugin, manifest) in installed.iter().zip(manifests) {
        let id = json_string(plugin, "id");
        manifest.validate().unwrap();
        assert_eq!(manifest.id, id);
        assert_eq!(plugin["kind"], manifest.kind().as_str());
        assert_eq!(plugin["version"], manifest.version);
        assert_eq!(plugin["protocol_version"], 2, "{id}");
        assert_eq!(plugin["features"], json!(manifest.features()), "{id}");
        assert_eq!(plugin["config_schema"], manifest.client_schema(), "{id}");
        assert!(plugin.get("service").is_none() && plugin.get("editor").is_none());
        assert!(manifest.config_schema.get("x-anser-version").is_none());
        assert!(
            manifest.config_schema["x-anser-ui"]
                .get("account_editor")
                .is_none()
        );
        let version = json_string(plugin, "version");
        assert!(semver::Version::parse(version).is_ok(), "{id}");
        let schema = &plugin["config_schema"];
        assert_eq!(schema["type"], "object", "{id}");
        let props = schema["properties"].as_object().unwrap();
        if plugin["kind"] != "channel" {
            assert!(schema["x-anser-ui"]["label"]["en"].is_string(), "{id}");
            assert!(schema["x-anser-ui"]["label"]["zh-CN"].is_string(), "{id}");
            continue;
        }
        let channel = channels.iter().find(|channel| channel["id"] == id).unwrap();
        for key in [
            "version",
            "protocol_version",
            "features",
            "capabilities",
            "direction",
            "ingress_routes",
            "config_schema",
        ] {
            assert_eq!(channel[key], plugin[key], "{id}: {key}");
        }
        assert_eq!(schema["x-anser-version"], version);
        let features = plugin["features"].as_array().unwrap();
        assert!(features.contains(&json!("send")));
        assert_eq!(
            features.contains(&json!("receive")),
            matches!(id, "bark" | "chanify" | "serverchan" | "ntfy")
        );
        assert_eq!(
            features.contains(&json!("proxy")),
            props.contains_key("proxy")
        );
        assert_eq!(features.contains(&json!("account_editor")), id != "lazycat");
        if schema["x-anser-ui"]["widget"] == "lazycat_devices" {
            assert_eq!(id, "lazycat");
            continue;
        }
        assert!(schema["x-anser-ui"]["label"]["en"].is_string(), "{id}");
        assert!(schema["x-anser-ui"]["label"]["zh-CN"].is_string(), "{id}");
        let editor = &schema["x-anser-ui"]["account_editor"];
        let safe_fields = editor["fields"]
            .as_array()
            .unwrap_or_else(|| panic!("{id}"));
        let credentials = editor["credentials"]
            .as_object()
            .unwrap_or_else(|| panic!("{id}"));
        for field in safe_fields {
            let name = field.as_str().unwrap();
            assert_ne!(name, "proxy", "{id}");
            assert!(props.contains_key(name), "{id}: {name}");
            assert_ne!(props[name]["writeOnly"], true, "{id}: {name}");
        }
        for (name, bindings) in credentials {
            assert_eq!(props[name]["writeOnly"], true, "{id}: {name}");
            for binding in bindings.as_array().unwrap() {
                assert!(
                    props.contains_key(binding.as_str().unwrap()),
                    "{id}: {name}"
                );
            }
        }
        if let Some(proxy) = props.get("proxy") {
            assert_eq!(proxy["writeOnly"], true, "{id}");
        }
    }
}

#[tokio::test]
async fn topic_plugin_catalog_persists_approved_listings_and_respects_membership() {
    const MARKET: &str = "/v1/topics/plugin-news/plugin-listings";
    const TOPIC: &str = "/v1/topics/plugin-news";
    let temp = tempfile::tempdir().unwrap();
    let database = temp.path().join("anser.sqlite3");
    let server = Server::start(&database);
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let created: Value = server
        .json(
            Method::POST,
            "/v1/topics",
            Some(&admin),
            json!({"name":"plugin-news","password":TOPIC_PASSWORD}),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(created["protected"], true);
    let manifest = json!({
        "id":"org.example.certificate-check",
        "kind":"task",
        "version":"1.2.3",
        "name":"Certificate check",
        "description":"Warns before a certificate expires.",
        "source_url":"https://example.com/plugin/releases/1.2.3",
        "sha256":"A".repeat(64)
    });
    let mut invalid = manifest.clone();
    invalid["source_url"] = json!("https://alice:password@example.com/plugin");
    let error: Value = server
        .json(
            Method::POST,
            MARKET,
            Some(&admin),
            invalid,
            StatusCode::BAD_REQUEST,
        )
        .await;
    assert_eq!(error["code"], "invalid_request");
    let mut invalid_version = manifest.clone();
    invalid_version["version"] = json!("1.2");
    let _: Value = server
        .json(
            Method::POST,
            MARKET,
            Some(&admin),
            invalid_version,
            StatusCode::BAD_REQUEST,
        )
        .await;
    let publish = || {
        server
            .request(Method::POST, MARKET, Some(&admin))
            .header("Idempotency-Key", "certificate-check-1.2.3")
            .json(&manifest)
    };
    let first: Value = checked_json(publish().send().await.unwrap(), StatusCode::ACCEPTED).await;
    let duplicate: Value =
        checked_json(publish().send().await.unwrap(), StatusCode::ACCEPTED).await;
    assert_eq!(first, duplicate);
    assert_eq!(first["status"], "success");
    let listing_id = json_string(&first, "message_id");
    let page: Value = server.get(MARKET, Some(&admin)).await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["message_id"], listing_id);
    assert_eq!(page["items"][0]["manifest"]["sha256"], "a".repeat(64));

    let _: Value = server
        .json(
            Method::POST,
            "/v1/users",
            Some(&admin),
            json!({"username":"alice","password":ACCOUNT_PASSWORD}),
            StatusCode::CREATED,
        )
        .await;
    let alice = server.login("alice", ACCOUNT_PASSWORD).await;
    let forbidden = server
        .request(Method::GET, MARKET, Some(&alice))
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
    let rejected: Value = server
        .json(
            Method::POST,
            MARKET,
            Some(&alice),
            manifest.clone(),
            StatusCode::FORBIDDEN,
        )
        .await;
    assert_eq!(rejected["code"], "forbidden");
    let subscription: Value = server
        .json(
            Method::POST,
            &format!("{TOPIC}/subscriptions"),
            Some(&alice),
            json!({"subscriber_ref":"alice","filter":["plugin-listing"],"password":TOPIC_PASSWORD}),
            StatusCode::CREATED,
        )
        .await;
    assert!(subscription["id"].is_string());
    let mut second = manifest.clone();
    second["id"] = json!("org.example.channel");
    second["kind"] = json!("channel");
    let _: Value = server
        .json(
            Method::POST,
            MARKET,
            Some(&admin),
            second,
            StatusCode::ACCEPTED,
        )
        .await;
    let forged: Value = server
        .json(
            Method::POST,
            &format!("{TOPIC}/publish"),
            Some(&alice),
            json!({"title":"Ordinary notification","tags":["plugin-listing"],"extras":{"plugin_listing":manifest}}),
            StatusCode::ACCEPTED,
        )
        .await;
    let inbox: Value = server.get("/v1/inbox", Some(&alice)).await;
    assert!(inbox["items"].as_array().unwrap().iter().any(|item| {
        item["title"] == "Certificate check 1.2.3"
            && item["body"]
                .as_str()
                .unwrap()
                .contains("https://example.com/plugin/releases/1.2.3")
    }));
    let page: Value = server.get(&format!("{MARKET}?limit=1"), Some(&alice)).await;
    let cursor = json_string(&page, "next_cursor");
    let tail: Value = server
        .get(&format!("{MARKET}?cursor={cursor}"), Some(&alice))
        .await;
    assert_eq!(tail["items"].as_array().unwrap().len(), 1);
    for listing in [&page["items"][0], &tail["items"][0]] {
        assert_ne!(listing["message_id"], forged["message_id"]);
    }
    drop(server);

    let server = Server::start(&database);
    let task: Value = server
        .get(&format!("{MARKET}?kind=task"), Some(&alice))
        .await;
    assert_eq!(task["items"].as_array().unwrap().len(), 1);
    assert_eq!(task["items"][0]["message_id"], listing_id);
    let removal = server
        .request(Method::DELETE, TOPIC, Some(&admin))
        .send()
        .await
        .unwrap();
    assert_eq!(removal.status(), StatusCode::NO_CONTENT);
    let _: Value = server
        .json(
            Method::POST,
            "/v1/topics",
            Some(&admin),
            json!({"name":"plugin-news"}),
            StatusCode::CREATED,
        )
        .await;
    let recreated: Value = server.get(MARKET, Some(&alice)).await;
    assert_eq!(recreated["items"], json!([]));
}

#[cfg(feature = "blink1")]
#[tokio::test]
async fn blink1_discovery_requires_admin_and_a_mounted_channel() {
    const PATH: &str = "/v1/channels/blink1/devices";
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("blink1.sqlite3"));
    let response = server
        .request(Method::GET, PATH, None)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    server
        .json::<Value>(
            Method::POST,
            "/v1/users",
            Some(BOOTSTRAP_KEY),
            json!({"username":"reader","password":ACCOUNT_PASSWORD}),
            StatusCode::CREATED,
        )
        .await;
    let reader = server.login("reader", ACCOUNT_PASSWORD).await;
    let response = server
        .request(Method::GET, PATH, Some(&reader))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let devices: Vec<String> = server.get(PATH, Some(BOOTSTRAP_KEY)).await;
    assert!(devices.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(
        devices
            .iter()
            .all(|serial| serial.len() == 8 && serial.bytes().all(|b| b.is_ascii_hexdigit()))
    );
    server
        .json::<Value>(
            Method::PUT,
            "/v1/channels/blink1/runtime",
            Some(BOOTSTRAP_KEY),
            json!({"enabled":false}),
            StatusCode::OK,
        )
        .await;
    let response = server
        .request(Method::GET, PATH, Some(BOOTSTRAP_KEY))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn lazycat_discovery_requires_a_global_admin_and_an_authenticated_ingress() {
    const DEVICES: &str = "/v1/channels/lazycat/devices";
    const PROOF: &str = "a6d39ee0db05f98202dd601619ce6717617ffaa4c03f4f7bfa8e32c6b6ac9f73";
    let temp = tempfile::tempdir().unwrap();
    let database = temp.path().join("anser.sqlite3");
    let local = Server::start(&database);
    let error: Value = checked_json(
        local
            .request(Method::GET, DEVICES, Some(BOOTSTRAP_KEY))
            .header("x-hc-user-id", "alice")
            .header("x-anser-lazycat-uid", "alice")
            .header("x-anser-lazycat-proof", PROOF)
            .send()
            .await
            .unwrap(),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    assert_eq!(error["code"], "lazycat_identity_unavailable");
    drop(local);

    let server =
        Server::with_environment(&database, "", &[("ANSER_LAZYCAT_INGRESS_SECRET", PROOF)]);
    let request = |token| {
        server
            .request(Method::GET, DEVICES, token)
            .header("x-hc-user-id", "untrusted")
            .header("x-anser-lazycat-uid", "alice")
    };
    assert_eq!(
        request(None)
            .header("x-anser-lazycat-proof", PROOF)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    for forged in [
        request(Some(BOOTSTRAP_KEY)),
        request(Some(BOOTSTRAP_KEY)).header("x-anser-lazycat-proof", "wrong"),
        request(Some(BOOTSTRAP_KEY))
            .header("x-anser-lazycat-uid", "different")
            .header("x-anser-lazycat-proof", PROOF),
    ] {
        let error: Value = checked_json(forged.send().await.unwrap(), StatusCode::FORBIDDEN).await;
        assert_eq!(error["code"], "lazycat_identity_required");
    }
    server
        .json::<Value>(
            Method::POST,
            "/v1/users",
            Some(BOOTSTRAP_KEY),
            json!({"username":"reader","password":ACCOUNT_PASSWORD}),
            StatusCode::CREATED,
        )
        .await;
    let reader = server.login("reader", ACCOUNT_PASSWORD).await;
    let error: Value = checked_json(
        request(Some(&reader))
            .header("x-anser-lazycat-proof", PROOF)
            .send()
            .await
            .unwrap(),
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_eq!(error["code"], "forbidden");

    #[cfg(all(unix, feature = "lazycat"))]
    server
        .json::<Value>(
            Method::PUT,
            "/v1/channels/lazycat/runtime",
            Some(BOOTSTRAP_KEY),
            json!({"enabled":false}),
            StatusCode::OK,
        )
        .await;
    let error: Value = checked_json(
        request(Some(BOOTSTRAP_KEY))
            .header("x-anser-lazycat-proof", PROOF)
            .send()
            .await
            .unwrap(),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    assert_eq!(error["code"], "channel_unavailable");
}

#[tokio::test]
async fn protected_subscriptions_deliver_to_separate_inboxes_and_pair_codes_are_single_use() {
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("anser.sqlite3"));
    let health: Value = server.get("/v1/health", None).await;
    assert_eq!(health["status"], "ok");

    let response = server
        .request(Method::GET, "/v1/accounts", None)
        .send()
        .await
        .unwrap();
    let error: Value = checked_json(response, StatusCode::UNAUTHORIZED).await;
    assert!(error["code"].is_string());
    let wrong_login: Value = server
        .json(
            Method::POST,
            "/v1/auth/login",
            None,
            json!({"username":BOOTSTRAP_USER, "password":"incorrect-password"}),
            StatusCode::UNAUTHORIZED,
        )
        .await;
    assert!(wrong_login.get("token").is_none());

    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let mut tokens = Vec::new();
    for user in ["alice", "bob"] {
        let created: Value = server
            .json(
                Method::POST,
                "/v1/users",
                Some(&admin),
                json!({"username":user, "password":ACCOUNT_PASSWORD}),
                StatusCode::CREATED,
            )
            .await;
        assert_eq!(created["username"], user);
        assert!(created.get("password_hash").is_none());
        tokens.push(server.login(user, ACCOUNT_PASSWORD).await);
    }
    let [alice, bob] = tokens.as_slice() else {
        unreachable!("expected two logged-in users")
    };

    let topic: Value = server
        .json(
            Method::POST,
            "/v1/topics",
            Some(&admin),
            json!({"name":"private-alerts", "password": TOPIC_PASSWORD}),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(topic["protected"], true);
    assert!(topic.get("password").is_none());
    let subscription_path = "/v1/topics/private-alerts/subscriptions";
    let denied: Value = server
        .json(
            Method::POST,
            subscription_path,
            Some(alice),
            json!({"subscriber_ref":"alice"}),
            StatusCode::FORBIDDEN,
        )
        .await;
    assert_eq!(denied["code"], "topic_password_required");

    let mut subscriptions = Vec::new();
    for (user, token) in [("alice", alice), ("bob", bob)] {
        let subscription: Value = server
            .json(
                Method::POST,
                subscription_path,
                Some(token),
                json!({"subscriber_ref":user, "password":TOPIC_PASSWORD,"filter":["maintenance"]}),
                StatusCode::CREATED,
            )
            .await;
        subscriptions.push(subscription);
        assert!(subscriptions.last().unwrap().get("password").is_none());
    }
    assert_ne!(subscriptions[0]["id"], subscriptions[1]["id"]);
    let alice_subs: Value = server.get(subscription_path, Some(alice)).await;
    let bob_subs: Value = server.get(subscription_path, Some(bob)).await;
    assert_eq!(alice_subs["items"], json!([subscriptions[0]]));
    assert_eq!(bob_subs["items"], json!([subscriptions[1]]));
    let bob_subscription = format!(
        "{subscription_path}/{}",
        json_string(&subscriptions[1], "id")
    );
    let response = server
        .request(Method::DELETE, &bob_subscription, Some(alice))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let receipt: Value = server
        .json(
            Method::POST,
            "/v1/topics/private-alerts/publish",
            Some(&admin),
            json!({"title":"Maintenance", "tags":["maintenance"]}),
            StatusCode::ACCEPTED,
        )
        .await;
    assert_eq!(receipt["status"], "success");
    let detail: Value = server
        .get(
            &format!("/v1/messages/{}", json_string(&receipt, "message_id")),
            Some(&admin),
        )
        .await;
    assert_eq!(detail["inbox_deliveries"], 2);
    assert!(detail.get("inbox_recipient").is_none());
    assert_eq!(detail["deliveries"], json!([]));
    for (path, body) in [
        ("/v1/send", json!({})),
        ("/v1/topics/private-alerts/publish", json!({"title":"  "})),
        ("/v1/inbox/send", json!({"recipient":"alice","body":"\n\t"})),
        (
            "/v1/accounts/example/test",
            json!({"title":"  ","body":"　"}),
        ),
    ] {
        let error: Value = server
            .json(
                Method::POST,
                path,
                Some(&admin),
                body,
                StatusCode::BAD_REQUEST,
            )
            .await;
        assert_eq!(error["code"], "invalid_request");
    }
    let mut inbox_ids = Vec::new();
    for token in [alice, bob] {
        let inbox: Value = server.get("/v1/inbox", Some(token)).await;
        let items = inbox["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        let item = &items[0];
        assert_eq!(item["topic"], "private-alerts");
        assert_eq!(item["title"], "Maintenance");
        assert_eq!(item["body"], "");
        assert_eq!(item["from_username"], BOOTSTRAP_USER);
        inbox_ids.push(item["id"].as_i64().unwrap());
    }
    assert_ne!(inbox_ids[0], inbox_ids[1]);
    let response = server
        .request(
            Method::POST,
            &format!("/v1/inbox/{}/read", inbox_ids[0]),
            Some(alice),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let alice_inbox: Value = server.get("/v1/inbox", Some(alice)).await;
    let bob_inbox: Value = server.get("/v1/inbox", Some(bob)).await;
    assert!(alice_inbox["items"][0]["read_at"].as_i64().is_some());
    assert!(bob_inbox["items"][0]["read_at"].is_null());

    let link: Value = server
        .json(
            Method::POST,
            "/v1/auth/pair",
            Some(alice),
            json!({"server":server.url("/")}),
            StatusCode::OK,
        )
        .await;
    let url = reqwest::Url::parse(json_string(&link, "url")).unwrap();
    assert_eq!(url.scheme(), "anser");
    assert_eq!(url.host_str(), Some("connect"));
    let code = url
        .query_pairs()
        .find_map(|(parameter, value)| (parameter == "code").then_some(value.into_owned()))
        .expect("pairing URL includes a code");
    let exchange: Value = server
        .json(
            Method::POST,
            "/v1/auth/pair/exchange",
            None,
            json!({"code":code}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(exchange["user"]["username"], "alice");
    assert_ne!(exchange["token"].as_str(), Some(alice.as_str()));
    let me: Value = server
        .get("/v1/auth/me", Some(json_string(&exchange, "token")))
        .await;
    assert_eq!(me["username"], "alice");
    let reused: Value = server
        .json(
            Method::POST,
            "/v1/auth/pair/exchange",
            None,
            json!({"code":code}),
            StatusCode::UNAUTHORIZED,
        )
        .await;
    assert!(reused.get("token").is_none());
}

#[tokio::test]
async fn direct_notification_keeps_one_sender_receipt_across_retries_and_restart() {
    let temp = tempfile::tempdir().unwrap();
    let database = temp.path().join("anser.sqlite3");
    let server = Server::start(&database);
    for user in ["alice", "bob"] {
        server
            .json::<Value>(
                Method::POST,
                "/v1/users",
                Some(BOOTSTRAP_KEY),
                json!({"username":user,"password":ACCOUNT_PASSWORD}),
                StatusCode::CREATED,
            )
            .await;
    }
    let alice = server.login("alice", ACCOUNT_PASSWORD).await;
    let bob = server.login("bob", ACCOUNT_PASSWORD).await;
    let send = |server: &Server, recipient: &str, key: &str| {
        server
            .request(Method::POST, "/v1/inbox/send", Some(&alice))
            .header("Idempotency-Key", key)
            .json(&json!({"recipient":recipient,"body":"Train 24 is here"}))
            .send()
    };
    let (first, second) = tokio::join!(send(&server, "bob", "same"), send(&server, "bob", "same"));
    let receipt: Value = checked_json(first.unwrap(), StatusCode::CREATED).await;
    assert_eq!(
        checked_json::<Value>(second.unwrap(), StatusCode::CREATED).await,
        receipt
    );
    let path = format!("/v1/messages/{}", json_string(&receipt, "message_id"));
    let detail: Value = server.get(&path, Some(&alice)).await;
    assert_eq!(detail["status"], "success");
    assert_eq!(detail["message"]["title"], "");
    assert_eq!(detail["message"]["body"], "Train 24 is here");
    assert_eq!(detail["inbox_deliveries"], 1);
    assert_eq!(detail["deliveries"], json!([]));
    assert_eq!(
        send(&server, "missing", "different")
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(&server, "bob", "invalid key").await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );

    let inbox: Value = server.get("/v1/inbox", Some(&bob)).await;
    let items = inbox["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], receipt["id"]);
    assert_eq!(items[0]["from_username"], "alice");
    assert_eq!(items[0]["body"], "Train 24 is here");
    let read = format!("/v1/inbox/{}/read", receipt["id"].as_i64().unwrap());
    assert_eq!(
        server
            .request(Method::POST, &read, Some(&bob))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(server.get::<Value>(&path, Some(&alice)).await, detail);
    assert_eq!(detail["inbox_recipient"], "bob");
    assert!(detail.get("read_at").is_none());
    assert_eq!(
        server
            .request(Method::GET, &path, Some(&bob))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    let failures: Value = server
        .get("/v1/messages?outcome=failed&limit=1", Some(&alice))
        .await;
    assert_eq!(failures["items"], json!([]));
    let pending: Value = server
        .get("/v1/messages?outcome=pending&limit=1", Some(&alice))
        .await;
    assert_eq!(pending["items"], json!([]));
    assert_eq!(
        server
            .request(Method::GET, "/v1/messages?outcome=unknown", Some(&alice))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    let history: Value = server.get("/v1/messages", Some(&bob)).await;
    assert_eq!(history["items"], json!([]));

    drop(server);
    let restarted = Server::start(&database);
    assert_eq!(
        checked_json::<Value>(
            send(&restarted, "bob", "same").await.unwrap(),
            StatusCode::CREATED
        )
        .await,
        receipt
    );
    let new_session = restarted.login("alice", ACCOUNT_PASSWORD).await;
    let history: Value = restarted.get("/v1/messages", Some(&new_session)).await;
    assert_eq!(history["items"], json!([detail]));
    let inbox: Value = restarted.get("/v1/inbox", Some(&bob)).await;
    assert_eq!(inbox["items"].as_array().unwrap().len(), 1);
    assert!(inbox["items"][0]["read_at"].is_number());
}

#[cfg(feature = "ntfy")]
mod durable_delivery {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use anser_core::api::{MessageDetail, Receipt};
    use axum::extract::{Json, State};
    use axum::http::{HeaderMap, header};
    use axum::response::IntoResponse;
    use axum::{Router, routing::post};
    use tokio::net::TcpListener;
    use tokio::sync::Notify;
    use tokio::task::JoinHandle;
    use tokio::time::{Instant, sleep};

    const PROVIDER_TOKEN: &str = "fixture-ntfy-credential";

    #[derive(Default)]
    struct NtfyMock {
        success: AtomicBool,
        calls: AtomicUsize,
        correct_request: AtomicBool,
    }

    async fn ntfy(
        State(fixture): State<Arc<NtfyMock>>,
        headers: HeaderMap,
        Json(input): Json<Value>,
    ) -> impl IntoResponse {
        if input["title"] == "Worker barrier" {
            return (
                StatusCode::OK,
                Json(json!({"event":"message","id":"barrier"})),
            );
        }
        fixture.calls.fetch_add(1, Ordering::SeqCst);
        let authorization = headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok());
        let correct_request = authorization == Some("Bearer fixture-ntfy-credential")
            && input["topic"] == "restart-alerts"
            && input["title"] == "Restart test";
        fixture
            .correct_request
            .store(correct_request, Ordering::SeqCst);
        if fixture.success.load(Ordering::SeqCst) {
            (
                StatusCode::OK,
                Json(json!({"event":"message","id":"fixture"})),
            )
        } else {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"detail":"temporary fixture error"})),
            )
        }
    }

    struct MockServer(JoinHandle<std::io::Result<()>>);

    impl Drop for MockServer {
        fn drop(&mut self) {
            self.0.abort();
        }
    }

    async fn mock_server() -> (Arc<NtfyMock>, SocketAddr, MockServer) {
        let fixture = Arc::new(NtfyMock::default());
        let router = Router::new()
            .route("/", post(ntfy))
            .with_state(fixture.clone());
        let (address, server) = listen_mock(router).await;
        (fixture, address, server)
    }

    async fn listen_mock(router: Router) -> (SocketAddr, MockServer) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, router).await });
        (address, MockServer(task))
    }

    async fn submit(server: &Server) -> Receipt {
        let response = server
            .request(Method::POST, "/v1/send", Some(BOOTSTRAP_KEY))
            .header("Idempotency-Key", "restart-notification-1")
            .json(&json!({
                "title":"Restart test",
                "body":"Persist this across server processes",
                "channels":["ntfy"],
                "strategy":{"retry":{
                    "max_attempts":3, "backoff":"fixed", "jitter":false,
                    "base_delay":4500, "max_delay":4500, "ttl":30000
                }}
            }))
            .send()
            .await
            .unwrap();
        checked_json(response, StatusCode::ACCEPTED).await
    }

    async fn wait_for(
        server: &Server,
        message_id: &str,
        mut predicate: impl FnMut(&MessageDetail) -> bool,
    ) -> MessageDetail {
        let path = format!("/v1/messages/{message_id}");
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            let detail = server
                .get::<MessageDetail>(&path, Some(BOOTSTRAP_KEY))
                .await;
            if predicate(&detail) {
                return detail;
            }
            assert!(
                Instant::now() < deadline,
                "delivery did not progress: {detail:#?}"
            );
            sleep(Duration::from_millis(50)).await;
        }
    }

    async fn enable_ingress(server: &Server, id: &str) {
        let _: Value = server
            .json(
                Method::PUT,
                &format!("/v1/channels/{id}/runtime"),
                Some(BOOTSTRAP_KEY),
                json!({"ingress_enabled":true}),
                StatusCode::OK,
            )
            .await;
    }

    #[tokio::test]
    async fn ntfy_ingress_authorizes_the_topic_and_publishes_once_to_its_subscribers() {
        const ROOT: &str = "/v1/receive/ntfy";
        const PATH: &str = "/v1/receive/ntfy/ops-alerts";
        let temp = tempfile::tempdir().unwrap();
        let server = Server::start(&temp.path().join("ingress.sqlite3"));
        assert_eq!(
            server
                .request(Method::POST, ROOT, Some(BOOTSTRAP_KEY))
                .body("{}")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::NOT_FOUND
        );
        enable_ingress(&server, "ntfy").await;
        let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
        let _: Value = server
            .json(
                Method::POST,
                "/v1/topics",
                Some(&admin),
                json!({"name":"ops-alerts","password":TOPIC_PASSWORD}),
                StatusCode::CREATED,
            )
            .await;
        let _: Value = server
            .json(
                Method::POST,
                "/v1/topics/ops-alerts/subscriptions",
                Some(&admin),
                json!({"subscriber_ref":"admin"}),
                StatusCode::CREATED,
            )
            .await;
        let mut tokens = Vec::new();
        for scope in ["send", "subscribe"] {
            let issued: Value = server
                .json(
                    Method::POST,
                    "/v1/api-keys",
                    Some(&admin),
                    json!({"name":scope,"scopes":[scope],"topic_prefix":"ops-"}),
                    StatusCode::CREATED,
                )
                .await;
            tokens.push(json_string(&issued, "token").to_owned());
        }
        let send = tokens[0].as_str();
        let payload = json!({"topic":"ops-alerts","title":"Backup","message":"Completed"});
        for (path, method, token, status) in [
            (ROOT, Method::POST, None, StatusCode::UNAUTHORIZED),
            (
                ROOT,
                Method::POST,
                Some(tokens[1].as_str()),
                StatusCode::FORBIDDEN,
            ),
            (ROOT, Method::POST, Some(send), StatusCode::FORBIDDEN),
            (
                "/v1/receive/ntfy/team",
                Method::PUT,
                Some(send),
                StatusCode::FORBIDDEN,
            ),
            (
                "/v1/receive/absent",
                Method::POST,
                Some(send),
                StatusCode::NOT_FOUND,
            ),
            (
                PATH,
                Method::DELETE,
                Some(send),
                StatusCode::METHOD_NOT_ALLOWED,
            ),
        ] {
            let response = server
                .request(method.clone(), path, token)
                .json(&payload)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), status, "{method} {path}");
        }
        let response = server
            .request(Method::POST, ROOT, Some(send))
            .header("Content-Type", "application/json")
            .body("{")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let response = server
            .request(Method::PUT, PATH, Some(send))
            .header("X-Anser-Topic", "ops-other")
            .body("Conflicting topic")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let publish = |data: &Value| {
            server
                .request(Method::POST, ROOT, Some(send))
                .header("X-Anser-Topic-Password", TOPIC_PASSWORD)
                .header("Idempotency-Key", "backup-1")
                .json(data)
        };
        let first: Value =
            checked_json(publish(&payload).send().await.unwrap(), StatusCode::OK).await;
        assert_eq!(first["event"], "message");
        let first_id = json_string(&first, "id");
        for retry in [
            payload,
            json!({"topic":"ops-alerts","title":"Changed","message":"Replacement"}),
        ] {
            let response = publish(&retry).send().await.unwrap();
            let native: Value = checked_json(response, StatusCode::OK).await;
            assert_eq!(native["id"], first_id);
            assert_eq!(native["topic"], "ops-alerts");
            assert_eq!(native["title"], "Backup");
            assert_eq!(native["message"], "Completed");
        }
        let _: Value = server
            .json(
                Method::POST,
                "/v1/topics",
                Some(&admin),
                json!({"name":"ops-other"}),
                StatusCode::CREATED,
            )
            .await;
        let cross_topic = publish(&json!({"topic":"ops-other","message":"different destination"}))
            .send()
            .await
            .unwrap();
        let conflict: Value = checked_json(cross_topic, StatusCode::CONFLICT).await;
        assert!(!conflict.to_string().contains(first_id));
        assert!(!conflict.to_string().contains("Completed"));
        let plain = || {
            server
                .request(Method::PUT, PATH, Some(send))
                .header("X-Anser-Topic-Password", TOPIC_PASSWORD)
                .header("Title", "Health")
                .body("Online")
        };
        let _: Value = checked_json(plain().send().await.unwrap(), StatusCode::OK).await;
        let inbox: Value = server.get("/v1/inbox", Some(&admin)).await;
        let items = inbox["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert!(
            items
                .iter()
                .any(|m| m["title"] == "Backup" && m["body"] == "Completed")
        );
        assert!(
            items
                .iter()
                .any(|m| m["title"] == "Health" && m["body"] == "Online")
        );
        let _: Value = server
            .json(
                Method::PUT,
                "/v1/channels/ntfy/runtime",
                Some(&admin),
                json!({"enabled":false}),
                StatusCode::OK,
            )
            .await;
        assert_eq!(
            plain().send().await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
        let _: Value = server
            .json(
                Method::PUT,
                "/v1/channels/ntfy/runtime",
                Some(&admin),
                json!({"enabled":true}),
                StatusCode::OK,
            )
            .await;
        assert_eq!(plain().send().await.unwrap().status(), StatusCode::OK);
        let spec: Value = server.get("/v1/openapi.json", None).await;
        assert!(spec["paths"][ROOT]["post"]["responses"]["200"].is_object());
        assert!(spec["paths"]["/v1/receive/ntfy/{topic}"]["put"].is_object());
    }

    #[cfg(all(feature = "serverchan", feature = "chanify"))]
    #[tokio::test]
    async fn serverchan_forms_and_chanify_json_reach_the_selected_topic() {
        let temp = tempfile::tempdir().unwrap();
        let server = Server::start(&temp.path().join("protocols.sqlite3"));
        enable_ingress(&server, "serverchan").await;
        enable_ingress(&server, "chanify").await;
        let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
        let _: Value = server
            .json(
                Method::POST,
                "/v1/topics",
                Some(&admin),
                json!({"name":"releases"}),
                StatusCode::CREATED,
            )
            .await;
        let _: Value = server
            .json(
                Method::POST,
                "/v1/topics/releases/subscriptions",
                Some(&admin),
                json!({"subscriber_ref":"admin"}),
                StatusCode::CREATED,
            )
            .await;
        let form = server
            .request(
                Method::POST,
                "/v1/receive/serverchan/releases.send",
                Some(&admin),
            )
            .header("content-type", "application/x-www-form-urlencoded")
            .body("title=Build+finished&desp=Package+is+ready")
            .send()
            .await
            .unwrap();
        let received: Value = checked_json(form, StatusCode::OK).await;
        assert_eq!(received["code"], 0);
        let chanify = server
            .request(Method::POST, "/v1/receive/chanify/v1/sender", Some(&admin))
            .header("X-Anser-Topic", "releases")
            .json(&json!({"title":"New release", "text":"Published"}))
            .send()
            .await
            .unwrap();
        let _: Value = checked_json(chanify, StatusCode::OK).await;
        let inbox: Value = server.get("/v1/inbox", Some(&admin)).await;
        let items = inbox["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|m| m["topic"] == "releases"));
        assert!(items.iter().any(|m| m["body"] == "Package is ready"));
        assert!(items.iter().any(|m| m["body"] == "Published"));
    }

    #[cfg(feature = "bark")]
    #[tokio::test]
    async fn bark_ingress_routes_to_an_ntfy_account() {
        let temp = tempfile::tempdir().unwrap();
        let (mock, address, _provider) = mock_server().await;
        mock.success.store(true, Ordering::SeqCst);
        let server = Server::start(&temp.path().join("bark-ingress.sqlite3"));
        enable_ingress(&server, "bark").await;
        let account: Value = server.json(Method::POST,"/v1/accounts",Some(BOOTSTRAP_KEY),
            json!({"name":"Independent ntfy receiver","channel":"ntfy","config":{
                "server_url":format!("http://{address}"),"topic":"restart-alerts","token":PROVIDER_TOKEN}}),
            StatusCode::CREATED).await;
        let _: Value = server.json(Method::POST, "/v1/routes", Some(BOOTSTRAP_KEY),
            json!({"name":"daily","policy":{"mode":"broadcast","targets":[{"account_id":account["id"]}]}}),StatusCode::CREATED).await;
        let push = || {
            server
                .request(Method::POST, "/v1/receive/bark/push", Some(BOOTSTRAP_KEY))
                .header("X-Anser-Route", "daily")
                .json(&json!({"title":"Restart test","body":"Bark to ntfy"}))
        };
        assert_eq!(
            push()
                .header("X-Anser-Topic", "alerts")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::BAD_REQUEST
        );
        let ack: Value = checked_json(push().send().await.unwrap(), StatusCode::OK).await;
        assert_eq!(ack["code"], 200);
        let messages: Value = server.get("/v1/messages", Some(BOOTSTRAP_KEY)).await;
        let id = json_string(&messages["items"][0], "id");
        let detail = wait_for(&server, id, |m| m.status == "success").await;
        assert_eq!(detail.deliveries[0].channel, "ntfy");
        assert_eq!(mock.calls.load(Ordering::SeqCst), 1);
        assert!(mock.correct_request.load(Ordering::SeqCst));
    }

    #[cfg(all(feature = "bark", feature = "chanify", feature = "serverchan"))]
    #[tokio::test]
    #[ignore = "requires Go and npm ci --prefix tests/receive-sdk"]
    async fn provider_sdks_publish_through_all_four_receive_routes() {
        let temp = tempfile::tempdir().unwrap();
        let server = Server::start(&temp.path().join("sdks.sqlite3"));
        let (delivered, mut received) = tokio::sync::mpsc::channel(4);
        let (provider, _mock) = listen_mock(Router::new().route(
            "/",
            post(move |Json(message): Json<Value>| {
                let tx = delivered.clone();
                async move {
                    tx.send((message["topic"].clone(), message["message"].clone()))
                        .await
                        .unwrap();
                    Json(json!({"id":"fixture","event":"message"}))
                }
            }),
        ))
        .await;
        let account: Value = server
            .json(
                Method::POST,
                "/v1/accounts",
                Some(BOOTSTRAP_KEY),
                json!({"name":"SDK destination","channel":"ntfy","config":{
                "server_url":format!("http://{provider}"),"topic":"wire-results"}}),
                StatusCode::CREATED,
            )
            .await;
        let policy = json!({"mode":"broadcast","targets":[{"account_id":account["id"]}]});
        let _: Value = server
            .json(
                Method::PUT,
                "/v1/default-route",
                Some(BOOTSTRAP_KEY),
                policy.clone(),
                StatusCode::OK,
            )
            .await;
        let _: Value = server
            .json(
                Method::POST,
                "/v1/topics",
                Some(BOOTSTRAP_KEY),
                json!({"name":"sdk-checks","policy":policy}),
                StatusCode::CREATED,
            )
            .await;
        for id in ["ntfy", "bark", "serverchan", "chanify"] {
            enable_ingress(&server, id).await;
        }
        let key: Value = server
            .json(
                Method::POST,
                "/v1/api-keys",
                Some(BOOTSTRAP_KEY),
                json!({"name":"SDK fixture","scopes":["send"]}),
                StatusCode::CREATED,
            )
            .await;
        let origin = server.url("");
        let key = json_string(&key, "token").to_owned();
        tokio::task::spawn_blocking(move || {
            let cwd = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/receive-sdk");
            for (program, args) in [
                ("go", &["run", "-mod=readonly", "."][..]),
                ("node", &["publish.mjs"]),
            ] {
                let status = Command::new(program)
                    .args(args)
                    .current_dir(&cwd)
                    .env("ANSER_SDK_TEST_ORIGIN", &origin)
                    .env("ANSER_SDK_TEST_KEY", &key)
                    .status()
                    .expect("run SDK fixture");
                assert!(status.success(), "{program} SDK fixture failed");
            }
        })
        .await
        .unwrap();
        let mut bodies = Vec::new();
        for _ in 0..4 {
            let (topic, body) = tokio::time::timeout(Duration::from_secs(12), received.recv())
                .await
                .expect("SDK notification was not delivered")
                .unwrap();
            assert_eq!(topic, "wire-results");
            bodies.push(body.as_str().unwrap().to_owned());
        }
        bodies.sort();
        assert_eq!(
            bodies,
            ["Bark SDK", "Chanify SDK", "ServerChan SDK", "ntfy SDK"]
        );
    }

    #[tokio::test]
    async fn question_route_is_atomic_and_only_contains_a_login_link() {
        let temp = tempfile::tempdir().unwrap();
        let server = Server::with_environment(
            &temp.path().join("route.db"),
            "",
            &[("ANSER_PUBLIC_URL", "https://notify.example.test")],
        );
        let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
        let auth = Some(admin.as_str());
        let me: Value = server.get("/v1/auth/me", auth).await;
        let question = json!({"recipient":me["username"],"title":"Review","mcd":":::buttons\n- [OK](ok)\n:::","route":"notice","request_key":"retry"});
        let invalid = server
            .request(Method::POST, "/v1/ask?stream=true", auth)
            .header("Last-Event-ID", "9")
            .json(&question)
            .send()
            .await
            .unwrap();
        assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
        let _: Value = server
            .json(
                Method::POST,
                "/v1/interactions",
                auth,
                question.clone(),
                StatusCode::NOT_FOUND,
            )
            .await;
        let empty: Value = server.get("/v1/inbox", auth).await;
        assert_eq!(empty["items"], json!([]));
        let _:Value = server.json(Method::POST,"/v1/routes",auth,json!({"name":"notice","policy":{"targets":[{"channel":"inbox","inbox_users":[me["id"]]}]}}),StatusCode::CREATED).await;
        let first: Value = server
            .json(
                Method::POST,
                "/v1/interactions",
                auth,
                question.clone(),
                StatusCode::CREATED,
            )
            .await;
        let duplicate: Value = server
            .json(
                Method::POST,
                "/v1/ask?wait_seconds=0",
                auth,
                question,
                StatusCode::OK,
            )
            .await;
        assert_eq!(first, duplicate);
        wait_for(&server, json_string(&first, "route_message_id"), |m| {
            m.status == "success"
        })
        .await;
        let inbox: Value = server.get("/v1/inbox", auth).await;
        let items = inbox["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        let id = json_string(&first, "id");
        let notice = items
            .iter()
            .find(|i| i["interaction_id"].is_null())
            .unwrap();
        assert!(
            json_string(notice, "body")
                .ends_with(&format!("https://notify.example.test/login#answer/{id}"))
        );
        for _ in 0..2 {
            let result: Value = server
                .json(
                    Method::POST,
                    &format!("/v1/interactions/{id}/cancel"),
                    auth,
                    json!({}),
                    StatusCode::OK,
                )
                .await;
            assert_eq!(result["status"], "cancelled");
        }
        let history: Value = server.get("/v1/interactions?status=cancelled", auth).await;
        assert_eq!(history["items"][0]["delivery_status"], "success");
        let expired:Value=server.json(Method::POST,"/v1/ask?wait_seconds=4",auth,json!({"recipient":me["username"],"title":"Expires","mcd":":::buttons\n- [Yes](yes)\n:::","expires_in_seconds":1}),StatusCode::OK).await;
        assert_eq!(expired["status"], "expired");
        let history: Value = server.get("/v1/interactions?status=expired", auth).await;
        assert_eq!(history["items"][0]["id"], expired["id"]);
    }

    #[tokio::test]
    async fn named_routes_list_and_send_without_default_fallback() {
        let temp = tempfile::tempdir().unwrap();
        let server = Server::start(&temp.path().join("named.sqlite3"));
        let (mock, address, _provider) = mock_server().await;
        mock.success.store(true, Ordering::SeqCst);
        let admin = Some(BOOTSTRAP_KEY);
        let account:Value=server.json(Method::POST,"/v1/accounts",admin,json!({"name":"On-call","channel":"ntfy","config":{"server_url":format!("http://{address}"),"topic":"restart-alerts","token":PROVIDER_TOKEN}}),StatusCode::CREATED).await;
        for name in ["night", "day"] {
            let _: Value = server
                .json(
                    Method::POST,
                    "/v1/routes",
                    admin,
                    json!({"name":name,"policy":{}}),
                    StatusCode::CREATED,
                )
                .await;
        }
        let _: Value = server
            .json(
                Method::PUT,
                "/v1/routes/night",
                admin,
                json!({"targets":[{"account_id":account["id"]}]}),
                StatusCode::OK,
            )
            .await;
        let key: Value = server
            .json(
                Method::POST,
                "/v1/api-keys",
                admin,
                json!({"name":"sender","scopes":["send"]}),
                StatusCode::CREATED,
            )
            .await;
        let sender = Some(json_string(&key, "token"));
        let page: Value = server.get("/v1/route-names?limit=1", sender).await;
        assert_eq!(page["items"], json!(["day"]));
        assert_eq!(page["next_cursor"], "day");
        let page: Value = server.get("/v1/routes?cursor=day", admin).await;
        assert_eq!(page["items"][0]["name"], "night");
        assert_eq!(
            server
                .request(Method::GET, "/v1/routes", sender)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        let _: Value = server
            .json(
                Method::POST,
                "/v1/routes/night/send",
                sender,
                json!({"title":"bad", "channels":["ntfy"]}),
                StatusCode::BAD_REQUEST,
            )
            .await;
        let receipt: Receipt = server
            .json(
                Method::POST,
                "/v1/routes/night/send",
                sender,
                json!({"title":"Restart test","body":"Persist this across server processes"}),
                StatusCode::ACCEPTED,
            )
            .await;
        let detail = wait_for(&server, &receipt.message_id, |m| m.status == "success").await;
        assert_eq!(detail.deliveries.len(), 1);
        assert_eq!(
            server
                .request(Method::DELETE, "/v1/routes/night", admin)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
        let _: Value = server
            .json(
                Method::POST,
                "/v1/routes/night/send",
                sender,
                json!({"title":"missing"}),
                StatusCode::NOT_FOUND,
            )
            .await;
        assert_eq!(mock.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn default_delivery_retries_temporary_errors_but_stops_on_permanent_errors() {
        let temp = tempfile::tempdir().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = calls.clone();
        let (provider, _mock_server) = listen_mock(Router::new().route(
            "/",
            post(move |Json(input): Json<Value>| {
                let calls = calls.clone();
                async move {
                    if input["title"] == "invalid credentials" {
                        return StatusCode::UNAUTHORIZED.into_response();
                    }
                    match calls.fetch_add(1, Ordering::SeqCst) {
                        0 => (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, "1")])
                            .into_response(),
                        1 => StatusCode::SERVICE_UNAVAILABLE.into_response(),
                        _ => Json(json!({"event":"message","id":"recovered"})).into_response(),
                    }
                }
            }),
        ))
        .await;
        let server = Server::start(&temp.path().join("retry.sqlite3"));
        let _: Value = server
            .json(
                Method::POST,
                "/v1/accounts",
                Some(BOOTSTRAP_KEY),
                json!({"name":"Retry fixture","channel":"ntfy",
                    "config":{"server_url":format!("http://{provider}/"),"topic":"retries"}}),
                StatusCode::CREATED,
            )
            .await;
        let receipt: Receipt = server
            .json(
                Method::POST,
                "/v1/send",
                Some(BOOTSTRAP_KEY),
                json!({"title":"temporary","channels":["ntfy"]}),
                StatusCode::ACCEPTED,
            )
            .await;
        let detail = wait_for(&server, &receipt.message_id, |value| {
            value.status == "success"
        })
        .await;
        assert_eq!(observed.load(Ordering::SeqCst), 3);
        let attempts = &detail.deliveries[0].attempts;
        assert_eq!(attempts.len(), 3);
        assert!(attempts[1].started_at >= attempts[0].finished_at.unwrap() + 900);
        assert!(attempts[0].error_code.is_some() && attempts[1].error_code.is_some());
        assert!(attempts[2].error_code.is_none());

        let receipt: Receipt = server
            .json(
                Method::POST,
                "/v1/send",
                Some(BOOTSTRAP_KEY),
                json!({"title":"invalid credentials","channels":["ntfy"]}),
                StatusCode::ACCEPTED,
            )
            .await;
        let detail = wait_for(&server, &receipt.message_id, |value| {
            value.status == "failed"
        })
        .await;
        assert_eq!(detail.deliveries[0].attempts.len(), 1);
        assert!(detail.deliveries[0].next_retry_at.is_none());
    }

    #[tokio::test]
    async fn restarts_a_waiting_ntfy_attempt_without_republishing_the_idempotency_key() {
        let temp = tempfile::tempdir().unwrap();
        let database = temp.path().join("anser.sqlite3");
        let (mock, mock_address, _mock_server) = mock_server().await;
        let server = Server::start(&database);
        let account: Value = server
            .json(
                Method::POST,
                "/v1/accounts",
                Some(BOOTSTRAP_KEY),
                json!({
                    "name":"local ntfy fixture",
                    "channel":"ntfy",
                    "config":{
                        "server_url":format!("http://{mock_address}/"),
                        "topic":"restart-alerts", "token":PROVIDER_TOKEN
                    }
                }),
                StatusCode::CREATED,
            )
            .await;
        let account_id = json_string(&account, "id").to_owned();
        assert!(!account.to_string().contains(PROVIDER_TOKEN));
        let receipt = submit(&server).await;
        let repeated = submit(&server).await;
        assert_eq!(receipt.message_id, repeated.message_id);

        let waiting = wait_for(&server, &receipt.message_id, |detail| {
            detail.deliveries.first().is_some_and(|delivery| {
                delivery.next_retry_at.is_some()
                    && delivery
                        .attempts
                        .first()
                        .is_some_and(|attempt| attempt.finished_at.is_some())
            })
        })
        .await;
        assert_eq!(waiting.status, "pending");
        let pending: Value = server
            .get("/v1/messages?outcome=pending", Some(BOOTSTRAP_KEY))
            .await;
        assert_eq!(pending["items"][0]["id"], receipt.message_id);
        assert_eq!(waiting.deliveries[0].attempts.len(), 1);
        assert!(waiting.deliveries[0].attempts[0].error_code.is_some());
        assert!(
            !waiting.deliveries[0].attempts[0]
                .error_msg
                .as_deref()
                .unwrap_or_default()
                .contains("temporary fixture error")
        );
        // The only worker must release the retry lease before it can process this probe.
        let probe: Receipt = server
            .json(
                Method::POST,
                "/v1/send?wait=true&timeout_ms=2000",
                Some(BOOTSTRAP_KEY),
                json!({"title":"Worker barrier","body":"Fixture only","channels":["ntfy"]}),
                StatusCode::OK,
            )
            .await;
        assert_eq!(probe.status, "success");
        assert_eq!(mock.calls.load(Ordering::SeqCst), 1);

        // Killing the process, rather than using a graceful shutdown, exercises the durable queue.
        drop(server);
        mock.success.store(true, Ordering::SeqCst);
        let server = Server::start(&database);
        let repeated = submit(&server).await;
        assert_eq!(receipt.message_id, repeated.message_id);

        let final_detail = wait_for(&server, &receipt.message_id, |detail| {
            detail.status == "success"
        })
        .await;
        assert_eq!(final_detail.deliveries.len(), 1);
        let delivery = &final_detail.deliveries[0];
        assert_eq!(delivery.account_id, account_id);
        assert_eq!(delivery.channel, "ntfy");
        assert_eq!(delivery.status, "success");
        assert_eq!(delivery.attempts.len(), 2);
        assert_eq!(delivery.attempts[0].n, 1);
        assert_eq!(delivery.attempts[1].n, 2);
        assert!(delivery.attempts[1].error_code.is_none());
        assert!(delivery.attempts[1].finished_at.is_some());
        assert!(mock.correct_request.load(Ordering::SeqCst));
        assert_eq!(mock.calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn channel_disablement_survives_restart_until_an_admin_enables_it() {
        let temp = tempfile::tempdir().unwrap();
        let database = temp.path().join("anser.sqlite3");
        let (mock, address, _mock_server) = mock_server().await;
        mock.success.store(true, Ordering::SeqCst);
        let store = anser_store::Store::open(&database).await.unwrap();
        store
            .set_channel_enabled("fixture-uncompiled", false)
            .await
            .unwrap();
        drop(store);

        let server = Server::start(&database);
        let _: Value = server
            .json(
                Method::POST,
                "/v1/accounts",
                Some(BOOTSTRAP_KEY),
                json!({
                    "name":"runtime setting fixture",
                    "channel":"ntfy",
                    "config":{"server_url":format!("http://{address}/"),"topic":"runtime-fixture"}
                }),
                StatusCode::CREATED,
            )
            .await;
        let _: Value = server
            .json(
                Method::POST,
                "/v1/users",
                Some(BOOTSTRAP_KEY),
                json!({"username":"operator","password":ACCOUNT_PASSWORD}),
                StatusCode::CREATED,
            )
            .await;
        let operator = server.login("operator", ACCOUNT_PASSWORD).await;
        let detail_path = "/v1/channels/ntfy";
        let runtime_path = "/v1/channels/ntfy/runtime";
        let description: Value = server.get(detail_path, Some(BOOTSTRAP_KEY)).await;
        assert_eq!(description["enabled"], true);
        assert_eq!(description["available"], true);
        assert_eq!(description["ingress_enabled"], false);
        assert_eq!(description["egress_enabled"], true);
        let directions: Value = server
            .json(
                Method::PUT,
                runtime_path,
                Some(BOOTSTRAP_KEY),
                json!({"ingress_enabled":true, "egress_enabled":false}),
                StatusCode::OK,
            )
            .await;
        assert_eq!(directions["ingress_enabled"], true);
        assert_eq!(directions["egress_enabled"], false);
        assert_eq!(description["can_manage"], true);
        assert!(description["config_schema"].is_object());
        let regular_description: Value = server.get(detail_path, Some(&operator)).await;
        assert_eq!(regular_description["can_manage"], false);
        let _: Value = server
            .json(
                Method::PUT,
                runtime_path,
                Some(&operator),
                json!({"enabled":false}),
                StatusCode::FORBIDDEN,
            )
            .await;
        let disabled: Value = server
            .json(
                Method::PUT,
                runtime_path,
                Some(BOOTSTRAP_KEY),
                json!({"enabled":false}),
                StatusCode::OK,
            )
            .await;
        assert_eq!(
            disabled,
            json!({"id":"ntfy","enabled":false,"available":false,"ingress_enabled":true,"egress_enabled":false})
        );

        drop(server);
        let server = Server::start(&database);
        let detail: Value = server.get(detail_path, Some(BOOTSTRAP_KEY)).await;
        assert_eq!(detail["enabled"], false);
        assert_eq!(detail["available"], false);
        assert_eq!(detail["ingress_enabled"], true);
        assert_eq!(detail["egress_enabled"], false);
        assert_eq!(detail["config_schema"], description["config_schema"]);
        let list: Value = server.get("/v1/channels", Some(&operator)).await;
        let ntfy = list["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|channel| channel["id"] == "ntfy")
            .unwrap();
        assert_eq!(ntfy["enabled"], false);
        assert_eq!(ntfy["available"], false);
        assert_eq!(ntfy["can_manage"], false);
        let store = anser_store::Store::open(&database).await.unwrap();
        assert_eq!(
            store
                .channel_settings()
                .await
                .unwrap()
                .get("fixture-uncompiled")
                .map(|state| state.enabled),
            Some(false)
        );
        drop(store);

        let payload =
            json!({"title":"Runtime test","body":"Check saved plugin setting","channels":["ntfy"]});
        let no_targets: Value = server
            .json(
                Method::POST,
                "/v1/send",
                Some(BOOTSTRAP_KEY),
                payload.clone(),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await;
        assert_eq!(no_targets["code"], "no_available_targets");
        assert_eq!(mock.calls.load(Ordering::SeqCst), 0);

        let enabled: Value = server
            .json(
                Method::PUT,
                runtime_path,
                Some(BOOTSTRAP_KEY),
                json!({"enabled":true}),
                StatusCode::OK,
            )
            .await;
        assert_eq!(
            enabled,
            json!({"id":"ntfy","enabled":true,"available":true,"ingress_enabled":true,"egress_enabled":false})
        );
        let no_targets: Value = server
            .json(
                Method::POST,
                "/v1/send",
                Some(BOOTSTRAP_KEY),
                payload.clone(),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await;
        assert_eq!(no_targets["code"], "no_available_targets");
        let restored: Value = server
            .json(
                Method::PUT,
                runtime_path,
                Some(BOOTSTRAP_KEY),
                json!({"egress_enabled":true}),
                StatusCode::OK,
            )
            .await;
        assert_eq!(restored["ingress_enabled"], true);
        assert_eq!(restored["egress_enabled"], true);
        let receipt: Receipt = server
            .json(
                Method::POST,
                "/v1/send?wait=true&timeout_ms=2000",
                Some(BOOTSTRAP_KEY),
                payload,
                StatusCode::OK,
            )
            .await;
        assert_eq!(receipt.status, "success");
        assert_eq!(mock.calls.load(Ordering::SeqCst), 1);
    }

    #[derive(Default)]
    struct FanoutMock {
        successes: AtomicUsize,
        retry_failures: AtomicUsize,
        ttl_failures: AtomicUsize,
        callbacks: AtomicUsize,
        first_failure_ready: Notify,
    }

    async fn good_provider(
        State(mock): State<Arc<FanoutMock>>,
        Json(input): Json<Value>,
    ) -> Json<Value> {
        if input["title"] == "Fanout" {
            mock.successes.fetch_add(1, Ordering::SeqCst);
        }
        Json(json!({"event":"message","id":"success"}))
    }

    async fn unavailable_provider(
        State(mock): State<Arc<FanoutMock>>,
        Json(input): Json<Value>,
    ) -> StatusCode {
        if input["title"] == "Expiry" {
            mock.ttl_failures.fetch_add(1, Ordering::SeqCst);
        } else if mock.retry_failures.fetch_add(1, Ordering::SeqCst) == 0 {
            mock.first_failure_ready.notified().await;
        }
        StatusCode::SERVICE_UNAVAILABLE
    }

    async fn callback_probe(State(mock): State<Arc<FanoutMock>>) -> StatusCode {
        mock.callbacks.fetch_add(1, Ordering::SeqCst);
        StatusCode::NO_CONTENT
    }

    async fn create_ntfy_account(server: &Server, address: SocketAddr, provider: &str) -> String {
        let account: Value = server
            .json(
                Method::POST,
                "/v1/accounts",
                Some(BOOTSTRAP_KEY),
                json!({
                    "name":provider,
                    "channel":"ntfy",
                    "config":{
                        "server_url":format!("http://{address}/{provider}"),
                        "topic":"fanout-fixture",
                    }
                }),
                StatusCode::CREATED,
            )
            .await;
        json_string(&account, "id").to_owned()
    }

    #[tokio::test]
    async fn replay_sends_selected_delivery_only_and_preserves_legacy_requests() {
        let temp = tempfile::tempdir().unwrap();
        let (address, _provider) = listen_mock(
            Router::new()
                .route(
                    "/working",
                    post(|| async { Json(json!({"id":"ok","event":"message"})) }),
                )
                .route("/broken", post(|| async { StatusCode::UNAUTHORIZED })),
        )
        .await;
        let server = Server::start(&temp.path().join("replay.sqlite3"));
        let ok = create_ntfy_account(&server, address, "working").await;
        let failed = create_ntfy_account(&server, address, "broken").await;
        let original: Receipt = server.json(Method::POST,"/v1/send",Some(BOOTSTRAP_KEY),
            json!({"body":"Mixed delivery","channels":[ok,failed], "strategy":{"mode":"broadcast","success_criteria":"all"}}),
            StatusCode::ACCEPTED).await;
        let detail = wait_for(&server, &original.message_id, |m| m.status == "failed").await;
        let success = detail
            .deliveries
            .iter()
            .find(|d| d.status == "success")
            .unwrap();
        let replay_path = format!("/v1/messages/{}/replay", original.message_id);
        for invalid in [
            json!({"delivery_ids":[]}),
            json!({"delivery_ids":null}),
            json!({"unexpected":true}),
        ] {
            let _: Value = server
                .json(
                    Method::POST,
                    &replay_path,
                    Some(BOOTSTRAP_KEY),
                    invalid,
                    StatusCode::BAD_REQUEST,
                )
                .await;
        }
        let selected: Receipt = server
            .json(
                Method::POST,
                &replay_path,
                Some(BOOTSTRAP_KEY),
                json!({"delivery_ids":[success.id]}),
                StatusCode::ACCEPTED,
            )
            .await;
        let result = wait_for(&server, &selected.message_id, |m| m.status == "success").await;
        assert_eq!(result.deliveries.len(), 1);
        assert_eq!(result.deliveries[0].account_id, ok);
        for body in [None, Some(json!({}))] {
            let request = server.request(Method::POST, &replay_path, Some(BOOTSTRAP_KEY));
            let request = if let Some(body) = body {
                request.json(&body)
            } else {
                request
            };
            let replay: Receipt =
                checked_json(request.send().await.unwrap(), StatusCode::ACCEPTED).await;
            let detail = wait_for(&server, &replay.message_id, |m| m.status == "failed").await;
            assert_eq!(detail.deliveries.len(), 2);
        }
    }

    #[tokio::test]
    async fn broadcast_any_keeps_attempts_independent_and_unsubscribe_cancels_retries() {
        let temp = tempfile::tempdir().unwrap();
        let mock = Arc::new(FanoutMock::default());
        let router = Router::new()
            .route("/available", post(good_provider))
            .route("/unavailable", post(unavailable_provider))
            .route("/callback", post(callback_probe))
            .with_state(mock.clone());
        let (address, _mock_server) = listen_mock(router).await;
        let server = Server::start(&temp.path().join("anser.sqlite3"));
        let available = create_ntfy_account(&server, address, "available").await;
        let unavailable = create_ntfy_account(&server, address, "unavailable").await;
        let _: Value = server
            .json(
                Method::POST,
                "/v1/topics",
                Some(BOOTSTRAP_KEY),
                json!({
                    "name":"fanout",
                    "policy":{
                        "mode":"broadcast",
                        "success_criteria":"any",
                        "targets":[{"account_id":available},{"account_id":unavailable}],
                        "retry":{"max_attempts":4,"backoff":"fixed","jitter":false,
                                 "base_delay":1800,"max_delay":1800,"ttl":30000}
                    }
                }),
                StatusCode::CREATED,
            )
            .await;
        let subscription: Value = server
            .json(
                Method::POST,
                "/v1/topics/fanout/subscriptions",
                Some(BOOTSTRAP_KEY),
                json!({"subscriber_ref":"fixture"}),
                StatusCode::CREATED,
            )
            .await;
        let subscription_id = json_string(&subscription, "id");
        let receipt: Receipt = server
            .json(
                Method::POST,
                "/v1/topics/fanout/publish",
                Some(BOOTSTRAP_KEY),
                json!({
                    "title":"Fanout",
                    "body":"Check independent delivery results",
                    "callback_url":format!("http://{address}/callback")
                }),
                StatusCode::ACCEPTED,
            )
            .await;

        // Hold the first failure's response until the other provider commits a success.
        let early_success = wait_for(&server, &receipt.message_id, |detail| {
            detail.status == "success"
                && detail.deliveries.iter().any(|delivery| {
                    delivery.account_id == unavailable && delivery.status == "sending"
                })
        })
        .await;
        assert_eq!(early_success.deliveries.len(), 2);
        mock.first_failure_ready.notify_one();

        let success_with_retry = wait_for(&server, &receipt.message_id, |detail| {
            detail.status == "success"
                && detail.deliveries.iter().any(|delivery| {
                    delivery.account_id == unavailable
                        && delivery.next_retry_at.is_some()
                        && delivery.attempts.len() >= 2
                })
        })
        .await;
        assert_eq!(success_with_retry.deliveries.len(), 2);
        let good_delivery = success_with_retry
            .deliveries
            .iter()
            .find(|delivery| delivery.account_id == available)
            .unwrap();
        let failed_delivery = success_with_retry
            .deliveries
            .iter()
            .find(|delivery| delivery.account_id == unavailable)
            .unwrap();
        assert_eq!(
            good_delivery.subscription_id.as_deref(),
            Some(subscription_id)
        );
        assert_eq!(good_delivery.account_name.as_deref(), Some("available"));
        assert_eq!(good_delivery.status, "success");
        assert_eq!(good_delivery.attempts.len(), 1);
        assert_eq!(failed_delivery.status, "pending");
        assert_eq!(failed_delivery.attempts.len(), 2);
        let retry_at = failed_delivery.next_retry_at.unwrap();

        // The broadcast already met its success criterion. A retry on one
        // destination must not put the message back in the pending list.
        let pending: Value = server
            .get("/v1/messages?outcome=pending", Some(BOOTSTRAP_KEY))
            .await;
        assert_eq!(pending["items"], json!([]));

        let response = server
            .request(
                Method::DELETE,
                &format!("/v1/topics/fanout/subscriptions/{subscription_id}"),
                Some(BOOTSTRAP_KEY),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);

        // Run an expiring route as a worker barrier, extending past the cancelled retry's due time.
        // Give a busy test worker time for its first actual provider request,
        // even if the cancellation consumed most of the retry interval.
        let ttl = (retry_at.saturating_sub(anser_store::now_ms()) + 750).max(4_000);
        let expiry: Receipt = server
            .json(
                Method::POST,
                "/v1/send",
                Some(BOOTSTRAP_KEY),
                json!({
                    "title":"Expiry", "body":"Expire this failing task", "channels":[unavailable],
                    "strategy":{"retry":{"max_attempts":1,"backoff":"fixed","jitter":false,
                                        "base_delay":600,"max_delay":600,"until_success":true,"ttl":ttl}}
                }),
                StatusCode::ACCEPTED,
            )
            .await;
        let expired = wait_for(&server, &expiry.message_id, |detail| {
            detail.status == "dead"
        })
        .await;
        assert_eq!(expired.deliveries[0].status, "dead");
        assert!(expired.deliveries[0].next_retry_at.is_none());
        assert!(mock.ttl_failures.load(Ordering::SeqCst) >= 1);

        let final_detail: MessageDetail = server
            .get(
                &format!("/v1/messages/{}", receipt.message_id),
                Some(BOOTSTRAP_KEY),
            )
            .await;
        assert_eq!(final_detail.status, "success");
        let cancelled = final_detail
            .deliveries
            .iter()
            .find(|delivery| delivery.account_id == unavailable)
            .unwrap();
        assert_eq!(cancelled.status, "cancelled");
        assert!(cancelled.next_retry_at.is_none());
        assert_eq!(cancelled.attempts.len(), 2);
        assert_eq!(mock.successes.load(Ordering::SeqCst), 1);
        assert_eq!(mock.retry_failures.load(Ordering::SeqCst), 2);

        // A second scheduler attempt proves the first callback was processed and deferred.
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            let stats: Value = server.get("/v1/statistics", Some(BOOTSTRAP_KEY)).await;
            assert_eq!(mock.callbacks.load(Ordering::SeqCst), 0);
            if stats["callback_attempts"].as_i64().unwrap_or_default() >= 2 {
                assert_eq!(stats["callback_pending"], 1);
                break;
            }
            assert!(
                Instant::now() < deadline,
                "callback was not attempted: {stats}"
            );
            sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(mock.callbacks.load(Ordering::SeqCst), 0);
    }
}

fn fixture_totp(seed: &[u8], step: u64) -> String {
    use hmac::{Hmac, KeyInit, Mac};

    let mut mac = Hmac::<sha1::Sha1>::new_from_slice(seed).unwrap();
    mac.update(&step.to_be_bytes());
    let bytes = mac.finalize().into_bytes();
    let offset = usize::from(bytes[19] & 15);
    let truncated = u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap());
    format!("{:06}", (truncated & 0x7fff_ffff) % 1_000_000)
}

#[tokio::test]
async fn totp_enrollment_login_recovery_and_disable_preserve_session_boundaries() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("anser.sqlite3");
    let server = Server::start(&path);
    let existing = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let owner = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let _: Value = server
        .json(
            Method::POST,
            "/v1/users",
            Some(&owner),
            json!({"username":"bob", "password":ACCOUNT_PASSWORD}),
            StatusCode::CREATED,
        )
        .await;
    let pair: Value = server
        .json(
            Method::POST,
            "/v1/auth/pair",
            Some(&existing),
            json!({"server":format!("http://{}", server.address)}),
            StatusCode::OK,
        )
        .await;
    let pair_url = reqwest::Url::parse(json_string(&pair, "url")).unwrap();
    let pair_code = pair_url
        .query_pairs()
        .find(|(key, _)| key == "code")
        .unwrap()
        .1;
    let status: Value = server.get("/v1/auth/totp", Some(&owner)).await;
    assert_eq!(status, json!({"enabled":false}));
    let wrong_password: Value = server
        .json(
            Method::POST,
            "/v1/auth/totp/setup",
            Some(&owner),
            json!({"password":"wrong-password"}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    assert_eq!(wrong_password["code"], "invalid_password");
    let setup_response = server
        .request(Method::POST, "/v1/auth/totp/setup", Some(&owner))
        .json(&json!({"password":BOOTSTRAP_PASSWORD}))
        .send()
        .await
        .unwrap();
    assert_eq!(setup_response.headers()["cache-control"], "no-store");
    let setup: Value = checked_json(setup_response, StatusCode::OK).await;
    let secret = json_string(&setup, "secret");
    let uri = reqwest::Url::parse(json_string(&setup, "uri")).unwrap();
    assert_eq!(uri.scheme(), "otpauth");
    assert!(
        uri.query_pairs()
            .any(|(key, value)| key == "secret" && value == secret)
    );
    assert!(setup["expires_at"].as_i64().unwrap() > anser_store::now_ms());
    let wrong_session: Value = server
        .json(
            Method::POST,
            "/v1/auth/totp/confirm",
            Some(&existing),
            json!({"code":"000000"}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    assert_eq!(wrong_session["code"], "totp_setup_expired");
    let wrong_confirmation: Value = server
        .json(
            Method::POST,
            "/v1/auth/totp/confirm",
            Some(&owner),
            json!({"code":"invalid"}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    assert_eq!(wrong_confirmation["code"], "invalid_totp");

    let seed = data_encoding::BASE32_NOPAD
        .decode(secret.as_bytes())
        .unwrap();
    let current = u64::try_from(anser_store::now_ms()).unwrap() / 30_000;
    let confirmation_code = fixture_totp(&seed, current);
    let confirmation: Value = server
        .json(
            Method::POST,
            "/v1/auth/totp/confirm",
            Some(&owner),
            json!({"code":confirmation_code}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(confirmation["enabled"], true);
    let recovery = confirmation["recovery_codes"].as_array().unwrap();
    assert_eq!(recovery.len(), 8);
    let status: Value = server.get("/v1/auth/totp", Some(&owner)).await;
    assert_eq!(status, json!({"enabled":true}));
    let revoked = server
        .request(Method::GET, "/v1/auth/me", Some(&existing))
        .send()
        .await
        .unwrap();
    assert_eq!(revoked.status(), StatusCode::UNAUTHORIZED);
    let revoked_pair = server
        .request(Method::POST, "/v1/auth/pair/exchange", None)
        .json(&json!({"code":pair_code}))
        .send()
        .await
        .unwrap();
    assert_eq!(revoked_pair.status(), StatusCode::UNAUTHORIZED);

    drop(server);
    let server = Server::start(&path);
    let status: Value = server.get("/v1/auth/totp", Some(&owner)).await;
    assert_eq!(status, json!({"enabled":true}));

    let login = || server.request(Method::POST, "/v1/auth/login", None);
    let valid_password = json!({"username":BOOTSTRAP_USER, "password":BOOTSTRAP_PASSWORD});
    let missing: Value = checked_json(
        login().json(&valid_password).send().await.unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    assert_eq!(missing["code"], "totp_required");
    let password_error: Value = checked_json(
        login()
            .json(&json!({"username":BOOTSTRAP_USER,"password":"wrong-password"}))
            .send()
            .await
            .unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    assert_eq!(password_error["code"], "authentication_required");
    let login_code = |code: &str| {
        login().json(&json!({"username":BOOTSTRAP_USER, "password":BOOTSTRAP_PASSWORD,"code":code}))
    };
    let enrollment_replay: Value = checked_json(
        login_code(&confirmation_code).send().await.unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    assert_eq!(enrollment_replay["code"], "invalid_totp");
    let next_code = fixture_totp(&seed, current + 1);
    let authenticated: Value =
        checked_json(login_code(&next_code).send().await.unwrap(), StatusCode::OK).await;
    let other_session = json_string(&authenticated, "token");
    let login_replay: Value = checked_json(
        login_code(&next_code).send().await.unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    assert_eq!(login_replay["code"], "invalid_totp");

    let first_recovery = recovery[0].as_str().unwrap();
    let (first, second) = tokio::join!(
        login_code(first_recovery).send(),
        login_code(first_recovery).send()
    );
    let first = first.unwrap();
    let second = second.unwrap();
    let denied = if first.status() == StatusCode::OK {
        second
    } else {
        assert_eq!(second.status(), StatusCode::OK);
        first
    };
    let spent: Value = checked_json(denied, StatusCode::UNAUTHORIZED).await;
    assert_eq!(spent["code"], "invalid_totp");

    let disabled: Value = server
        .json(
            Method::POST,
            "/v1/auth/totp/disable",
            Some(&owner),
            json!({"password":BOOTSTRAP_PASSWORD, "code":recovery[1].as_str().unwrap().to_ascii_lowercase()}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(disabled, json!({"enabled":false}));
    let status: Value = server.get("/v1/auth/totp", Some(&owner)).await;
    assert_eq!(status, disabled);
    let revoked = server
        .request(Method::GET, "/v1/auth/me", Some(other_session))
        .send()
        .await
        .unwrap();
    assert_eq!(revoked.status(), StatusCode::UNAUTHORIZED);
    server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let bob = server.login("bob", ACCOUNT_PASSWORD).await;
    let bob_status: Value = server.get("/v1/auth/totp", Some(&bob)).await;
    assert_eq!(bob_status, json!({"enabled":false}));
}

#[cfg(all(feature = "ntfy", feature = "email"))]
mod outbound_proxy {
    use super::*;
    use axum::Router;
    use axum::extract::State;
    use axum::http::{HeaderMap, Uri, header};
    use axum::routing::post;
    use base64::Engine as _;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;
    use tokio::task::JoinHandle;

    const DESTINATION: &str = "http://127.0.0.1:1";
    const USERNAME: &str = "fixture-proxy-user@corp";
    const PASSWORD: &str = "fixture-proxy-pass%40:蓝";

    struct Mock {
        auth: Option<String>,
        hits: AtomicUsize,
    }

    async fn proxy_request(
        State(mock): State<Arc<Mock>>,
        uri: Uri,
        headers: HeaderMap,
    ) -> (StatusCode, axum::Json<Value>) {
        let authorization = headers
            .get(header::PROXY_AUTHORIZATION)
            .and_then(|value| value.to_str().ok());
        if authorization != mock.auth.as_deref() {
            return (
                StatusCode::PROXY_AUTHENTICATION_REQUIRED,
                axum::Json(json!({})),
            );
        }
        if uri.to_string() != format!("{DESTINATION}/") {
            return (StatusCode::BAD_REQUEST, axum::Json(json!({})));
        }
        mock.hits.fetch_add(1, Ordering::SeqCst);
        (
            StatusCode::OK,
            axum::Json(json!({"event":"message","id":"fixture"})),
        )
    }

    async fn start_proxy(auth: Option<String>) -> (String, Arc<Mock>, JoinHandle<()>) {
        let mock = Arc::new(Mock {
            auth,
            hits: AtomicUsize::new(0),
        });
        let router = Router::new()
            .route("/", post(proxy_request))
            .with_state(mock.clone());
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        (origin, mock, task)
    }

    #[tokio::test]
    async fn reusable_profiles_drive_delivery_and_preserve_inline_fallback() {
        let credentials =
            base64::engine::general_purpose::STANDARD.encode(format!("{USERNAME}:{PASSWORD}"));
        let (first_url, first_mock, first_task) =
            start_proxy(Some(format!("Basic {credentials}"))).await;
        let (fallback_url, fallback_mock, fallback_task) = start_proxy(None).await;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("proxy-test.sqlite3");
        let admin = Some(BOOTSTRAP_KEY);
        let server = Server::start(&path);
        let _: Value = server
            .json(
                Method::POST,
                "/v1/users",
                admin,
                json!({"username":"proxy-viewer","password":ACCOUNT_PASSWORD}),
                StatusCode::CREATED,
            )
            .await;
        let viewer = server.login("proxy-viewer", ACCOUNT_PASSWORD).await;
        let forbidden = server
            .request(Method::GET, "/v1/proxies", Some(&viewer))
            .send()
            .await
            .unwrap();
        assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
        let _: Value = server
            .json(
                Method::POST,
                "/v1/proxies",
                admin,
                json!({"name":"incomplete","url":first_url,"username":USERNAME}),
                StatusCode::BAD_REQUEST,
            )
            .await;
        let _: Value = server
            .json(
                Method::POST,
                "/v1/proxies",
                admin,
                json!({"name":"invalid","url":"socks5://127.0.0.1:4567"}),
                StatusCode::BAD_REQUEST,
            )
            .await;
        let profile: Value = server
            .json(
                Method::POST,
                "/v1/proxies",
                admin,
                json!({"name":"Primary","url":first_url,"username":USERNAME,"password":PASSWORD}),
                StatusCode::CREATED,
            )
            .await;
        let proxy_id = json_string(&profile, "id");
        assert_eq!(
            profile,
            json!({"id":proxy_id,"name":"Primary","url":first_url,"authenticated":true})
        );
        let proxy_path = format!("/v1/proxies/{proxy_id}");
        let detail: Value = server.get(&proxy_path, admin).await;
        assert_eq!(detail, profile);
        let forbidden = server
            .request(Method::GET, &proxy_path, Some(&viewer))
            .send()
            .await
            .unwrap();
        assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
        for database in [path.clone(), path.with_file_name("proxy-test.sqlite3-wal")] {
            let bytes = std::fs::read(database).unwrap();
            for secret in [b"fixture-proxy-user".as_slice(), b"fixture-proxy-pass"] {
                assert!(!bytes.windows(secret.len()).any(|window| window == secret));
            }
        }
        let _: Value = server
            .json(
                Method::POST,
                "/v1/accounts",
                admin,
                json!({"name":"SMTP","channel":"email","proxy_id":proxy_id,"config":{}}),
                StatusCode::BAD_REQUEST,
            )
            .await;
        let account: Value = server
            .json(
                Method::POST,
                "/v1/accounts",
                admin,
                json!({"name":"Test ntfy","channel":"ntfy","proxy_id":proxy_id,
                "config":{"server_url":DESTINATION,"topic":"probe","proxy":fallback_url}}),
                StatusCode::CREATED,
            )
            .await;
        assert_eq!(account["proxy_id"], proxy_id);
        let account_id = json_string(&account, "id");
        let account_path = format!("/v1/accounts/{account_id}");
        let test_path = format!("{account_path}/test");
        let test_body = json!({"body":"Check outbound proxy"});
        let blocked: Value = server
            .json(
                Method::POST,
                &test_path,
                admin,
                test_body.clone(),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await;
        assert_eq!(
            blocked["details"]["provider_code"],
            "outbound_proxy_blocked"
        );
        assert_eq!(first_mock.hits.load(Ordering::SeqCst), 0);

        drop(server);
        let server = Server::with_outbound_hosts(&path, "127.0.0.1");
        let _: Value = server
            .json(
                Method::POST,
                &test_path,
                admin,
                test_body.clone(),
                StatusCode::OK,
            )
            .await;
        assert_eq!(first_mock.hits.load(Ordering::SeqCst), 1);
        assert_eq!(fallback_mock.hits.load(Ordering::SeqCst), 0);
        let in_use = server
            .request(Method::DELETE, &proxy_path, admin)
            .send()
            .await
            .unwrap();
        let error: Value = checked_json(in_use, StatusCode::CONFLICT).await;
        assert_eq!(error["code"], "proxy_in_use");

        let renamed: Value = server
            .json(
                Method::PUT,
                &proxy_path,
                admin,
                json!({"name":"Renamed"}),
                StatusCode::OK,
            )
            .await;
        assert_eq!(
            renamed,
            json!({"id":proxy_id,"name":"Renamed","url":first_url,"authenticated":true})
        );
        let updated_account: Value = server
            .json(
                Method::PUT,
                &account_path,
                admin,
                json!({"config":{"server_url":DESTINATION,"topic":"changed"}}),
                StatusCode::OK,
            )
            .await;
        assert_eq!(updated_account["proxy_id"], proxy_id);
        let receipt: Value = server.json(Method::POST, "/v1/send?wait=true", admin,
            json!({"title":"Via worker","body":"fixture","channels":[{"account_id":account_id}]}),
            StatusCode::OK).await;
        assert_eq!(receipt["status"], "success");
        assert_eq!(first_mock.hits.load(Ordering::SeqCst), 2);

        let replacement: Value = server
            .json(
                Method::PUT,
                &proxy_path,
                admin,
                json!({"name":"Renamed","url":fallback_url}),
                StatusCode::OK,
            )
            .await;
        assert_eq!(
            replacement,
            json!({"id":proxy_id,"name":"Renamed","url":fallback_url,"authenticated":false})
        );
        let _: Value = server
            .json(
                Method::POST,
                &test_path,
                admin,
                test_body.clone(),
                StatusCode::OK,
            )
            .await;
        assert_eq!(fallback_mock.hits.load(Ordering::SeqCst), 1);
        let detached: Value = server
            .json(
                Method::PUT,
                &account_path,
                admin,
                json!({"proxy_id":null}),
                StatusCode::OK,
            )
            .await;
        assert!(detached["proxy_id"].is_null());
        let _: Value = server
            .json(
                Method::POST,
                &test_path,
                admin,
                test_body.clone(),
                StatusCode::OK,
            )
            .await;
        assert_eq!(fallback_mock.hits.load(Ordering::SeqCst), 2);

        // A credential edit keeps the old inline proxy without disclosing it to the UI.
        let _: Value = server.json(Method::PUT, &account_path, admin,
            json!({"inline_proxy":"keep","config":{"server_url":DESTINATION,"topic":"updated"}}),
            StatusCode::OK).await;
        let _: Value = server
            .json(
                Method::POST,
                &test_path,
                admin,
                test_body.clone(),
                StatusCode::OK,
            )
            .await;
        assert_eq!(fallback_mock.hits.load(Ordering::SeqCst), 3);

        // Explicitly choosing Direct removes both the reference and the encrypted fallback.
        let _: Value = server
            .json(
                Method::PUT,
                &account_path,
                admin,
                json!({"inline_proxy":"clear","proxy_id":null}),
                StatusCode::OK,
            )
            .await;
        let result = server
            .request(Method::POST, &test_path, admin)
            .json(&test_body)
            .send()
            .await
            .unwrap();
        assert!(!result.status().is_success());
        assert_eq!(fallback_mock.hits.load(Ordering::SeqCst), 3);

        let list: Value = server.get("/v1/proxies?limit=1", admin).await;
        assert_eq!(list["items"], json!([replacement]));
        let deleted = server
            .request(Method::DELETE, &proxy_path, admin)
            .send()
            .await
            .unwrap();
        assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
        first_task.abort();
        fallback_task.abort();
    }
}

#[tokio::test]
async fn personal_profile_requires_a_session_and_persists_independently_of_login() {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    const PROFILE: &str = "/v1/auth/profile";
    let temp = tempfile::tempdir().unwrap();
    let database = temp.path().join("anser.sqlite3");
    let server = Server::start(&database);
    let info: Value = server.get("/v1/info", None).await;
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(info["features"]["message_outcome"], true);
    assert_eq!(info["features"]["message_pending"], true);

    let forbidden: Value = server
        .json(
            Method::PUT,
            PROFILE,
            Some(BOOTSTRAP_KEY),
            json!({"nickname":"No"}),
            StatusCode::FORBIDDEN,
        )
        .await;
    assert_eq!(forbidden["code"], "forbidden");
    let _: Value = server
        .json(
            Method::POST,
            "/v1/users",
            Some(BOOTSTRAP_KEY),
            json!({"username":"reader","password":ACCOUNT_PASSWORD}),
            StatusCode::CREATED,
        )
        .await;
    let reader = server.login("reader", ACCOUNT_PASSWORD).await;
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(2, 2)
        .write_to(&mut encoded, image::ImageFormat::Png)
        .unwrap();
    let avatar = format!(
        "data:image/png;base64,{}",
        STANDARD.encode(encoded.into_inner())
    );
    let saved: Value = server
        .json(
            Method::PUT,
            PROFILE,
            Some(&reader),
            json!({"nickname":"  雁友  ","avatar":avatar}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(saved["nickname"], "雁友");
    assert!(json_string(&saved, "avatar").starts_with("data:image/png;base64,"));

    for avatar in [
        "https://example.org/portrait.jpg",
        "data:image/svg+xml;base64,PHN2Zy8+",
        "data:image/png;base64,aGVsbG8=",
    ] {
        let error: Value = server
            .json(
                Method::PUT,
                PROFILE,
                Some(&reader),
                json!({"nickname":"Overwrite","avatar":avatar}),
                StatusCode::BAD_REQUEST,
            )
            .await;
        assert_eq!(error["code"], "invalid_avatar");
    }
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    assert_eq!(
        server.get::<Value>(PROFILE, Some(&admin)).await,
        json!({"nickname":null,"avatar":null})
    );
    drop(server);

    let server = Server::start(&database);
    let other_session = server.login("reader", ACCOUNT_PASSWORD).await;
    let response = server
        .request(Method::GET, PROFILE, Some(&other_session))
        .send()
        .await
        .unwrap();
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(checked_json::<Value>(response, StatusCode::OK).await, saved);
    let cleared: Value = server
        .json(
            Method::PUT,
            PROFILE,
            Some(&other_session),
            json!({"nickname":null,"avatar":null}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(cleared, json!({"nickname":null,"avatar":null}));
}

#[cfg(all(
    feature = "chanify",
    feature = "dingtalk",
    feature = "discord",
    feature = "gotify",
    feature = "ifttt",
    feature = "qqbot",
    feature = "slack"
))]
#[tokio::test]
async fn new_channel_schemas_are_discoverable_and_accept_the_packaged_examples() {
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("anser.sqlite3"));
    let channels: Value = server.get("/v1/channels", Some(BOOTSTRAP_KEY)).await;
    let channels = channels["items"].as_array().unwrap();

    for (id, config, secret) in [
        (
            "chanify",
            include_str!("../../../anser-plugins/chanify/example.json"),
            "token",
        ),
        (
            "dingtalk",
            include_str!("../../../anser-plugins/dingtalk/example.json"),
            "webhook",
        ),
        (
            "discord",
            include_str!("../../../anser-plugins/discord/example.json"),
            "webhook",
        ),
        (
            "gotify",
            include_str!("../../../anser-plugins/gotify/example.json"),
            "app_token",
        ),
        (
            "ifttt",
            include_str!("../../../anser-plugins/ifttt/example.json"),
            "webhook_key",
        ),
        (
            "qqbot",
            include_str!("../../../anser-plugins/qqbot/example.json"),
            "app_secret",
        ),
        (
            "slack",
            include_str!("../../../anser-plugins/slack/example.json"),
            "bot_token",
        ),
    ] {
        let channel = channels
            .iter()
            .find(|channel| channel["id"] == id)
            .unwrap_or_else(|| panic!("missing {id}"));
        assert_eq!(channel["available"], true, "{id}");
        assert_eq!(
            channel["config_schema"]["properties"][secret]["writeOnly"], true,
            "{id}"
        );
        let config: Value = serde_json::from_str(config).unwrap();
        let account: Value = server
            .json(
                Method::POST,
                "/v1/accounts",
                Some(BOOTSTRAP_KEY),
                json!({"channel":id,"name":format!("my-{id}"),"config":config}),
                StatusCode::CREATED,
            )
            .await;
        assert_eq!(account["channel"], id);
        assert!(
            !account.to_string().contains(json_string(&config, secret)),
            "{id}"
        );
    }
}

#[tokio::test]
async fn templates_render_once_in_the_queue_and_respect_visibility() {
    let temp = tempfile::tempdir().unwrap();
    let database = temp.path().join("anser.sqlite3");
    let server = Server::start(&database);
    let mut sessions = Vec::new();
    for user in ["template-owner", "template-reader"] {
        let _: Value = server
            .json(
                Method::POST,
                "/v1/users",
                Some(BOOTSTRAP_KEY),
                json!({"username":user,"password":ACCOUNT_PASSWORD}),
                StatusCode::CREATED,
            )
            .await;
        sessions.push(server.login(user, ACCOUNT_PASSWORD).await);
    }
    let owner = sessions[0].as_str();
    let reader = sessions[1].as_str();
    let issued: Value = server
        .json(
            Method::POST,
            "/v1/api-keys",
            Some(BOOTSTRAP_KEY),
            json!({"name":"template-integration","scopes":["send"]}),
            StatusCode::CREATED,
        )
        .await;
    let send_key = json_string(&issued, "token");
    let _: Value = server
        .json(
            Method::POST,
            "/v1/topics",
            Some(BOOTSTRAP_KEY),
            json!({"name":"template-tests","password":TOPIC_PASSWORD}),
            StatusCode::CREATED,
        )
        .await;
    let _: Value = server
        .json(
            Method::POST,
            "/v1/topics/template-tests/subscriptions",
            Some(reader),
            json!({"subscriber_ref":"reader","password":TOPIC_PASSWORD}),
            StatusCode::CREATED,
        )
        .await;
    let shared = json!({"name":"alert","title":"Shared {{service}}","body":"{{status}}","format":"text","shared":true});
    let shared_template: Value = server
        .json(
            Method::POST,
            "/v1/templates",
            Some(BOOTSTRAP_KEY),
            shared.clone(),
            StatusCode::CREATED,
        )
        .await;
    let shared_id = json_string(&shared_template, "id");
    let private =
        json!({"name":"alert","title":"Private {{service}}","body":"{{status}}","format":"text"});
    let private_template: Value = server
        .json(
            Method::POST,
            "/v1/templates",
            Some(owner),
            private,
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(private_template["variables"], json!(["service", "status"]));
    assert_eq!(private_template["can_edit"], true);
    let private_id = json_string(&private_template, "id");
    let private_path = format!("/v1/templates/{private_id}");
    assert_ne!(shared_id, private_id);
    for token in [reader, send_key, BOOTSTRAP_KEY] {
        let unavailable: Value = checked_json(
            server
                .request(Method::GET, &private_path, Some(token))
                .send()
                .await
                .unwrap(),
            StatusCode::NOT_FOUND,
        )
        .await;
        assert_eq!(unavailable["code"], "template_not_found");
    }
    let forbidden: Value = server
        .json(
            Method::POST,
            "/v1/templates",
            Some(owner),
            shared,
            StatusCode::FORBIDDEN,
        )
        .await;
    assert_eq!(forbidden["code"], "forbidden");
    assert_eq!(
        server
            .request(
                Method::DELETE,
                "/v1/templates/builtin.deployment",
                Some(BOOTSTRAP_KEY)
            )
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    let catalog: Value = server.get("/v1/templates", Some(send_key)).await;
    let catalog = catalog["items"].as_array().unwrap();
    assert!(
        catalog
            .iter()
            .any(|item| item["id"] == "builtin.deployment" && item["builtin"] == true)
    );
    assert!(
        catalog
            .iter()
            .any(|item| item["id"] == shared_id && item["can_edit"] == false)
    );
    assert!(catalog.iter().all(|item| item["id"] != private_id));

    let publish_path = "/v1/topics/template-tests/publish";
    let mut request = json!({"template_name":"alert","variables":{"service":"雁字","status":"Ready"},"tags":["release"],"topic_password":TOPIC_PASSWORD});
    let send = |token, resource: &Value| {
        server
            .request(Method::POST, publish_path, Some(token))
            .header("Idempotency-Key", "fixture-template")
            .json(resource)
    };
    let receipt: Value = checked_json(
        send(owner, &request).send().await.unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
    let message_path = format!("/v1/messages/{}", json_string(&receipt, "message_id"));
    assert_eq!(receipt["status"], "success");
    let readback: Value = server.get(&message_path, Some(owner)).await;
    assert_eq!(readback["message"]["title"], "Private 雁字");
    assert_eq!(readback["message"]["body"], "Ready");
    assert_eq!(readback["message"]["tags"], json!(["release"]));
    let inbox: Value = server.get("/v1/inbox", Some(reader)).await;
    assert_eq!(inbox["items"][0]["title"], "Private 雁字");

    let corrected: Value = server
        .json(
            Method::PUT,
            &private_path,
            Some(owner),
            json!({"name":"renamed","title":"{{changed}}","format":"text"}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(corrected["variables"], json!(["changed"]));
    assert_eq!(
        server
            .request(Method::DELETE, &private_path, Some(owner))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    let repeated: Value = checked_json(
        send(owner, &request).send().await.unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
    assert_eq!(receipt["message_id"], repeated["message_id"]);
    assert_eq!(
        server.get::<Value>(&message_path, Some(owner)).await["message"],
        readback["message"]
    );

    request["template_id"] = json!(private_id);
    request.as_object_mut().unwrap().remove("template_name");
    let unavailable: Value = server
        .json(
            Method::POST,
            publish_path,
            Some(send_key),
            request.clone(),
            StatusCode::NOT_FOUND,
        )
        .await;
    assert_eq!(unavailable["code"], "template_not_found");
    request["template_id"] = json!(shared_id);
    let shared_receipt: Value = checked_json(
        send(send_key, &request).send().await.unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
    let shared_message: Value = server
        .get(
            &format!(
                "/v1/messages/{}",
                json_string(&shared_receipt, "message_id")
            ),
            Some(send_key),
        )
        .await;
    assert_eq!(shared_message["message"]["title"], "Shared 雁字");

    let invalid: Value = server
        .json(
            Method::POST,
            publish_path,
            Some(send_key),
            json!({"template_name":"alert","variables":{"unrecognized":"value"},"topic_password":TOPIC_PASSWORD}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    assert_eq!(invalid["code"], "invalid_template_variables");
    let direct: Value = server
        .json(
            Method::POST,
            "/v1/send",
            Some(send_key),
            json!({"template_name":"builtin.deployment","variables":{"service":"app","version":"1.0","environment":"test"}}),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    assert_eq!(direct["code"], "no_available_targets");
    let openapi: Value = server.get("/v1/openapi.json", None).await;
    assert_eq!(
        openapi["paths"]["/v1/templates"]["post"]["requestBody"]["content"]["application/json"]["schema"]
            ["$ref"],
        "#/components/schemas/TemplateInput"
    );
}

#[cfg(all(
    feature = "certificate-expiration",
    feature = "openai-tts",
    feature = "weather-wttr",
    feature = "weather-open-meteo"
))]
#[tokio::test]
async fn installed_plugins_group_typed_actions_and_require_global_admin_to_run() {
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("anser.sqlite3"));
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let private_key: Value = server
        .json(
            Method::POST,
            "/v1/api-keys",
            Some(&admin),
            json!({"name":"test-sender","scopes":["send"]}),
            StatusCode::CREATED,
        )
        .await;
    let sender = json_string(&private_key, "token");
    let inventory: Value = server.get("/v1/plugins", Some(sender)).await;
    let installed = inventory["items"].as_array().unwrap();
    for (kind, expected, version) in [
        ("task", "certificate-expiration", "0.2.0"),
        ("task", "wttr-weather", "0.3.0"),
        ("task", "open-meteo-weather", "0.2.0"),
        ("content_transform", "openai-tts", "0.4.0"),
        #[cfg(feature = "neutts")]
        ("content_transform", "neutts", "0.3.0"),
    ] {
        assert!(installed.iter().any(|plugin| {
            plugin["id"] == expected
                && plugin["kind"] == kind
                && plugin["available"] == true
                && plugin["version"] == version
        }));
    }

    let path = "/v1/plugins/task/wttr-weather/run";
    let denied: Value = server
        .json(
            Method::POST,
            path,
            Some(sender),
            json!({"config": {"location": "Paris"}}),
            StatusCode::FORBIDDEN,
        )
        .await;
    assert_eq!(denied["code"], "forbidden");
    let invalid: Value = server
        .json(
            Method::POST,
            path,
            Some(&admin),
            json!({"config": {"location": "Paris"}, "input": {"unexpected": true}}),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    assert_eq!(invalid["code"], "plugin_error");
    assert_eq!(invalid["details"]["provider_code"], "weather_input");
    let mismatch: Value = server
        .json(
            Method::POST,
            "/v1/plugins/content_transform/wttr-weather/run",
            Some(&admin),
            json!({"config": {}, "message": {"body": "Hello."}}),
            StatusCode::NOT_FOUND,
        )
        .await;
    assert_eq!(mismatch["code"], "not_found");
}

#[cfg(feature = "weather-wttr")]
#[tokio::test]
async fn schedule_api_accepts_legacy_and_weekly_rules_and_finishes_a_due_one_time_task() {
    use anser_core::schedule::Rule;
    use anser_store::now_ms;

    const SCHEDULES: &str = "/v1/schedules";
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("anser.sqlite3");
    let server = Server::start(&path);
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let create = |timing: Value| {
        // An invalid location makes execution deterministic without an external provider.
        let mut request =
            json!({"name":"Weather","plugin_id":"wttr-weather","config":{"location":""}});
        request
            .as_object_mut()
            .unwrap()
            .extend(timing.as_object().unwrap().clone());
        request
    };

    for (target, status) in [
        (
            json!({"interval_minutes":120,"route":"missing"}),
            StatusCode::NOT_FOUND,
        ),
        (
            json!({"interval_minutes":120,"route":"daily","topic":"alerts"}),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let _: Value = server
            .json(
                Method::POST,
                SCHEDULES,
                Some(&admin),
                create(target),
                status,
            )
            .await;
    }
    let _: Value = server
        .json(
            Method::POST,
            "/v1/routes",
            Some(&admin),
            json!({"name":"daily","policy":{}}),
            StatusCode::CREATED,
        )
        .await;
    let legacy: Value = server
        .json(
            Method::POST,
            SCHEDULES,
            Some(&admin),
            create(json!({"interval_minutes":120})),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(legacy["interval_minutes"], 120);
    assert_eq!(legacy["rule"], json!({"kind":"interval","minutes":120}));
    let legacy_path = format!("{SCHEDULES}/{}", json_string(&legacy, "id"));
    let detail: Value = server.get(&legacy_path, Some(&admin)).await;
    assert_eq!(detail["config"], json!({"location":""}));
    assert!(detail.get("input").is_none());
    let edited: Value = server
        .json(
            Method::PATCH,
            &legacy_path,
            Some(&admin),
            json!({"name":"Edited weather","plugin_id":"wttr-weather","topic":null,"route":"daily",
            "config":{"location":"Paris","forecast":"custom","forecast_days":3},"input":{"private":"never returned"}}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(edited["name"], "Edited weather");
    assert_eq!(edited["route"], "daily");
    for (patch, expected) in [
        (
            json!({"name":"Edited weather","plugin_id":"wttr-weather","topic":null}),
            json!("daily"),
        ),
        (
            json!({"name":"Edited weather","plugin_id":"wttr-weather","topic":null,"route":null}),
            Value::Null,
        ),
    ] {
        let saved: Value = server
            .json(
                Method::PATCH,
                &legacy_path,
                Some(&admin),
                patch,
                StatusCode::OK,
            )
            .await;
        assert_eq!(saved["route"], expected);
    }
    assert_eq!(edited["next_at"], legacy["next_at"]);
    assert_eq!(edited["rule"], legacy["rule"]);
    assert!(edited.get("config").is_none());
    let detail: Value = server.get(&legacy_path, Some(&admin)).await;
    assert_eq!(
        detail["config"],
        json!({"location":"Paris","forecast":"custom","forecast_days":3})
    );
    assert!(detail.get("input").is_none());

    let rule = json!({"kind":"weekly","weekdays":[1,7],"time":"08:30","time_zone":"Asia/Shanghai"});
    let weekly: Value = server
        .json(
            Method::POST,
            SCHEDULES,
            Some(&admin),
            create(json!({"rule":rule})),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(weekly["rule"], rule);
    assert!(weekly["interval_minutes"].is_null());
    let weekly_path = format!("{SCHEDULES}/{}/run", json_string(&weekly, "id"));
    let queued: Value = server
        .json(
            Method::POST,
            &weekly_path,
            Some(&admin),
            Value::Null,
            StatusCode::ACCEPTED,
        )
        .await;
    assert_eq!(queued["queued"], true);

    for timing in [
        json!({"rule":{"kind":"weekly","weekdays":[8],"time":"08:30","time_zone":"UTC"}}),
        json!({"rule":{"kind":"weekly","weekdays":[1],"time":"08:30","time_zone":"unknown"}}),
        json!({"rule":{"kind":"once","at":now_ms()-1000}}),
        json!({"rule":rule,"start_at":now_ms()}),
        json!({"rule":rule,"interval_minutes":120}),
    ] {
        let error: Value = server
            .json(
                Method::POST,
                SCHEDULES,
                Some(&admin),
                create(timing),
                StatusCode::BAD_REQUEST,
            )
            .await;
        assert_eq!(error["code"], "invalid_request");
    }

    let at = now_ms() + 2_500;
    let once: Value = server
        .json(
            Method::POST,
            SCHEDULES,
            Some(&admin),
            create(json!({"rule":{"kind":"once","at":at}})),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(once["next_at"], at);
    assert_eq!(once["completed"], false);
    let id = json_string(&once, "id");

    let finished = tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            let schedules: Value = server.get(SCHEDULES, Some(&admin)).await;
            let items = schedules["items"].as_array().unwrap();
            let item = items.iter().find(|item| item["id"] == id).unwrap();
            if item["completed"] == true {
                let weekly = items.iter().find(|item| item["rule"] == rule).unwrap();
                let cadence: Rule = serde_json::from_value(rule.clone()).unwrap();
                let last = weekly["last_at"].as_i64().unwrap();
                assert_eq!(weekly["next_at"].as_i64(), cadence.next_after(last));
                break item.clone();
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    assert!(finished["last_at"].as_i64().unwrap() >= at);
    assert_eq!(finished["last_status"], "plugin_error");
    assert_eq!(finished["enabled"], false);
    assert!(finished["next_at"].is_null());

    drop(server);
    let restarted = Server::start(&path);
    let admin = restarted.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let error: Value = restarted
        .json(
            Method::POST,
            &format!("{SCHEDULES}/{id}/run"),
            Some(&admin),
            Value::Null,
            StatusCode::NOT_FOUND,
        )
        .await;
    assert_eq!(error["code"], "not_found");
    let schedules: Value = restarted.get(SCHEDULES, Some(&admin)).await;
    assert!(schedules["items"].as_array().unwrap().contains(&finished));
    let next = now_ms() + 600_000;
    let rearmed: Value = restarted.json(
        Method::PATCH,
        &format!("{SCHEDULES}/{id}"),
        Some(&admin),
        json!({"name":"Weather again","plugin_id":"wttr-weather","topic":null,"rule":{"kind":"once","at":next}}),
        StatusCode::OK,
    ).await;
    assert_eq!(rearmed["next_at"], next);
    assert_eq!(rearmed["enabled"], true);
    assert_eq!(rearmed["completed"], false);
    assert_eq!(rearmed["last_at"], finished["last_at"]);
}

async fn subscribe_resource(server: &Server, key: &str, uri: &str) -> reqwest::Response {
    let stream = server
        .request(Method::POST, "/mcp", Some(key))
        .timeout(Duration::from_secs(20))
        .header("Accept", "application/json, text/event-stream")
        .header("Mcp-Method", "subscriptions/listen")
        .header("MCP-Protocol-Version", "2026-07-28")
        .json(
            &json!({"jsonrpc":"2.0","id":12,"method":"subscriptions/listen","params":{
                "_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28",
                         "io.modelcontextprotocol/clientInfo":{"name":"test","version":"1"},
                         "io.modelcontextprotocol/clientCapabilities":{}},
                "notifications":{"resourceSubscriptions":[uri]}
            }}),
        )
        .send()
        .await
        .unwrap();
    if !stream.headers()["content-type"]
        .to_str()
        .unwrap()
        .starts_with("text/event-stream")
    {
        panic!("{}", stream.text().await.unwrap())
    }
    stream
}
async fn resource_update(stream: &mut reqwest::Response, uri: &str, private: &str) {
    let mut data = String::new();
    while !data.contains("notifications/resources/updated") {
        let chunk = stream.chunk().await.unwrap().expect("stream ended");
        data.push_str(&String::from_utf8_lossy(&chunk));
    }
    assert!(data.contains(uri));
    assert!(!data.contains(private));
}

#[cfg(unix)]
#[tokio::test]
async fn shutdown_closes_live_subscriptions_without_cancelling_the_question() {
    let temp = tempfile::tempdir().unwrap();
    let db = temp.path().join("anser.sqlite3");
    let mut server = Server::start(&db);
    let key = Some(BOOTSTRAP_KEY);
    let question: Value = server.json(
        Method::POST, "/v1/interactions", key,
        json!({"recipient":BOOTSTRAP_USER,"title":"Deploy?","mcd":":::buttons\n- [Yes](yes)\n- [No](no)\n:::"}),
        StatusCode::CREATED,
    ).await;
    let path = format!("/v1/interactions/{}", json_string(&question, "id"));
    let mut stream = server
        .request(Method::GET, &format!("{path}/events"), key)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&stream.chunk().await.unwrap().unwrap()).contains("pending"));
    let uri = "anser://interactions/pending";
    let mut subscription = subscribe_resource(&server, BOOTSTRAP_KEY, uri).await;
    resource_update(&mut subscription, uri, "Deploy?").await;
    let agent: Value = server
        .json(
            Method::POST,
            "/v1/api-keys",
            key,
            json!({"name":"worker","scopes":["agent"]}),
            StatusCode::CREATED,
        )
        .await;
    let tasks = "anser://inbox/tasks";
    let mut task_stream = subscribe_resource(&server, json_string(&agent, "token"), tasks).await;
    resource_update(&mut task_stream, tasks, "Deploy?").await;

    assert!(
        Command::new("kill")
            .arg("-TERM")
            .arg(server.child.id().to_string())
            .status()
            .unwrap()
            .success()
    );
    let exit = tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            if let Some(status) = server.child.try_wait().unwrap() {
                break status;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("shutdown blocked by a subscription or worker");
    assert!(exit.success(), "server exited with {exit}");
    assert!(stream.chunk().await.unwrap().is_none());
    subscription.bytes().await.unwrap();
    task_stream.bytes().await.unwrap();
    drop(server);
    let restarted = Server::start(&db);
    let saved: Value = restarted.get(&path, key).await;
    assert_eq!(saved["status"], "pending");
    assert_eq!(saved["id"], question["id"]);
}

#[tokio::test]
async fn mcp_sends_a_durable_interaction_and_wakes_when_only_the_recipient_replies() {
    async fn mcp(server: &Server, key: &str, method: &str, params: Value) -> Value {
        let response = server
            .request(Method::POST, "/mcp", Some(key))
            .header("Accept", "application/json, text/event-stream")
            .json(&json!({"jsonrpc":"2.0","method":method,"id":1,"params":params}))
            .send()
            .await
            .unwrap();
        checked_json(response, StatusCode::OK).await
    }

    let temp = tempfile::tempdir().unwrap();
    let db = temp.path().join("anser.sqlite3");
    let server = Server::start(&db);
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    for name in ["alice", "bob"] {
        let _: Value = server
            .json(
                Method::POST,
                "/v1/users",
                Some(&admin),
                json!({"username":name,"password":ACCOUNT_PASSWORD,"admin":false}),
                StatusCode::CREATED,
            )
            .await;
    }
    let alice = server.login("alice", ACCOUNT_PASSWORD).await;
    let bob = server.login("bob", ACCOUNT_PASSWORD).await;
    let issue = |name, scopes| {
        server.json::<Value>(
            Method::POST,
            "/v1/api-keys",
            Some(&admin),
            json!({"name":name,"scopes":scopes}),
            StatusCode::CREATED,
        )
    };
    let owner = issue("owner", vec!["interact"]).await;
    let owner = json_string(&owner, "token");
    let other = issue("other", vec!["interact"]).await;
    let other = json_string(&other, "token");
    let sender = issue("sender", vec!["send"]).await;
    let sender = json_string(&sender, "token");
    let keys: Value = server
        .get("/v1/api-keys?scope=interact&limit=8", Some(&admin))
        .await;
    let items = keys["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .all(|item| item["scopes"] == json!(["interact"]))
    );
    let _ = issue("cherrystore", vec!["send", "subscribe", "interact"]).await;
    let _: Value = server
        .json(
            Method::POST,
            "/v1/api-keys",
            Some(&admin),
            json!({"name":"dedicated","kind":"mcp","scopes":["interact"]}),
            StatusCode::CREATED,
        )
        .await;
    let dedicated: Value = server
        .get("/v1/api-keys?kind=mcp&limit=1", Some(&admin))
        .await;
    assert_eq!(dedicated["items"][0]["name"], "dedicated");
    assert!(dedicated["next_cursor"].is_null());
    let general: Value = server
        .get("/v1/api-keys?kind=api&scope=interact", Some(&admin))
        .await;
    assert_eq!(general["items"].as_array().unwrap().len(), 3);
    assert!(
        general["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|k| k["name"] == "cherrystore")
    );
    let _: Value = server
        .json(
            Method::POST,
            "/v1/api-keys",
            Some(&admin),
            json!({"name":"bad","kind":"mcp","scopes":["admin"]}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    let settings: Value = server.get("/v1/settings/mcp", Some(&admin)).await;
    assert!(settings["endpoint"].is_null());

    for key in [sender, &admin] {
        let denied = server
            .request(Method::POST, "/mcp", Some(key))
            .send()
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    }
    let denied = server
        .request(Method::POST, "/mcp", Some(owner))
        .header("Origin", "https://other.example")
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    let initialized = mcp(&server, owner, "initialize", json!({
        "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}
    })).await;
    assert_eq!(initialized["result"]["serverInfo"]["name"], "anser");
    let tools = mcp(&server, owner, "tools/list", json!({})).await;
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 5);
    let parameters = json!({"name":"ask_user","arguments":{
        "recipient":"alice","title":"Approve release","body":"Preview is ready",
        "request_key":"build-42","mcd":":::buttons\n- [Approve](yes)\n- [Later](later)\n:::"
    }});
    let asked = mcp(&server, owner, "tools/call", parameters.clone()).await;
    let question = &asked["result"]["structuredContent"];
    assert_eq!(question["status"], "pending");
    let id = json_string(question, "id");
    let receipt = question["inbox_id"].as_i64().unwrap();
    let duplicate = mcp(&server, owner, "tools/call", parameters).await;
    assert_eq!(duplicate["result"]["structuredContent"]["id"], id);
    let own_inbox: Value = server.get("/v1/inbox", Some(&alice)).await;
    assert_eq!(own_inbox["items"].as_array().unwrap().len(), 1);
    assert_eq!(own_inbox["items"][0]["interaction_id"], id);

    let inbox = format!("/v1/inbox/{receipt}/interaction");
    let result_path = format!("/v1/interactions/{id}");
    for (url, credentials) in [(&inbox, bob.as_str()), (&result_path, other)] {
        let denied = server
            .request(Method::GET, url, Some(credentials))
            .send()
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    }
    let form: Value = server.get(&inbox, Some(&alice)).await;
    assert_eq!(form["form"]["buttons"][0]["value"], "yes");
    let unexplained: Value = server
        .json(
            Method::POST,
            &inbox,
            Some(&alice),
            json!({"kind":"action","value":"unlisted"}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    assert_eq!(unexplained["code"], "invalid_request");

    let listed = mcp(&server, owner, "resources/list", json!({})).await;
    let pending = "anser://interactions/pending";
    assert_eq!(listed["result"]["resources"][0]["uri"], pending);
    let uri = format!("anser://interactions/{id}");
    let snapshot = mcp(&server, owner, "resources/read", json!({"uri":pending})).await;
    let data: Value =
        serde_json::from_str(json_string(&snapshot["result"]["contents"][0], "text")).unwrap();
    assert_eq!(data["items"][0]["id"], id);
    let mut changes = subscribe_resource(&server, owner, &uri).await;
    resource_update(&mut changes, &uri, "Approve release").await;
    let wait = mcp(
        &server,
        owner,
        "tools/call",
        json!({"name":"get_interaction","arguments":{"id":id,"wait_seconds":2}}),
    );
    let respond = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        server
            .json::<Value>(
                Method::POST,
                &inbox,
                Some(&alice),
                json!({"kind":"action","value":"yes"}),
                StatusCode::OK,
            )
            .await
    };
    let (read, answer) = tokio::join!(wait, respond);
    assert_eq!(read["result"]["structuredContent"], answer);
    resource_update(&mut changes, &uri, "yes").await;
    let snapshot = mcp(&server, owner, "resources/read", json!({"uri":uri})).await;
    let data: Value =
        serde_json::from_str(json_string(&snapshot["result"]["contents"][0], "text")).unwrap();
    assert_eq!(data, answer);
    drop(changes);
    assert_eq!(answer["status"], "answered");
    let retried: Value = server
        .json(
            Method::POST,
            &inbox,
            Some(&alice),
            json!({"kind":"action","value":"yes"}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(retried, answer);
    let changed: Value = server
        .json(
            Method::POST,
            &inbox,
            Some(&alice),
            json!({"kind":"action","value":"later"}),
            StatusCode::CONFLICT,
        )
        .await;
    assert_eq!(changed["code"], "conflict");

    let structured: Value = server
        .json(
            Method::POST,
            "/v1/interactions",
            Some(owner),
            json!({
                "recipient":"alice","title":"Environment","expires_in_seconds":1,
                "form":{"select":{"name":"env","label":"Environment","submit":"Choose",
                    "options":[{"label":"Preview","value":"preview"}]}}
            }),
            StatusCode::CREATED,
        )
        .await;
    let structured_path = format!("/v1/interactions/{}", json_string(&structured, "id"));
    let expired = mcp(
        &server,
        owner,
        "tools/call",
        json!({"name":"get_interaction","arguments":{
            "id":structured["id"],"wait_seconds":2
        }}),
    )
    .await;
    assert_eq!(expired["result"]["structuredContent"]["status"], "expired");
    drop(server);

    let restarted = Server::start(&db);
    let fetched: Value = restarted.get(&result_path, Some(owner)).await;
    assert_eq!(fetched, answer);
    let expired: Value = restarted.get(&structured_path, Some(owner)).await;
    assert_eq!(expired["status"], "expired");
}

#[tokio::test]
async fn session_lifetime_only_affects_new_sessions_and_persists() {
    const PATH: &str = "/v1/settings/session-lifetime";
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("anser.sqlite3");
    let server = Server::start(&path);
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let default: Value = server.get(PATH, Some(&admin)).await;
    assert_eq!(default, json!({"days":7}));
    paired_sessions(&server, &admin).await;
    for (days, status) in [
        (0, StatusCode::BAD_REQUEST),
        (366, StatusCode::BAD_REQUEST),
        (30, StatusCode::OK),
    ] {
        let _: Value = server
            .json(
                Method::PUT,
                PATH,
                Some(&admin),
                json!({"days":days}),
                status,
            )
            .await;
    }
    drop(server);
    let server = Server::start(&path);
    let saved: Value = server.get(PATH, Some(&admin)).await;
    assert_eq!(saved, json!({"days":30}));
    paired_sessions(&server, &admin).await;
    let list: Value = server.get("/v1/auth/paired-clients", Some(&admin)).await;
    let mut durations: Vec<_> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["expires_at"].as_i64().unwrap() - v["created_at"].as_i64().unwrap())
        .collect();
    durations.sort_unstable();
    assert_eq!(durations, [7, 7, 30, 30].map(|days: i64| days * 86_400_000));
}

#[tokio::test]
async fn history_retention_settings_require_global_admin_and_survive_restart() {
    const SETTINGS: &str = "/v1/settings/history-retention";
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("anser.sqlite3");
    let server = Server::with_environment(&path, "", &[("ANSER_RETENTION_DAYS", "29")]);
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let default: Value = server.get(SETTINGS, Some(&admin)).await;
    assert_eq!(default, json!({"enabled":true,"days":29}));
    for (body, status) in [
        (json!({"enabled":false,"days":0}), StatusCode::BAD_REQUEST),
        (json!({"enabled":false,"days":45}), StatusCode::OK),
    ] {
        let response: Value = server
            .json(Method::PUT, SETTINGS, Some(&admin), body.clone(), status)
            .await;
        if status.is_success() {
            assert_eq!(response, body);
        }
    }
    let private_key: Value = server
        .json(
            Method::POST,
            "/v1/api-keys",
            Some(&admin),
            json!({"name":"test sender","scopes":["send"]}),
            StatusCode::CREATED,
        )
        .await;
    let denied: Value = server
        .json(
            Method::PUT,
            SETTINGS,
            Some(json_string(&private_key, "token")),
            json!({"enabled":true,"days":1}),
            StatusCode::FORBIDDEN,
        )
        .await;
    assert_eq!(denied["code"], "forbidden");
    drop(server);
    let restarted = Server::start(&path);
    let current: Value = restarted.get(SETTINGS, Some(&admin)).await;
    assert_eq!(current, json!({"enabled":false,"days":45}));
}

#[tokio::test]
#[cfg(feature = "openai-tts")]
async fn tts_settings_persist_and_voice_choices_are_discovered_without_revealing_the_key() {
    use axum::{
        Json, Router,
        http::HeaderMap,
        routing::{get, post},
    };
    use tokio::net::TcpListener;
    const SETTINGS: &str = "/v1/plugins/content_transform/openai-tts/config";
    const OPTIONS: &str = "/v1/plugins/content_transform/openai-tts/options/voice";
    const RUN: &str = "/v1/plugins/content_transform/openai-tts/run";
    let upstream = Router::new()
        .route("/v1/models", get(|headers: HeaderMap| async move {
            assert_eq!(headers["authorization"], "Bearer fixture-tts-settings-key");
            Json(json!({"data":[{"id":"tts-1"},{"id":"tts-1-hd"},{"id":"tts-1-alloy"},{"id":"tts-1-cedar"},{"id":"gpt-4o"}]}))
        }))
        .route("/v1/audio/speech", post(|headers: HeaderMap, Json(input): Json<Value>| async move {
            assert_eq!(headers["authorization"], "Bearer fixture-tts-settings-key");
            assert_eq!(input["voice"], "cedar");
            ([( "content-type", "audio/mpeg")], "ID3fixture-audio")
        }));
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let provider = format!("http://{}", listener.local_addr().unwrap());
    let provider_task = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("settings.sqlite");
    let server = Server::start(&path);
    let admin = Some(BOOTSTRAP_KEY);
    let no_auth = server
        .request(Method::GET, SETTINGS, None)
        .send()
        .await
        .unwrap();
    assert_eq!(no_auth.status(), StatusCode::UNAUTHORIZED);
    let empty: Value = server.get(SETTINGS, admin).await;
    assert_eq!(
        empty,
        json!({"config":{},"revision":null,"saved_credentials":[]})
    );
    let config = json!({"server_url":provider,"api_key":"fixture-tts-settings-key","model":"tts-1","voice":"cedar","audio_retention_days":14});
    let saved: Value = server
        .json(
            Method::PUT,
            SETTINGS,
            admin,
            json!({"config":config}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(saved["saved_credentials"], json!(["api_key"]));
    assert!(saved["config"]["api_key"].is_null());
    assert_eq!(saved["config"]["audio_retention_days"], 14);
    let _: Value = server
        .json(
            Method::PUT,
            SETTINGS,
            admin,
            json!({"config":config}),
            StatusCode::CONFLICT,
        )
        .await;
    drop(server);
    let server = Server::start(&path);
    let persisted: Value = server.get(SETTINGS, admin).await;
    assert_eq!(persisted, saved);
    let draft = json!({"server_url":provider,"model":"tts-1"});
    let options: Value = server
        .json(
            Method::POST,
            OPTIONS,
            admin,
            json!({"config":draft,"config_revision":saved["revision"]}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(
        options["items"],
        json!([{"value":"alloy","label":"alloy"},{"value":"cedar","label":"cedar"}])
    );
    let result: Value = server
        .json(
            Method::POST,
            RUN,
            admin,
            json!({"message":{"body":"Test saved TTS settings"}}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(result["artifacts"][0]["content_type"], "audio/mpeg");
    let moved =
        json!({"server_url":"https://different.example.org","model":"tts-1","voice":"cedar"});
    let _: Value = server
        .json(
            Method::PUT,
            SETTINGS,
            admin,
            json!({"config":moved,"config_revision":saved["revision"]}),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    assert_eq!(server.get::<Value>(SETTINGS, admin).await, saved);
    assert!(
        !std::fs::read(path)
            .unwrap()
            .windows(b"fixture-tts-settings-key".len())
            .any(|value| value == b"fixture-tts-settings-key")
    );
    provider_task.abort();
}

#[tokio::test]
async fn speech_delivery_reuses_audio_for_inbox_and_topic_links() {
    use axum::Router;
    use axum::routing::post;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;

    let provider_calls = Arc::new(AtomicUsize::new(0));
    let count = provider_calls.clone();
    let provider = Router::new().route(
        "/v1/audio/speech",
        post(
            move |headers: axum::http::HeaderMap, axum::Json(input): axum::Json<Value>| {
                let count = count.clone();
                async move {
                    assert_eq!(headers["authorization"], "Bearer fixture-provider");
                    assert_eq!(input["response_format"], "mp3");
                    assert_eq!(input["model"], "tts-1");
                    assert_eq!(input["voice"], "alloy");
                    count.fetch_add(1, Ordering::SeqCst);
                    ([("content-type", "audio/mpeg")], "ID3fixture-mp3")
                }
            },
        ),
    );
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let provider_url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, provider).await.unwrap() });

    let temp = tempfile::tempdir().unwrap();
    let database = temp.path().join("speech.sqlite");
    let server = Server::with_environment(
        &database,
        "",
        &[("ANSER_PUBLIC_URL", "https://notify.example.test")],
    );
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let _: Value = server
        .json(
            Method::POST,
            "/v1/users",
            Some(&admin),
            json!({"username":"alice","password":ACCOUNT_PASSWORD,"admin":false}),
            StatusCode::CREATED,
        )
        .await;
    let alice = server.login("alice", ACCOUNT_PASSWORD).await;
    let payload = json!({
        "config":{"server_url":provider_url,"api_key":"fixture-provider","model":"tts-1","voice":"alloy","response_format":"wav","audio_retention_days":1},
        "message":{"title":"Hello","body":"Your build is ready."},
        "destination":{"kind":"inbox","username":"alice"}
    });
    let denied = server
        .request(Method::POST, "/v1/speech/send", Some(&alice))
        .json(&payload)
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    let send = |payload: Value, key: &str| {
        server
            .request(Method::POST, "/v1/speech/send", Some(&admin))
            .header("Idempotency-Key", key)
            .json(&payload)
    };
    let mut unknown = payload.clone();
    unknown["destination"] = json!({"kind":"route","name":"missing"});
    assert_eq!(
        send(unknown, "missing-route")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(provider_calls.load(Ordering::SeqCst), 0);
    let first: Value = checked_json(
        send(payload.clone(), "voice-42").send().await.unwrap(),
        StatusCode::CREATED,
    )
    .await;
    let second: Value = checked_json(
        send(payload.clone(), "voice-42").send().await.unwrap(),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(first, second);
    assert_eq!(provider_calls.load(Ordering::SeqCst), 1);
    let admin_items: Value = server.get("/v1/inbox", Some(&admin)).await;
    assert_eq!(admin_items["items"].as_array().unwrap().len(), 0);
    let inbox: Value = server.get("/v1/inbox", Some(&alice)).await;
    assert_eq!(inbox["items"].as_array().unwrap().len(), 1);
    assert_eq!(inbox["items"][0]["body"], "Your build is ready.");
    let audio_path = inbox["items"][0]["audio_path"].as_str().unwrap().to_owned();
    let inbox_detail: Value = server
        .get(
            &format!("/v1/messages/{}", first["message_id"].as_str().unwrap()),
            Some(&admin),
        )
        .await;
    assert_eq!(inbox_detail["audio_path"], audio_path);
    let audio = server
        .request(Method::GET, &audio_path, None)
        .header("Range", "bytes=0-2")
        .send()
        .await
        .unwrap();
    assert_eq!(audio.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(audio.headers()["content-type"], "audio/mpeg");
    assert!(
        audio.headers()["cache-control"]
            .to_str()
            .unwrap()
            .contains("no-store")
    );
    assert_eq!(audio.bytes().await.unwrap(), "ID3");

    let _: Value = server
        .json(
            Method::POST,
            "/v1/topics",
            Some(&admin),
            json!({"name":"speech"}),
            StatusCode::CREATED,
        )
        .await;
    let _: Value = server
        .json(
            Method::POST,
            "/v1/topics/speech/subscriptions",
            Some(&alice),
            json!({"subscriber_ref":"alice"}),
            StatusCode::CREATED,
        )
        .await;
    let mut announcement = payload.clone();
    announcement["destination"] = json!({"kind":"topic","name":"speech"});
    announcement["config"]
        .as_object_mut()
        .unwrap()
        .remove("audio_retention_days");
    let published: Value = checked_json(
        send(announcement, "voice-43").send().await.unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
    let detail: Value = server
        .get(
            &format!("/v1/messages/{}", published["message_id"].as_str().unwrap()),
            Some(&admin),
        )
        .await;
    assert!(
        detail["message"]["body"]
            .as_str()
            .unwrap()
            .starts_with("https://notify.example.test/v1/speech/audio/")
    );
    let inbox: Value = server.get("/v1/inbox", Some(&alice)).await;
    assert_eq!(inbox["items"].as_array().unwrap().len(), 2);
    let path = inbox["items"][1]["audio_path"].as_str().unwrap();
    assert_eq!(
        detail["message"]["url"],
        format!("https://notify.example.test{path}")
    );
    assert_eq!(detail["audio_path"], path);
    assert_ne!(path, audio_path);
    assert_eq!(provider_calls.load(Ordering::SeqCst), 2);
    let _: Value = server
        .json(
            Method::PUT,
            "/v1/plugins/content_transform/openai-tts/config",
            Some(&admin),
            json!({"config": {
                "server_url":provider_url, "api_key":"fixture-provider", "model":"tts-1",
                "voice":"alloy", "audio_retention_days":1, "audio_play_limit":2
            }}),
            StatusCode::OK,
        )
        .await;
    let normal_publish = json!({"speech":true,"title":"Saved model","body":"Saved voice"});
    let denied = server
        .request(Method::POST, "/v1/topics/speech/publish", Some(&alice))
        .json(&normal_publish)
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    for expected in [3, 3] {
        let published: Value = checked_json(
            server
                .request(Method::POST, "/v1/topics/speech/publish", Some(&admin))
                .header("Idempotency-Key", "normal-voice")
                .json(&normal_publish)
                .send()
                .await
                .unwrap(),
            StatusCode::ACCEPTED,
        )
        .await;
        let detail: Value = server
            .get(
                &format!("/v1/messages/{}", published["message_id"].as_str().unwrap()),
                Some(&admin),
            )
            .await;
        assert!(detail["audio_path"].as_str().is_some());
        assert_eq!(provider_calls.load(Ordering::SeqCst), expected);
    }
    #[cfg(feature = "ntfy")]
    {
        let account: Value = server.json(Method::POST,"/v1/accounts",Some(&admin),
            json!({"name":"Voice receiver","channel":"ntfy","config":{"server_url":provider_url,"topic":"speech"}}),StatusCode::CREATED).await;
        let _: Value = server
            .json(
                Method::POST,
                "/v1/routes",
                Some(&admin),
                json!({"name":"night","policy":{"targets":[{"account_id":account["id"]}]}}),
                StatusCode::CREATED,
            )
            .await;
        let mut routed = payload;
        routed["destination"] = json!({"kind":"route","name":"night"});
        let receipt: Value = checked_json(
            send(routed, "night-voice").send().await.unwrap(),
            StatusCode::ACCEPTED,
        )
        .await;
        let detail: Value = server
            .get(
                &format!("/v1/messages/{}", json_string(&receipt, "message_id")),
                Some(&admin),
            )
            .await;
        assert_eq!(detail["deliveries"][0]["account_id"], account["id"]);
        assert!(detail["audio_path"].is_string());
    }
    let before = provider_calls.load(Ordering::SeqCst);
    let me: Value = server.get("/v1/auth/me", Some(&admin)).await;
    let other: Value = server.get("/v1/auth/me", Some(&alice)).await;
    let target =
        json!({"channel":"inbox","inbox_users":[me["id"],other["id"]],"inbox_speech":true});
    let _: Value = server
        .json(
            Method::POST,
            "/v1/routes",
            Some(&admin),
            json!({"name":"voice","policy":{"targets":[target,{"channel":"inbox","inbox_users":[me["id"]],"inbox_speech":true}]}}),
            StatusCode::CREATED,
        )
        .await;
    let _: Value = server
        .json(
            Method::POST,
            "/v1/send",
            Some(&admin),
            json!({"body":"not allowed","channels":[target]}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    let routed: Value = server
        .json(
            Method::POST,
            "/v1/routes/voice/send?wait=true&timeout_ms=5000",
            Some(&admin),
            json!({"body":"Automatic voice"}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(routed["status"], "success");
    let detail: Value = server
        .get(
            &format!("/v1/messages/{}", json_string(&routed, "message_id")),
            Some(&admin),
        )
        .await;
    assert_eq!(detail["inbox_deliveries"], 2);
    assert!(detail["audio_path"].is_string());
    for token in [&admin, &alice] {
        let inbox: Value = server.get("/v1/inbox", Some(token)).await;
        assert!(
            inbox["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["body"] == "Automatic voice" && m["audio_path"] == detail["audio_path"])
        );
    }
    assert_eq!(provider_calls.load(Ordering::SeqCst), before + 1);
    let media = detail["audio_path"].as_str().unwrap();
    for expected in [StatusCode::OK, StatusCode::NOT_FOUND] {
        assert_eq!(
            server
                .request(Method::GET, media, None)
                .header("Range", "bytes=0-2")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::PARTIAL_CONTENT
        );
        assert_eq!(
            server
                .request(Method::POST, &format!("{media}/played"), None)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            server
                .request(Method::GET, media, None)
                .send()
                .await
                .unwrap()
                .status(),
            expected
        );
    }
    let _: Value = server
        .json(
            Method::POST,
            "/v1/inbox/send",
            Some(&admin),
            json!({"body":"Group","recipient":[BOOTSTRAP_USER,"alice"]}),
            StatusCode::CREATED,
        )
        .await;
    drop(server);

    let restarted = Server::start(&database);
    let audio = restarted
        .request(Method::GET, &audio_path, None)
        .send()
        .await
        .unwrap();
    assert_eq!(audio.status(), StatusCode::OK);
    assert_eq!(audio.bytes().await.unwrap(), "ID3fixture-mp3");

    const DAY: i64 = 86_400_000;
    let now = anser_store::now_ms();
    let store = anser_store::Store::open(&database).await.unwrap();
    store.maintain(now + 2 * DAY, 30 * DAY).await.unwrap();
    let expired = restarted
        .request(Method::GET, &audio_path, None)
        .send()
        .await
        .unwrap();
    assert_eq!(expired.status(), StatusCode::NOT_FOUND);
    let live = restarted
        .request(Method::GET, path, None)
        .send()
        .await
        .unwrap();
    assert_eq!(live.status(), StatusCode::OK);
    let inbox: Value = restarted.get("/v1/inbox", Some(&alice)).await;
    let personal = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["body"] == "Your build is ready.")
        .unwrap();
    assert!(personal["audio_path"].is_null());
    store.maintain(now + 8 * DAY, 30 * DAY).await.unwrap();
    let expired = restarted
        .request(Method::GET, path, None)
        .send()
        .await
        .unwrap();
    assert_eq!(expired.status(), StatusCode::NOT_FOUND);
    task.abort();
}

#[tokio::test]
async fn deleting_delivery_history_preserves_native_inbox_and_idempotent_receipt() {
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("anser.sqlite3"));
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    server
        .json::<Value>(
            Method::POST,
            "/v1/users",
            Some(&admin),
            json!({"username":"reader","password":ACCOUNT_PASSWORD}),
            StatusCode::CREATED,
        )
        .await;
    let member = server.login("reader", ACCOUNT_PASSWORD).await;
    let restricted: Value = server
        .json(
            Method::POST,
            "/v1/api-keys",
            Some(&admin),
            json!({"name":"restricted","scopes":["admin"],"topic_prefix":"alerts"}),
            StatusCode::CREATED,
        )
        .await;
    let send = || {
        server
            .request(Method::POST, "/v1/inbox/send", Some(&admin))
            .header("Idempotency-Key", "history-test")
            .json(&json!({"recipient":"reader","body":"Preserve this notification"}))
            .send()
    };
    let receipt: Value = checked_json(send().await.unwrap(), StatusCode::CREATED).await;
    let id = json_string(&receipt, "message_id");
    let detail_path = format!("/v1/messages/{id}");
    let history_path = format!("{detail_path}/history");
    for token in [&member, json_string(&restricted, "token")] {
        assert_eq!(
            server
                .request(Method::DELETE, &history_path, Some(token))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    let before: Value = server.get("/v1/messages", Some(&admin)).await;
    assert!(
        before["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == id)
    );
    assert_eq!(
        server
            .request(Method::DELETE, &history_path, Some(&admin))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    let after: Value = server.get("/v1/messages", Some(&admin)).await;
    assert!(
        !after["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == id)
    );
    let detail: Value = server.get(&detail_path, Some(&admin)).await;
    assert_eq!(detail["history_deleted"], true);
    assert_eq!(detail["deliveries"], json!([]));
    let retry: Value = checked_json(send().await.unwrap(), StatusCode::CREATED).await;
    assert_eq!(receipt, retry);
    let inbox: Value = server.get("/v1/inbox", Some(&member)).await;
    assert_eq!(inbox["items"].as_array().unwrap().len(), 1);
    assert_eq!(inbox["items"][0]["id"], receipt["id"]);
}

#[tokio::test]
async fn administrators_manage_paired_clients_independently_of_password_sessions() {
    const CLIENTS: &str = "/v1/auth/paired-clients";
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("anser.sqlite3"));
    let user: Value = server
        .json(
            Method::POST,
            "/v1/users",
            Some(BOOTSTRAP_KEY),
            json!({"username":"pilot","password":ACCOUNT_PASSWORD}),
            StatusCode::CREATED,
        )
        .await;
    let password_session = server.login("pilot", ACCOUNT_PASSWORD).await;
    let _: Value = server
        .json(
            Method::PUT,
            "/v1/settings/session-lifetime",
            Some(&password_session),
            json!({"days":365}),
            StatusCode::FORBIDDEN,
        )
        .await;
    let issue = |token: &str, name: &str| {
        server
            .request(Method::POST, "/v1/auth/pair", Some(token))
            .json(&json!({"server":server.url("/"), "name":name}))
            .send()
    };
    let code = |link: &Value| {
        reqwest::Url::parse(json_string(link, "url"))
            .unwrap()
            .query_pairs()
            .find_map(|(k, v)| (k == "code").then_some(v.into_owned()))
            .unwrap()
    };
    let exchange = |code: String| {
        server
            .request(Method::POST, "/v1/auth/pair/exchange", None)
            .json(&json!({"code":code, "name":"Client name"}))
            .send()
    };

    let issued: Value = checked_json(
        issue(&password_session, "Desk").await.unwrap(),
        StatusCode::OK,
    )
    .await;
    let before: Value = server.get(CLIENTS, Some(BOOTSTRAP_KEY)).await;
    assert_eq!(before["items"], json!([]));
    let (a, b) = tokio::join!(exchange(code(&issued)), exchange(code(&issued)));
    let mut responses = [a.unwrap(), b.unwrap()];
    responses.sort_by_key(Response::status);
    let [accepted, duplicate] = responses;
    assert_eq!(duplicate.status(), StatusCode::UNAUTHORIZED);
    let session: Value = checked_json(accepted, StatusCode::OK).await;
    let paired = json_string(&session, "token");
    // Registration is committed before the client loads any workspace data.
    let registered: Value = server.get(CLIENTS, Some(BOOTSTRAP_KEY)).await;
    let entries = registered["items"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["id"], paired.split_once('.').unwrap().0);
    assert_eq!(entries[0]["name"], "Desk");
    assert_eq!(entries[0]["last_used_at"], Value::Null);

    let _: Value = server.get("/v1/auth/me", Some(paired)).await;
    let outstanding: Value =
        checked_json(issue(paired, "Phone").await.unwrap(), StatusCode::OK).await;
    let listed: Value = server
        .get(&format!("{CLIENTS}?limit=1"), Some(BOOTSTRAP_KEY))
        .await;
    let items = listed["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    let client = &items[0];
    assert_eq!(client["name"], "Desk");
    assert_eq!(client["user_id"], user["id"]);
    assert_eq!(client["username"], "pilot");
    assert_eq!(client["enabled"], true);
    assert!(client["last_used_at"].is_i64());
    assert!(client["expires_at"].as_i64().unwrap() > client["created_at"].as_i64().unwrap());
    assert!(client.get("token").is_none());
    assert!(client.get("token_hash").is_none());
    let client_path = format!("{CLIENTS}/{}", json_string(client, "id"));
    let scoped: Value = server
        .json(
            Method::POST,
            "/v1/api-keys",
            Some(BOOTSTRAP_KEY),
            json!({"name":"scoped","scopes":["admin"],"topic_prefix":"team"}),
            StatusCode::CREATED,
        )
        .await;
    for token in [password_session.as_str(), json_string(&scoped, "token")] {
        for (method, path) in [
            (Method::GET, CLIENTS),
            (Method::PATCH, client_path.as_str()),
            (Method::DELETE, client_path.as_str()),
        ] {
            let response = server
                .request(method, path, Some(token))
                .json(&json!({"name":"Changed"}))
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
    }
    for (name, status) in [
        ("   ", StatusCode::BAD_REQUEST),
        ("Desk\nphone", StatusCode::BAD_REQUEST),
        ("  工作电脑  ", StatusCode::NO_CONTENT),
    ] {
        assert_eq!(
            server
                .request(Method::PATCH, &client_path, Some(BOOTSTRAP_KEY))
                .json(&json!({"name":name}))
                .send()
                .await
                .unwrap()
                .status(),
            status
        );
    }
    let renamed: Value = server.get(CLIENTS, Some(BOOTSTRAP_KEY)).await;
    assert_eq!(renamed["items"][0]["name"], "工作电脑");
    let ordinary_session_id = password_session.split_once('.').unwrap().0;
    assert_eq!(
        server
            .request(
                Method::DELETE,
                &format!("{CLIENTS}/{ordinary_session_id}"),
                Some(BOOTSTRAP_KEY)
            )
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    let pending_poll = tokio::spawn(
        server
            .request(Method::GET, "/v1/inbox?wait=true&cursor=0", Some(paired))
            .send(),
    );
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(
        server
            .request(Method::DELETE, &client_path, Some(BOOTSTRAP_KEY))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        server
            .request(Method::GET, "/v1/auth/me", Some(paired))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        exchange(code(&outstanding)).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let me: Value = server.get("/v1/auth/me", Some(&password_session)).await;
    assert_eq!(me["id"], user["id"]);
    let poll_response = tokio::time::timeout(std::time::Duration::from_secs(3), pending_poll)
        .await
        .expect("revocation wakes the inbox poll")
        .unwrap()
        .unwrap();
    assert_eq!(poll_response.status(), StatusCode::UNAUTHORIZED);
    let revoked: Value = server.get(CLIENTS, Some(BOOTSTRAP_KEY)).await;
    assert_eq!(revoked["items"][0]["enabled"], false);
}

#[cfg(feature = "neutts")]
#[tokio::test]
async fn neutts_settings_choose_local_speech_without_cloud_fallback() {
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("speech.sqlite"));
    let admin = Some(BOOTSTRAP_KEY);
    let path = "/v1/plugins/content_transform/neutts";
    let config = json!({"voice":"hao","default_speech":true,"audio_retention_days":3});
    let saved: Value = server
        .json(
            Method::PUT,
            &format!("{path}/config"),
            admin,
            json!({"config":config}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(saved["config"], config);
    let _: Value = server
        .json(
            Method::POST,
            &format!("{path}/download"),
            None,
            json!({"voice":"hao"}),
            StatusCode::UNAUTHORIZED,
        )
        .await;
    let invalid: Value = server
        .json(
            Method::POST,
            &format!("{path}/download"),
            admin,
            json!({"voice":"../bad"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    assert_eq!(invalid["details"]["provider_code"], "neutts_config");
    let input =
        json!({"message":{"body":"测试"},"destination":{"kind":"inbox","username":BOOTSTRAP_USER}});
    let failed: Value = server
        .json(
            Method::POST,
            "/v1/speech/send",
            admin,
            input.clone(),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    assert_eq!(failed["details"]["provider_code"], "neutts_runtime");
    let mut explicit = input;
    explicit["provider"] = json!("neutts");
    explicit["config"] = json!({"voice":"mei"});
    explicit["message"]["body"] = json!("a".repeat(257));
    let failed: Value = server
        .json(
            Method::POST,
            "/v1/speech/send",
            admin,
            explicit,
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    assert_eq!(failed["details"]["provider_code"], "neutts_input");
}

#[cfg(feature = "neutts")]
#[tokio::test]
#[ignore = "requires official ANSER_NEUTTS_RUNTIME and an exclusive NEUTTS_CACHE_DIR (downloads missing files)"]
async fn neutts_download_and_send_an_inbox_prompt() {
    let temp = tempfile::tempdir().unwrap();
    let runtime = std::env::var("ANSER_NEUTTS_RUNTIME").unwrap();
    let cache = std::env::var("NEUTTS_CACHE_DIR").unwrap();
    let mut server = Server::with_environment(
        &temp.path().join("speech.sqlite"),
        "",
        &[
            ("ANSER_NEUTTS_RUNTIME", &runtime),
            ("NEUTTS_CACHE_DIR", &cache),
        ],
    );
    server.client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(420))
        .build()
        .unwrap();
    let admin = Some(BOOTSTRAP_KEY);
    let verified: Value = server
        .json(
            Method::POST,
            "/v1/plugins/content_transform/neutts/download",
            admin,
            json!({"voice":"wei"}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(verified["verified"], true);
    let _: Value = server
        .json(
            Method::PUT,
            "/v1/plugins/content_transform/neutts/config",
            admin,
            json!({"config":{"voice":"wei","default_speech":true}}),
            StatusCode::OK,
        )
        .await;
    let receipt: Value = server.json(Method::POST,"/v1/speech/send",admin,json!({"message":{"body":"你好，构建已完成。"},"destination":{"kind":"inbox","username":BOOTSTRAP_USER}}),StatusCode::CREATED).await;
    assert_eq!(receipt["status"], "success");
}
#[cfg(feature = "neutts")]
#[tokio::test]
async fn custom_voices_require_admin_and_protect_the_saved_voice() {
    let temp = tempfile::tempdir().unwrap();
    let id = "clone-0123456789abcdef0123456789abcdef";
    let dir = temp.path().join("anser-voices").join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("voice.mtv"), b"fixture").unwrap();
    std::fs::write(
        dir.join("voice.json"),
        r#"{"language":"zh","name":"演示","transcript":"private"}"#,
    )
    .unwrap();
    let server = Server::with_environment(
        &temp.path().join("voices.sqlite"),
        "",
        &[("NEUTTS_CACHE_DIR", temp.path().to_str().unwrap())],
    );
    let path = "/v1/plugins/content_transform/neutts/voices";
    let item = format!("{path}/{id}");
    let config = "/v1/plugins/content_transform/neutts/config";
    let admin = Some(BOOTSTRAP_KEY);
    let _: Value = server
        .json(
            Method::GET,
            path,
            None,
            Value::Null,
            StatusCode::UNAUTHORIZED,
        )
        .await;
    let _:Value=server.json(Method::POST,path,admin,json!({"name":"test","consent":false,"language":"zh","transcript":"speech","pcm_base64":""}),StatusCode::UNPROCESSABLE_ENTITY).await;
    let _: Value = server
        .json(
            Method::PATCH,
            &item,
            admin,
            json!({"name":"新名字"}),
            StatusCode::OK,
        )
        .await;
    let list: Value = server
        .json(Method::GET, path, admin, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(
        list,
        json!({"items":[{"name":"新名字","id":id,"language":"zh"}]})
    );
    let plugins: Value = server
        .json(
            Method::GET,
            "/v1/plugins",
            admin,
            Value::Null,
            StatusCode::OK,
        )
        .await;
    let plugin = plugins["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "neutts")
        .unwrap();
    assert!(
        plugin["config_schema"]["properties"]["voice"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!(id))
    );
    let saved: Value = server
        .json(
            Method::PUT,
            config,
            admin,
            json!({"config":{"voice":id}}),
            StatusCode::OK,
        )
        .await;
    let _: Value = server
        .json(
            Method::DELETE,
            &item,
            admin,
            Value::Null,
            StatusCode::CONFLICT,
        )
        .await;
    let _: Value = server
        .json(
            Method::PUT,
            config,
            admin,
            json!({"config":{"voice":"mei"},"config_revision":saved["revision"]}),
            StatusCode::OK,
        )
        .await;
    let _: Value = server
        .json(Method::DELETE, &item, admin, Value::Null, StatusCode::OK)
        .await;
    assert!(!dir.exists());
    let _: Value = server
        .json(
            Method::DELETE,
            &format!("{path}/wei"),
            admin,
            Value::Null,
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
}

#[tokio::test]
async fn agent_inbox_stream_poll_batch_and_fencing() {
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("anser.sqlite3"));
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let issue = |name| {
        server.json::<Value>(
            Method::POST,
            "/v1/api-keys",
            Some(&admin),
            json!({"name":name,"scopes":["agent"]}),
            StatusCode::CREATED,
        )
    };
    let a = issue("a").await;
    let b = issue("b").await;
    let a = json_string(&a, "token");
    let b = json_string(&b, "token");
    let aid = &a[..32];
    let bid = &b[..32];
    let uri = "anser://inbox/tasks";
    let mut stream = subscribe_resource(&server, a, uri).await;
    async fn invalidation(stream: &mut reqwest::Response) {
        resource_update(stream, "anser://inbox/tasks", "secret task").await;
    }
    invalidation(&mut stream).await;
    let post = |ids: Value| {
        server
            .request(Method::POST, "/v1/agent-tasks", Some(&admin))
            .header("Idempotency-Key", "test-batch")
            .json(&json!({"agent_ids":ids,"title":"secret task"}))
            .send()
    };
    assert_eq!(
        post(json!([aid, "zzz"])).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    let empty: Value = server.get("/v1/agent-tasks", Some(a)).await;
    assert_eq!(empty["items"], json!([]));
    let poll = server
        .request(Method::GET, "/v1/agent-tasks?wait_seconds=10", Some(b))
        .send();
    let (page, assigned) = tokio::join!(poll, async {
        tokio::time::sleep(Duration::from_millis(150)).await;
        post(json!([aid, bid, aid])).await.unwrap()
    });
    let tasks: Value = checked_json(assigned, StatusCode::CREATED).await;
    assert_eq!(tasks.as_array().unwrap().len(), 2);
    let page: Value = checked_json(page.unwrap(), StatusCode::OK).await;
    assert_eq!(page["items"][0]["agent_id"], bid);
    invalidation(&mut stream).await;
    let retry: Value =
        checked_json(post(json!([bid, aid])).await.unwrap(), StatusCode::CREATED).await;
    assert_eq!(retry, tasks);
    assert_eq!(
        post(json!([bid])).await.unwrap().status(),
        StatusCode::CONFLICT
    );
    let read: Value = checked_json(
        server
            .request(Method::POST, "/mcp", Some(a))
            .header("Accept", "application/json, text/event-stream")
            .json(&json!({"jsonrpc":"2.0","id":13,"method":"resources/read","params":{"uri":uri}}))
            .send()
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    let own: Value =
        serde_json::from_str(read["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(own["items"].as_array().unwrap().len(), 1);
    assert_eq!(own["items"][0]["agent_id"], aid);
    let id = &own["items"][0]["id"];
    let claim = |token| {
        server
            .request(Method::POST, "/v1/agent-tasks/claim", Some(token))
            .json(&json!({"id":id}))
            .send()
    };
    assert_eq!(claim(b).await.unwrap().status(), StatusCode::NOT_FOUND);
    let (x, y) = tokio::join!(claim(a), claim(a));
    let (mut x, mut y) = (x.unwrap(), y.unwrap());
    if !x.status().is_success() {
        std::mem::swap(&mut x, &mut y)
    }
    assert_eq!(y.status(), StatusCode::NOT_FOUND);
    let granted: Value = checked_json(x, StatusCode::OK).await;
    let cancel = format!("/v1/agent-tasks/{}/cancel", id.as_str().unwrap());
    assert!(
        server
            .request(Method::POST, &cancel, Some(&admin))
            .send()
            .await
            .unwrap()
            .status()
            .is_success()
    );
    let _: Value = server
        .json(
            Method::POST,
            "/v1/agent-tasks/report",
            Some(a),
            json!({"id":id,"lease":granted["lease"],"status":"completed"}),
            StatusCode::NOT_FOUND,
        )
        .await;

    let keys: Value = server.get("/v1/api-keys?scope=agent", Some(&admin)).await;
    assert!(
        keys["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|k| k["id"] == aid && k["subscribed"] == true)
    );
    let history: Value = server.get("/v1/agent-tasks?limit=1", Some(&admin)).await;
    assert_eq!(history["items"].as_array().unwrap().len(), 1);
    let rotate = format!("/v1/api-keys/{aid}/rotate");
    assert_eq!(
        server
            .request(Method::POST, &rotate, Some(&admin))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    tokio::time::timeout(Duration::from_secs(7), async {
        while let Ok(Some(_)) = stream.chunk().await {}
    })
    .await
    .unwrap();
    assert_eq!(
        server
            .request(Method::GET, "/v1/agent-tasks", Some(a))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
}

async fn paired_sessions(server: &Server, admin: &str) -> Vec<String> {
    let mut sessions = vec![];
    for name in ["Laptop", "Phone"] {
        let link: Value = server
            .json(
                Method::POST,
                "/v1/auth/pair",
                Some(admin),
                json!({"server":server.url("/")}),
                StatusCode::OK,
            )
            .await;
        let code = reqwest::Url::parse(json_string(&link, "url"))
            .unwrap()
            .query_pairs()
            .find_map(|(k, v)| (k == "code").then_some(v.into_owned()))
            .unwrap();
        let session: Value = server
            .json(
                Method::POST,
                "/v1/auth/pair/exchange",
                None,
                json!({"code":code,"name":name}),
                StatusCode::OK,
            )
            .await;
        sessions.push(json_string(&session, "token").to_owned());
    }
    sessions
}

#[tokio::test]
async fn device_groups_expand_once_and_follow_membership() {
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("anser.sqlite3"));
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let sessions = paired_sessions(&server, &admin).await;
    let a = &sessions[0][..32];
    let b = &sessions[1][..32];
    let groups = "/v1/auth/device-groups";
    let create = |name: &str| json!({"name":name,"clients":[a,b]});
    let first: Value = server
        .json(
            Method::POST,
            groups,
            Some(&admin),
            create("office"),
            StatusCode::CREATED,
        )
        .await;
    let second: Value = server
        .json(
            Method::POST,
            groups,
            Some(&admin),
            create("on-call"),
            StatusCode::CREATED,
        )
        .await;
    let id = json_string(&first, "id");
    let path = format!("{groups}/{id}");
    let list: Value = server.get(groups, Some(&admin)).await;
    assert_eq!(list["items"][0]["active"], 2);
    let _: Value = server
        .json(
            Method::POST,
            groups,
            Some(&admin),
            json!({"name":"nested","clients":[id]}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    let send = json!({"recipient":{"clients":[a,id,second["id"]]},"body":"only once"});
    let receipt: Value = server
        .json(
            Method::POST,
            "/v1/inbox/send",
            Some(&admin),
            send,
            StatusCode::CREATED,
        )
        .await;
    let detail: Value = server
        .get(
            &format!("/v1/messages/{}", json_string(&receipt, "message_id")),
            Some(&admin),
        )
        .await;
    assert_eq!(detail["inbox_deliveries"], 2);
    let _:Value=server.json(Method::POST,"/v1/routes",Some(&admin),json!({"name":"office","policy":{"targets":[{"channel":"inbox","inbox_clients":[id]}]}}),StatusCode::CREATED).await;
    assert_eq!(
        server
            .request(Method::DELETE, &format!("{path}?revision=1"), Some(&admin))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    for status in [StatusCode::NO_CONTENT, StatusCode::CONFLICT] {
        assert_eq!(
            server
                .request(Method::PUT, &path, Some(&admin))
                .json(&json!({"name":"desk","clients":[b],"revision":1}))
                .send()
                .await
                .unwrap()
                .status(),
            status
        );
    }
    let route: Value = server
        .json(
            Method::POST,
            "/v1/routes/office/send?wait=true&timeout_ms=5000",
            Some(&admin),
            json!({"body":"new members"}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(route["status"], "success");
    for (token, count) in [(&sessions[0], 1), (&sessions[1], 2), (&admin, 0)] {
        let inbox: Value = server.get("/v1/inbox", Some(token)).await;
        assert_eq!(inbox["items"].as_array().unwrap().len(), count);
    }
    assert_eq!(
        server
            .request(
                Method::DELETE,
                &format!("/v1/auth/paired-clients/{b}"),
                Some(&admin)
            )
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    let _: Value = server
        .json(
            Method::POST,
            "/v1/inbox/send",
            Some(&admin),
            json!({"recipient":{"clients":[id,a]},"body":"no partial delivery"}),
            StatusCode::NOT_FOUND,
        )
        .await;
    let _: Value = server
        .json(
            Method::POST,
            "/v1/inbox/send",
            Some(&admin),
            json!({"recipient":{"clients":[second["id"]]},"body":"remaining members"}),
            StatusCode::CREATED,
        )
        .await;
    let inbox: Value = server.get("/v1/inbox", Some(&sessions[0])).await;
    assert_eq!(inbox["items"].as_array().unwrap().len(), 2);
    assert_eq!(
        server
            .request(
                Method::DELETE,
                &format!("{groups}/{}?revision=1", json_string(&second, "id")),
                Some(&admin)
            )
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn paired_device_delivery_does_not_broadcast_to_sibling_sessions() {
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("anser.sqlite3"));
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let sessions = paired_sessions(&server, &admin).await;
    let id = &sessions[0][..32];
    let clients: Value = server.get("/v1/auth/paired-clients", Some(&admin)).await;
    assert!(
        clients["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|k| k["id"] == id && k["name"] == "Laptop")
    );
    let direct = json!({"recipient":{"clients":[id]},"body":"direct"});
    let receipt: Value = server
        .json(
            Method::POST,
            "/v1/inbox/send",
            Some(&admin),
            direct.clone(),
            StatusCode::CREATED,
        )
        .await;
    let _:Value=server.json(Method::POST,"/v1/routes",Some(&admin),json!({"name":"single","policy":{"targets":[{"channel":"inbox","inbox_clients":[id]}]}}),StatusCode::CREATED).await;
    let routed: Value = server
        .json(
            Method::POST,
            "/v1/routes/single/send?wait=true&timeout_ms=5000",
            Some(&admin),
            json!({"body":"routed"}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(routed["status"], "success");
    let inbox: Value = server.get("/v1/inbox", Some(&sessions[0])).await;
    assert_eq!(inbox["items"].as_array().unwrap().len(), 2);
    let revision = inbox["changes"]["revision"].as_i64().unwrap();
    let id1 = &receipt["id"];
    let id2 = &inbox["items"][1]["id"];
    for (ids, status) in [
        (json!([id1, id1]), StatusCode::BAD_REQUEST),
        (json!([id1, 999999]), StatusCode::NOT_FOUND),
        (json!([id1, id2]), StatusCode::NO_CONTENT),
    ] {
        assert_eq!(
            server
                .request(Method::POST, "/v1/inbox/state", Some(&sessions[0]))
                .json(&json!({"ids":ids,"read":true,"starred":true,"pinned":true}))
                .send()
                .await
                .unwrap()
                .status(),
            status
        );
        let matches: Value = server
            .get("/v1/inbox/search?q=DIREct&starred=true", Some(&sessions[0]))
            .await;
        assert_eq!(
            matches["items"].as_array().unwrap().len(),
            usize::from(status.is_success())
        );
    }
    let sync = format!("/v1/inbox?cursor={id2}&revision={revision}");
    let changes: Value = server.get(&sync, Some(&sessions[0])).await;
    assert_eq!(changes["changes"]["items"].as_array().unwrap().len(), 2);
    assert_eq!(changes["changes"]["items"][0]["pinned"], true);
    assert_eq!(
        server
            .request(Method::POST, "/v1/inbox/state", Some(&sessions[0]))
            .json(&json!({"ids":[id1],"read":false,"archived":true}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    let result: Value = server
        .get(
            "/v1/inbox/search?q=ir&unread=true&archived=true",
            Some(&sessions[0]),
        )
        .await;
    assert_eq!(result["items"][0]["id"], *id1);
    for other in [&sessions[1], &admin] {
        let result: Value = server.get("/v1/inbox/search?q=direct", Some(other)).await;
        assert_eq!(result["items"], json!([]));
        let result: Value = server.get(&sync, Some(other)).await;
        assert_eq!(result["changes"]["items"], json!([]));
        assert_eq!(
            server
                .request(Method::POST, "/v1/inbox/state", Some(other))
                .json(&json!({"ids":[id1],"starred":false}))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::NOT_FOUND
        );
    }
    let read = format!("/v1/inbox/{}/read", receipt["id"]);
    for other in [&sessions[1], &admin] {
        let inbox: Value = server.get("/v1/inbox", Some(other)).await;
        assert_eq!(inbox["items"], json!([]));
        assert_eq!(
            server
                .request(Method::POST, &read, Some(other))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        server
            .request(Method::POST, &read, Some(&sessions[0]))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        server
            .request(
                Method::DELETE,
                &format!("/v1/auth/paired-clients/{id}"),
                Some(&admin)
            )
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    let _: Value = server
        .json(
            Method::POST,
            "/v1/inbox/send",
            Some(&admin),
            direct,
            StatusCode::NOT_FOUND,
        )
        .await;
}

#[tokio::test]
async fn interactive_forms_replay_race_reconnect_and_guest_revocation() {
    let temp = tempfile::tempdir().unwrap();
    let db = temp.path().join("anser.sqlite3");
    let server = Server::start(&db);
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let ask = json!({"recipient":BOOTSTRAP_USER, "title":"Deploy?", "request_key":"deploy-1",
    "jsonforms":{"schema":{"type":"object","required":["env","count"],"properties":{
        "env":{"type":"string","enum":["dev","prod"]},
        "count":{"type":"integer","minimum":1,"showIf":{"field":"env","equals":"prod"}}
    }}}});
    // A reconnect for an unknown receipt must not enqueue a second question.
    let resume = |last| {
        server
            .request(Method::POST, "/v1/ask?stream=true", Some(&admin))
            .header("Last-Event-ID", last)
            .json(&ask)
            .send()
    };
    for last in ["1", "2"] {
        assert_eq!(resume(last).await.unwrap().status(), StatusCode::NOT_FOUND);
    }
    let empty: Value = server.get("/v1/inbox", Some(&admin)).await;
    assert_eq!(empty["items"], json!([]));
    let question: Value = server
        .json(
            Method::POST,
            "/v1/ask?wait_seconds=0",
            Some(&admin),
            ask.clone(),
            StatusCode::OK,
        )
        .await;
    let id = json_string(&question, "id");
    let path = format!("/v1/interactions/{id}");
    let guest = format!("/v1/answer/{id}");
    let reply = format!("/v1/inbox/{}/interaction", question["inbox_id"]);
    let same: Value = server
        .json(
            Method::POST,
            "/v1/interactions",
            Some(&admin),
            ask.clone(),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(same, question);
    let mut conflict = ask.clone();
    conflict["title"] = json!("other");
    let _: Value = server
        .json(
            Method::POST,
            "/v1/interactions",
            Some(&admin),
            conflict,
            StatusCode::CONFLICT,
        )
        .await;
    let list: Value = server
        .get("/v1/interactions?pending=true", Some(&admin))
        .await;
    assert_eq!(list["items"][0]["id"], id);
    let inbox: Value = server
        .get("/v1/inbox/search?pending=true", Some(&admin))
        .await;
    assert_eq!(inbox["items"][0]["interaction_status"], "pending");
    let generate = || async {
        let link: Value = server
            .json(
                Method::POST,
                &format!("{path}/link"),
                Some(&admin),
                json!({}),
                StatusCode::OK,
            )
            .await;
        json_string(&link, "fragment")
            .rsplit('/')
            .next()
            .unwrap()
            .to_string()
    };
    let old = generate().await;
    let token = generate().await;
    let _: Value = server
        .json(
            Method::POST,
            &guest,
            None,
            json!({"token":old}),
            StatusCode::NOT_FOUND,
        )
        .await;
    let opened: Value = server
        .json(
            Method::POST,
            &guest,
            None,
            json!({"token":token}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(opened["title"], "Deploy?");
    let _: Value = server
        .json(
            Method::POST,
            &guest,
            None,
            json!({"token":token,"reply":{"kind":"form","data":{"env":"dev","count":1}}}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    let events = format!("{path}/events");
    let mut stream = server
        .request(Method::GET, &events, Some(&admin))
        .send()
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&stream.chunk().await.unwrap().unwrap()).contains("pending"));
    drop(stream);
    let response = json!({"kind":"form","data":{"env":"prod","count":1}});
    let send = |count| {
        server
            .request(Method::POST, &reply, Some(&admin))
            .json(&json!({"kind":"form","data":{"env":"prod","count":count}}))
            .send()
    };
    let (x, y) = tokio::join!(send(1), send(2));
    let mut codes = [x.unwrap().status(), y.unwrap().status()];
    codes.sort();
    assert_eq!(codes, [StatusCode::OK, StatusCode::CONFLICT]);
    let recovered = resume("1").await.unwrap().text().await.unwrap();
    assert!(recovered.contains("answered") && recovered.contains(id));
    assert_eq!(resume("2").await.unwrap().status(), StatusCode::NO_CONTENT);
    drop(server);
    let server = Server::start(&db);
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let events_after = |last| {
        server
            .request(Method::GET, &events, Some(&admin))
            .header("Last-Event-ID", last)
            .send()
    };
    let data = events_after("1").await.unwrap().text().await.unwrap();
    assert!(data.contains("answered") && !data.contains("pending"));
    assert_eq!(
        events_after("2").await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    let mut second = ask.clone();
    second["request_key"] = json!("deploy-2");
    let next: Value = server
        .json(
            Method::POST,
            "/v1/interactions",
            Some(&admin),
            second,
            StatusCode::CREATED,
        )
        .await;
    let id = json_string(&next, "id");
    let link: Value = server
        .json(
            Method::POST,
            &format!("/v1/interactions/{id}/link"),
            Some(&admin),
            json!({}),
            StatusCode::OK,
        )
        .await;
    let token = json_string(&link, "fragment").rsplit('/').next().unwrap();
    let payload = json!({"token":token,"reply":response});
    for code in [StatusCode::OK, StatusCode::NOT_FOUND] {
        let result: Value = server
            .json(
                Method::POST,
                &format!("/v1/answer/{id}"),
                None,
                payload.clone(),
                code,
            )
            .await;
        if code.is_success() {
            assert_eq!(result["guest_reply"], true);
        }
    }
    let inbox: Value = server
        .get("/v1/inbox/search?pending=true", Some(&admin))
        .await;
    assert_eq!(inbox["items"], json!([]));
}

#[tokio::test]
async fn agent_questions_require_a_live_lease_and_only_reach_the_issuer() {
    let temp = tempfile::tempdir().unwrap();
    let server = Server::start(&temp.path().join("anser.db"));
    let admin = server.login(BOOTSTRAP_USER, BOOTSTRAP_PASSWORD).await;
    let key: Value = server
        .json(
            Method::POST,
            "/v1/api-keys",
            Some(&admin),
            json!({"name":"worker","scopes":["agent"]}),
            StatusCode::CREATED,
        )
        .await;
    let agent = json_string(&key, "token");
    let tasks: Value = server
        .json(
            Method::POST,
            "/v1/agent-tasks",
            Some(&admin),
            json!({"agent_ids":[&agent[..32]],"title":"test"}),
            StatusCode::CREATED,
        )
        .await;
    let id = json_string(&tasks[0], "id");
    let claim: Value = server
        .json(
            Method::POST,
            "/v1/agent-tasks/claim",
            Some(agent),
            json!({"id":id}),
            StatusCode::OK,
        )
        .await;
    let lease = &claim["lease"];
    let ask = json!({"task_id":id,"lease":lease,"question":{"title":"Continue?","mcd":":::buttons\n- [OK](ok)\n:::"}});
    let mut invalid = ask.clone();
    invalid["question"]["recipient"] = json!("someone");
    let _: Value = server
        .json(
            Method::POST,
            "/v1/agent-tasks/ask",
            Some(agent),
            invalid,
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    let tool = |name: &str, args: Value| {
        server.request(Method::POST,"/mcp",Some(agent)).header("Accept","application/json, text/event-stream").json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}})).send()
    };
    let result: Value = checked_json(
        tool("ask_task_owner", ask.clone()).await.unwrap(),
        StatusCode::OK,
    )
    .await;
    let q = &result["result"]["structuredContent"];
    assert_eq!(q["status"], "pending", "{result}");
    let _: Value = server
        .json(
            Method::POST,
            "/v1/agent-tasks/ask",
            Some(agent),
            ask.clone(),
            StatusCode::CONFLICT,
        )
        .await;
    let list: Value = server.get("/v1/agent-tasks", Some(agent)).await;
    assert_eq!(list["items"][0]["question_id"], q["id"]);
    let _: Value = server
        .json(
            Method::POST,
            "/v1/agent-tasks/report",
            Some(agent),
            json!({"id":id,"lease":lease,"status":"completed"}),
            StatusCode::NOT_FOUND,
        )
        .await;
    let _: Value = server
        .json(
            Method::POST,
            "/v1/agent-tasks/answer",
            Some(agent),
            json!({"id":q["id"],"lease":"wrong"}),
            StatusCode::NOT_FOUND,
        )
        .await;
    let wait = tool(
        "get_task_answer",
        json!({"id":q["id"],"lease":lease,"wait_seconds":3}),
    );
    let reply = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let _: Value = server
            .json(
                Method::POST,
                &format!("/v1/inbox/{}/interaction", q["inbox_id"]),
                Some(&admin),
                json!({"kind":"action","value":"ok"}),
                StatusCode::OK,
            )
            .await;
    };
    let (answer, ()) = tokio::join!(wait, reply);
    let answer: Value = checked_json(answer.unwrap(), StatusCode::OK).await;
    assert_eq!(
        answer["result"]["structuredContent"]["reply"]["value"],
        "ok"
    );
    let next: Value = server
        .json(
            Method::POST,
            "/v1/agent-tasks/ask",
            Some(agent),
            ask,
            StatusCode::OK,
        )
        .await;
    let _: Value = server
        .json(
            Method::POST,
            &format!("/v1/agent-tasks/{id}/cancel"),
            Some(&admin),
            json!({}),
            StatusCode::OK,
        )
        .await;
    let received: Value = server
        .get(
            &format!("/v1/answer/{}", json_string(&next, "id")),
            Some(&admin),
        )
        .await;
    assert_eq!(received["status"], "cancelled");
    let _: Value = server
        .json(
            Method::POST,
            "/v1/agent-tasks/answer",
            Some(agent),
            json!({"id":q["id"],"lease":lease}),
            StatusCode::NOT_FOUND,
        )
        .await;
}
