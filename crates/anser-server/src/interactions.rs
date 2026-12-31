use std::sync::Arc;
use std::time::Duration;

use crate::error::ApiQuery;
use anser_core::{Message, api::Publish};
use anser_mcd::{Form, Reply};
use anser_store::interactions::{InboxInteraction, Interaction, NewInteraction};
use anser_store::queue::Submission;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::{
    http::HeaderMap,
    response::{
        IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
};
use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::api::{App, validate_message};
use crate::auth::{Identity, valid_username};
use crate::error::{ApiError, ApiJson, ApiPath, ApiResult};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Ask {
    /// Username of the Anser account that will receive the question.
    recipient: String,
    /// Optional named notification route. Requires send permission and ANSER_PUBLIC_URL.
    route: Option<String>,
    #[serde(flatten)]
    question: Question,
}

/// Supply exactly one control definition: mcd, form, or jsonforms.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Question {
    jsonforms: Option<anser_mcd::JsonForms>,
    title: String,
    #[serde(default)]
    body: String,
    /// MCD button and/or input blocks.
    mcd: Option<String>,
    /// Structured form as an alternative to MCD.
    form: Option<Form>,
    /// Defaults to 3,600 seconds. Maximum 86,400 seconds.
    expires_in_seconds: Option<u32>,
    /// Optional stable key to reuse when retrying this submission.
    request_key: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct Status<T> {
    status: &'static str,
    #[serde(flatten)]
    pub(crate) data: T,
}

pub(crate) fn authorize(identity: &Identity) -> ApiResult<()> {
    identity.require("interact")?;
    identity.topic(None)
}

pub(crate) async fn ask(
    app: &App,
    identity: &Identity,
    input: Ask,
) -> ApiResult<Status<Interaction>> {
    authorize(identity)?;
    submit(app, identity, input, None, false).await
}
fn owner(identity: &Identity) -> String {
    if identity.session
        && let Some(user) = &identity.user
    {
        format!("user:{}", user.id)
    } else {
        identity.key_id.clone()
    }
}
async fn submit(
    app: &App,
    identity: &Identity,
    input: Ask,
    task: Option<(&str, &str)>,
    resume_only: bool,
) -> ApiResult<Status<Interaction>> {
    let recipient = input.recipient.trim();
    if task.is_none() && !valid_username(recipient) {
        return Err(ApiError::bad("Invalid recipient"));
    }
    let Ask {
        route,
        question: input,
        ..
    } = input;
    let expires = input.expires_in_seconds.unwrap_or(3600);
    if !(1..=86_400).contains(&expires) {
        return Err(ApiError::bad(
            "Interaction expiry must be between 1 and 86400 seconds",
        ));
    }
    if input.request_key.as_ref().is_some_and(|key| {
        key.is_empty() || key.len() > 128 || !key.bytes().all(|byte| byte.is_ascii_graphic())
    }) {
        return Err(ApiError::bad("Invalid interaction request key"));
    }
    let form = match (input.mcd, input.form, input.jsonforms) {
        (Some(source), None, None) => Form::parse(&source),
        (None, None, Some(schema)) => {
            let form = Form {
                jsonforms: Some(schema),
                ..Form::default()
            };
            form.validate().map(|()| form)
        }
        (None, Some(form), None) => form.validate().map(|()| form),
        _ => {
            return Err(ApiError::bad(
                "Provide exactly one of mcd, form or jsonforms",
            ));
        }
    }
    .map_err(|_| ApiError::bad("Invalid or unsupported MCD interaction"))?;
    let message = Message {
        title: input.title,
        body: input.body,
        ..Message::default()
    };
    validate_message(&message)?;
    let id = anser_store::new_id();
    let fingerprint = Sha256::digest(
        serde_json::to_vec(&(recipient, &message, &form, expires, &route, task))
            .map_err(|_| ApiError::internal())?,
    )
    .into();
    let route = if let Some(name) = route {
        identity.require("send")?;
        crate::api::validate_route_name(&name)?;
        let url = format!(
            "{}/login#answer/{id}",
            app.public_url
                .as_deref()
                .ok_or_else(|| ApiError::bad("Set ANSER_PUBLIC_URL for routed questions"))?
                .trim_end_matches('/')
        );
        let mut notice = message.clone();
        notice.body = format!("{}\n\n{url}", notice.body);
        notice.url = Some(url);
        validate_message(&notice)?;
        Some(Submission {
            key_id: identity.key_id.clone(),
            request: Publish {
                message: notice,
                route: Some(name),
                expire_at: Some(anser_store::now_ms() + i64::from(expires) * 1000),
                ..Publish::default()
            },
            replay: None,
            topic: None,
            idempotency_key: None,
            template: None,
            listing: None,
            speech: None,
            verified_password_hash: None,
            available_channels: app
                .host
                .ids()
                .iter()
                .copied()
                .filter(|id| app.host.egress_available(id))
                .collect(),
            ttl_limit_ms: app.ttl_limit_ms,
            retention_ms: app.retention_ms,
            queue_limit: app.queue_limit,
            user_id: identity.user.as_ref().map(|u| u.id.clone()),
            sender: identity.user.as_ref().map(|u| u.username.clone()),
            topic_admin: identity.admin(),
        })
    } else {
        None
    };
    let data = app
        .store
        .create_interaction(NewInteraction {
            id,
            route,
            fingerprint,
            task,
            key_id: &owner(identity),
            message_key_id: &identity.key_id,
            sender: identity.user.as_ref().map(|user| user.username.as_str()),
            recipient,
            message: &message,
            request_key: input.request_key.as_deref(),
            resume_only,
            form: &form,
            expires_in_ms: i64::from(expires) * 1000,
            retention_ms: app.retention_ms,
        })
        .await?;
    changed(app);
    Ok(status(data))
}

static WAITERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(128);

pub(crate) async fn result(
    app: &App,
    identity: &Identity,
    id: &str,
    wait_seconds: u8,
) -> ApiResult<Status<Interaction>> {
    authorize(identity)?;
    if wait_seconds > 20 {
        return Err(ApiError::bad("Wait cannot exceed 20 seconds"));
    }
    read_result(app, identity, id, wait_seconds, None).await
}

async fn read_result(
    app: &App,
    identity: &Identity,
    id: &str,
    wait_seconds: u8,
    mut permit: Option<tokio::sync::SemaphorePermit<'static>>,
) -> ApiResult<Status<Interaction>> {
    let wait_until = tokio::time::Instant::now() + Duration::from_secs(u64::from(wait_seconds));
    loop {
        let notice = app.interaction_wakeup.notified();
        tokio::pin!(notice);
        notice.as_mut().enable();
        let data = app.store.interaction(&owner(identity), id).await?;
        let state = data.status();
        if state != "pending"
            || tokio::time::Instant::now() >= wait_until
            || app.shutdown.is_cancelled()
        {
            if permit.is_some() && !active(app, identity).await {
                return Err(ApiError::auth());
            }
            return Ok(Status {
                status: state,
                data,
            });
        }
        if permit.is_none() {
            permit = Some(WAITERS.try_acquire().map_err(|_| ApiError::limited())?);
        }
        let remaining =
            u64::try_from(data.expires_at.saturating_sub(anser_store::now_ms())).unwrap_or(0);
        let deadline =
            wait_until.min(tokio::time::Instant::now() + Duration::from_millis(remaining));
        tokio::select! {
            _ = app.shutdown.cancelled() => {},
            _ = tokio::time::timeout_at(deadline, notice) => {},
        }
    }
}

pub(crate) async fn create(
    State(app): State<Arc<App>>,
    identity: Identity,
    headers: HeaderMap,
    ApiJson(mut input): ApiJson<Ask>,
) -> ApiResult<(StatusCode, Json<Status<Interaction>>)> {
    request_key(&headers, &mut input)?;
    Ok((
        StatusCode::CREATED,
        Json(ask(&app, &identity, input).await?),
    ))
}

pub(crate) async fn read(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiPath(id): ApiPath<String>,
    ApiQuery(options): ApiQuery<Wait>,
) -> ApiResult<Json<Status<Interaction>>> {
    Ok(Json(
        result(&app, &identity, &id, options.wait_seconds.unwrap_or(0)).await?,
    ))
}

pub(crate) async fn inbox_form(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiPath(id): ApiPath<i64>,
) -> ApiResult<Json<Status<InboxInteraction>>> {
    let data = app
        .store
        .inbox_interaction(&identity.session_user()?.id, id)
        .await?;
    Ok(Json(Status {
        status: data.interaction.status(),
        data,
    }))
}

pub(crate) async fn inbox_reply(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiPath(id): ApiPath<i64>,
    ApiJson(reply): ApiJson<Reply>,
) -> ApiResult<Json<Status<Interaction>>> {
    let data = app
        .store
        .reply_to_interaction(&identity.session_user()?.id, id, &reply)
        .await?;
    changed(&app);
    if let Some(id) = &data.task_id
        && let Ok(task) = app.store.agent_task(None, id).await
    {
        let _ = app.agent_events.send(task.agent_id);
    }
    Ok(Json(status(data)))
}

fn status(data: Interaction) -> Status<Interaction> {
    Status {
        status: data.status(),
        data,
    }
}
fn changed(app: &App) {
    app.inbox_wakeup.notify_waiters();
    app.interaction_wakeup.notify_waiters();
}
fn request_key(headers: &HeaderMap, input: &mut Ask) -> ApiResult<()> {
    let input = &mut input.question;
    if let Some(key) = crate::api::idempotency_key(headers)? {
        if input.request_key.as_deref().is_some_and(|v| v != key) {
            return Err(ApiError::bad("Conflicting request keys"));
        }
        input.request_key = Some(key.to_owned());
    }
    Ok(())
}
#[derive(Deserialize)]
pub(crate) struct Wait {
    wait_seconds: Option<u8>,
    #[serde(default)]
    stream: bool,
}

pub(crate) async fn wait_ask(
    State(app): State<Arc<App>>,
    identity: Identity,
    headers: HeaderMap,
    ApiQuery(options): ApiQuery<Wait>,
    ApiJson(mut input): ApiJson<Ask>,
) -> ApiResult<Response> {
    request_key(&headers, &mut input)?;
    let wait = options.wait_seconds.unwrap_or(20);
    if wait > 20 {
        return Err(ApiError::bad("Wait cannot exceed 20 seconds"));
    }
    authorize(&identity)?;
    if options.stream {
        let last = event_id(&headers)?;
        if last != 0 && input.question.request_key.is_none() {
            return Err(ApiError::bad("Resuming POST requires an idempotency key"));
        }
        let permit = stream_permit()?;
        let initial = submit(&app, &identity, input, None, last != 0).await?;
        return stream(app, identity, initial, last, permit);
    }
    // Reserve capacity before committing, so a 429 cannot leave a new question behind.
    let permit = wait_permit(wait)?;
    let initial = submit(&app, &identity, input, None, false).await?;
    if wait == 0 || initial.status != "pending" {
        return Ok(Json(initial).into_response());
    }
    let value = read_result(&app, &identity, &initial.data.id, wait, permit).await?;
    Ok(Json(value).into_response())
}
pub(crate) async fn events(
    State(app): State<Arc<App>>,
    identity: Identity,
    headers: HeaderMap,
    ApiPath(id): ApiPath<String>,
) -> ApiResult<Response> {
    let initial = result(&app, &identity, &id, 0).await?;
    stream(
        app,
        identity,
        initial,
        event_id(&headers)?,
        stream_permit()?,
    )
}

fn event_id(headers: &HeaderMap) -> ApiResult<u8> {
    match headers.get("Last-Event-ID").map(|h| h.as_bytes()) {
        None | Some(b"0") => Ok(0),
        Some(b"1") => Ok(1),
        Some(b"2") => Ok(2),
        _ => Err(ApiError::bad("Invalid event ID")),
    }
}

fn wait_permit(wait: u8) -> ApiResult<Option<tokio::sync::SemaphorePermit<'static>>> {
    (wait > 0)
        .then(|| WAITERS.try_acquire().map_err(|_| ApiError::limited()))
        .transpose()
}

fn stream_permit() -> ApiResult<tokio::sync::SemaphorePermit<'static>> {
    static STREAMS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(64);
    STREAMS.try_acquire().map_err(|_| ApiError::limited())
}

// The durable state machine has just two revisions: pending (1), then a terminal snapshot (2).
fn stream(
    app: Arc<App>,
    identity: Identity,
    initial: Status<Interaction>,
    last: u8,
    permit: tokio::sync::SemaphorePermit<'static>,
) -> ApiResult<Response> {
    if last == 2 {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let events = futures_util::stream::unfold(
        (initial, last, app, identity, permit),
        |(mut item, last, app, identity, permit)| async move {
            if last == 2 {
                return None;
            }
            while last == 1 && item.status == "pending" {
                item = result(&app, &identity, &item.data.id, 20).await.ok()?;
                if app.shutdown.is_cancelled() || !active(&app, &identity).await {
                    return None;
                }
            }
            let revision = if item.status == "pending" { 1 } else { 2 };
            let event = Event::default()
                .id(revision.to_string())
                .event(item.status)
                .json_data(&item)
                .ok()?;
            Some((
                Ok::<_, std::convert::Infallible>(event),
                (item, revision, app, identity, permit),
            ))
        },
    );
    Ok((
        [("x-accel-buffering", "no"), ("cache-control", "no-store")],
        Sse::new(events).keep_alive(KeepAlive::default()),
    )
        .into_response())
}
pub(crate) async fn active(app: &App, identity: &Identity) -> bool {
    let Ok(key) = app.store.key(&identity.key_id).await else {
        return false;
    };
    key.enabled
        && key.secret_hash == identity.credential_hash
        && key.session == identity.session
        && key.user_id.as_deref() == identity.user.as_ref().map(|u| u.id.as_str())
        && key.topic_prefix == identity.topic_prefix
        && key
            .scopes()
            .is_ok_and(|scopes| identity.same_scopes(&scopes))
        && key.expires_at.is_none_or(|v| v > anser_store::now_ms())
        && match key.user_id {
            None => true,
            Some(id) => app.store.user(&id).await.is_ok_and(|u| u.enabled),
        }
}
#[derive(Default, Deserialize, JsonSchema)]
pub(crate) struct Filter {
    pub cursor: Option<String>,
    /// Optional: pending, answered, expired, or cancelled.
    pub status: Option<String>,
    #[serde(default)]
    pub pending: bool,
}
pub(crate) async fn page(app: &App, identity: &Identity, filter: Filter) -> ApiResult<Value> {
    authorize(identity)?;
    let before = filter
        .cursor
        .map(|v| v.parse::<i64>())
        .transpose()
        .map_err(|_| ApiError::bad("Invalid cursor"))?
        .unwrap_or(i64::MAX);
    let state = match (filter.pending, filter.status.as_deref()) {
        (true, None) => Some("pending"),
        (false, None) => None,
        (_, Some("pending")) | (false, Some("answered" | "cancelled" | "expired")) => {
            filter.status.as_deref()
        }
        _ => return Err(ApiError::bad("Invalid interaction status")),
    };
    let mut rows = app
        .store
        .interaction_list(&owner(identity), before, state)
        .await?;
    let cursor = if rows.len() > 50 {
        rows.pop();
        rows.last()
            .map(|r| r.question.interaction.inbox_id.to_string())
    } else {
        None
    };
    let items = rows
        .into_iter()
        .map(|r| Status {
            status: r.question.interaction.status(),
            data: r,
        })
        .collect::<Vec<_>>();
    Ok(json!({"items":items,"next_cursor":cursor}))
}
pub(crate) async fn list(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiQuery(filter): ApiQuery<Filter>,
) -> ApiResult<Json<Value>> {
    Ok(Json(page(&app, &identity, filter).await?))
}
pub(crate) async fn stop(
    app: &App,
    identity: &Identity,
    id: &str,
) -> ApiResult<Status<Interaction>> {
    authorize(identity)?;
    let item = app.store.cancel_interaction(&owner(identity), id).await?;
    changed(app);
    Ok(status(item))
}
pub(crate) async fn cancel(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiPath(id): ApiPath<String>,
) -> ApiResult<Json<Status<Interaction>>> {
    Ok(Json(stop(&app, &identity, &id).await?))
}
pub(crate) async fn received(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiPath(id): ApiPath<String>,
) -> ApiResult<Json<Status<InboxInteraction>>> {
    let data = app
        .store
        .received_question(&identity.session_user()?.id, &id)
        .await?;
    Ok(Json(Status {
        status: data.interaction.status(),
        data,
    }))
}
pub(crate) async fn link(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiPath(id): ApiPath<String>,
) -> ApiResult<Response> {
    identity.admin_global()?;
    let token = crate::auth::random_secret();
    let expires_at = app
        .store
        .guest_link(&owner(&identity), &id, &Sha256::digest(token.as_bytes()))
        .await?;
    Ok((
        [("cache-control", "no-store")],
        Json(json!({"fragment":format!("#answer/{id}/{}",token.as_str()),"expires_at":expires_at})),
    )
        .into_response())
}
#[derive(Deserialize)]
pub(crate) struct Guest {
    token: String,
    reply: Option<Reply>,
}
pub(crate) async fn guest(
    State(app): State<Arc<App>>,
    ApiPath(id): ApiPath<String>,
    ApiJson(input): ApiJson<Guest>,
) -> ApiResult<Response> {
    if input.token.len() != 43 || id.len() != 32 {
        return Err(ApiError::auth());
    }
    let data = app
        .store
        .guest_question(
            &id,
            &Sha256::digest(input.token.as_bytes()),
            input.reply.as_ref(),
        )
        .await?;
    if input.reply.is_some() {
        changed(&app)
    }
    Ok((
        [("cache-control", "no-store")],
        Json(Status {
            status: data.interaction.status(),
            data,
        }),
    )
        .into_response())
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TaskAsk {
    task_id: String,
    lease: String,
    question: Question,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TaskRead {
    id: String,
    lease: String,
    wait_seconds: Option<u8>,
}
pub(crate) async fn ask_owner(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiJson(input): ApiJson<TaskAsk>,
) -> ApiResult<Json<Status<Interaction>>> {
    Ok(Json(task_ask(&app, &identity, input).await?))
}
pub(crate) async fn task_ask(
    app: &App,
    identity: &Identity,
    input: TaskAsk,
) -> ApiResult<Status<Interaction>> {
    if !identity.agent() {
        return Err(ApiError::forbidden());
    }
    let item = submit(
        app,
        identity,
        Ask {
            recipient: String::new(),
            route: None,
            question: input.question,
        },
        Some((&input.task_id, &input.lease)),
        false,
    )
    .await?;
    let _ = app.agent_events.send(identity.key_id.clone());
    Ok(item)
}
pub(crate) async fn task_answer(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiJson(input): ApiJson<TaskRead>,
) -> ApiResult<Json<Status<Interaction>>> {
    Ok(Json(task_read(&app, &identity, input).await?))
}
pub(crate) async fn task_read(
    app: &App,
    identity: &Identity,
    input: TaskRead,
) -> ApiResult<Status<Interaction>> {
    if !identity.agent() {
        return Err(ApiError::forbidden());
    }
    let wait = input.wait_seconds.unwrap_or(0);
    if wait > 20 {
        return Err(ApiError::bad("Wait cannot exceed 20 seconds"));
    }
    let _permit = wait_permit(wait)?;
    let until = tokio::time::Instant::now() + Duration::from_secs(wait.into());
    loop {
        let signal = app.interaction_wakeup.notified();
        tokio::pin!(signal);
        signal.as_mut().enable();
        let value = app
            .store
            .task_question(&identity.key_id, &input.id, &input.lease)
            .await?;
        if value.status() != "pending"
            || tokio::time::Instant::now() >= until
            || app.shutdown.is_cancelled()
        {
            if !active(app, identity).await {
                return Err(ApiError::auth());
            }
            return Ok(status(value));
        }
        let remaining = u64::try_from(value.expires_at.saturating_sub(anser_store::now_ms()))
            .unwrap_or_default();
        let deadline = until.min(tokio::time::Instant::now() + Duration::from_millis(remaining));
        tokio::select! {
            _ = app.shutdown.cancelled() => {},
            _ = tokio::time::timeout_at(deadline, signal) => {},
        }
    }
}
