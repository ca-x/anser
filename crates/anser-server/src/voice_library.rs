//! Global administrator operations, separate from ordinary speech invocation.
use crate::{
    api::App,
    auth::Identity,
    error::{ApiError, ApiJson, ApiPath, ApiResult},
    plugins::plugin_error,
    transform_settings::{context, manifest},
};
use anser_plugin_neutts::voices;
use axum::{
    Json,
    extract::State,
    http::{StatusCode, header},
    response::IntoResponse,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::Mutex;

// Serialize the saved-voice check with settings validation and commit.
pub(crate) static SETTINGS: Mutex<()> = Mutex::const_new(());

fn authorize(app: &App, identity: &Identity) -> ApiResult<()> {
    identity.admin_global()?;
    manifest(app, "neutts")?;
    Ok(())
}

pub(crate) async fn list(
    State(app): State<Arc<App>>,
    identity: Identity,
) -> ApiResult<impl IntoResponse> {
    authorize(&app, &identity)?;
    let items = voices::list().await.map_err(|e| plugin_error(e.into()))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"items":items})),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Encoder {
    language: String,
}

pub(crate) async fn encoder(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiJson(input): ApiJson<Encoder>,
) -> ApiResult<Json<Value>> {
    authorize(&app, &identity)?;
    voices::download_encoder(input.language)
        .await
        .map_err(|e| plugin_error(e.into()))?;
    Ok(Json(json!({"verified":true})))
}

pub(crate) async fn create(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiJson(input): ApiJson<voices::Recording>,
) -> ApiResult<Json<voices::Voice>> {
    authorize(&app, &identity)?;
    Ok(Json(
        voices::create(input)
            .await
            .map_err(|e| plugin_error(e.into()))?,
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Rename {
    name: String,
}

pub(crate) async fn rename(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiPath(id): ApiPath<String>,
    ApiJson(input): ApiJson<Rename>,
) -> ApiResult<Json<Value>> {
    authorize(&app, &identity)?;
    voices::rename(id, input.name)
        .await
        .map_err(|e| plugin_error(e.into()))?;
    Ok(Json(json!({"updated":true})))
}

pub(crate) async fn delete(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiPath(id): ApiPath<String>,
) -> ApiResult<Json<Value>> {
    authorize(&app, &identity)?;
    let _library = SETTINGS.lock().await;
    if let Some(bytes) = app.store.transform_settings("neutts").await?
        && app.cipher.open(&context("neutts"), &bytes)?["voice"] == id
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "voice_in_use",
            "Save a different voice before deleting this voice",
        ));
    }
    voices::delete(id)
        .await
        .map_err(|e| plugin_error(e.into()))?;
    Ok(Json(json!({"deleted":true})))
}
