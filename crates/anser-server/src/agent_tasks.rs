use crate::{
    api::{App, idempotency_key},
    auth::Identity,
    error::{ApiError, ApiJson, ApiPath, ApiQuery, ApiResult},
};
use anser_core::api::Page;
use anser_store::agent_tasks::{Claim, Task};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

// Presence is a local observation, not a delivery guarantee. Drop covers aborted streams.
#[derive(Default)]
pub struct Streams(Mutex<HashMap<String, usize>>);
pub struct Connected<'a>(&'a Streams, &'a str);
impl Streams {
    pub fn connect<'a>(&'a self, id: &'a str) -> ApiResult<Connected<'a>> {
        let mut streams = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let count = streams.entry(id.to_string()).or_default();
        if *count >= 4 {
            return Err(ApiError::limited());
        }
        *count += 1;
        Ok(Connected(self, id))
    }
    pub fn active(&self, id: &str) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(id)
    }
}
impl Drop for Connected<'_> {
    fn drop(&mut self) {
        let mut streams = self.0.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = streams.get_mut(self.1) {
            *n -= 1;
            if *n == 0 {
                streams.remove(self.1);
            }
        }
    }
}

pub async fn get(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiPath(id): ApiPath<String>,
) -> ApiResult<Json<Task>> {
    let owner = if identity.agent() {
        Some(identity.key_id.as_str())
    } else {
        identity.admin_global()?;
        None
    };
    Ok(Json(app.store.agent_task(owner, &id).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    agent_ids: Vec<String>,
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    priority: u8,
    due_at: Option<i64>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskId {
    pub id: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Report {
    id: String,
    lease: String,
    /// running renews the lease for 5 minutes; completed and failed are final.
    status: String,
    result: Option<String>,
    /// Percentage (0..100) within this lease.
    progress: Option<u8>,
}

pub async fn assign(
    State(app): State<Arc<App>>,
    identity: Identity,
    headers: HeaderMap,
    ApiJson(input): ApiJson<Assignment>,
) -> ApiResult<(StatusCode, Json<Vec<Task>>)> {
    identity.admin_global()?;
    let title = input.title.trim();
    if input.agent_ids.is_empty()
        || input.agent_ids.len() > 100
        || title.is_empty()
        || title.len() > 512
        || input.priority > 2
        || input
            .due_at
            .is_some_and(|time| !(1..=253402300799999).contains(&time))
        || input.body.len() > 32768
    {
        return Err(ApiError::bad(
            "Invalid task title, body, priority or due_at",
        ));
    }
    let tasks = app
        .store
        .assign_task(
            &identity.key_id,
            &input.agent_ids,
            title,
            &input.body,
            anser_store::agent_tasks::Schedule {
                priority: input.priority,
                due_at: input.due_at,
            },
            idempotency_key(&headers)?,
        )
        .await?;
    for task in &tasks {
        wake(&app, task);
    }
    Ok((StatusCode::CREATED, Json(tasks)))
}
fn wake(app: &App, task: &Task) {
    let _ = app.agent_events.send(task.agent_id.clone());
}

pub(crate) async fn revision(app: &App, id: &Identity) -> ApiResult<(i64, i64)> {
    app.store
        .agent_revision(&id.key_id, &id.credential_hash)
        .await?
        .ok_or_else(ApiError::auth)
}
// Broadcast is only a latency optimization. Recheck durable state on lag, expiry or missed signals.
pub(crate) async fn changed(
    app: &App,
    id: &Identity,
    previous: (i64, i64),
) -> ApiResult<(i64, i64)> {
    let mut events = app.agent_events.subscribe();
    loop {
        let current = revision(app, id).await?;
        if current != previous {
            return Ok(current);
        }
        let matching = async {
            while let Ok(agent) = events.recv().await {
                if agent == id.key_id {
                    break;
                }
            }
        };
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), matching).await;
    }
}
#[derive(Deserialize)]
pub struct Poll {
    cursor: Option<String>,
    limit: Option<u32>,
    #[serde(default)]
    wait_seconds: u8,
}
pub async fn list(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiQuery(Poll {
        cursor,
        limit,
        wait_seconds,
    }): ApiQuery<Poll>,
) -> ApiResult<Json<Page<Task>>> {
    let after = cursor.as_deref().unwrap_or_default();
    let agent = if identity.agent() {
        Some(identity.key_id.as_str())
    } else {
        identity.admin_global()?;
        None
    };
    if wait_seconds > 0 {
        if agent.is_none() || wait_seconds > 20 || !after.is_empty() {
            return Err(ApiError::bad(
                "Use wait_seconds=1..20 on the first agent page",
            ));
        }
        let _permit = app
            .agent_waiters
            .try_acquire()
            .map_err(|_| ApiError::limited())?;
        let stamp = revision(&app, &identity).await?;
        if app.store.agent_tasks(agent, "", 1).await?.items.is_empty() {
            tokio::select! {
                _ = app.shutdown.cancelled() => {},
                _ = tokio::time::sleep(std::time::Duration::from_secs(wait_seconds.into())) => {},
                result = changed(&app, &identity, stamp) => { result?; },
            }
            revision(&app, &identity).await?;
        }
    }
    Ok(Json(
        app.store
            .agent_tasks(agent, after, limit.unwrap_or(50).clamp(1, 100))
            .await?,
    ))
}
pub async fn cancel(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiPath(id): ApiPath<String>,
) -> ApiResult<Json<Task>> {
    identity.admin_global()?;
    let task = app.store.cancel_task(&id).await?;
    app.interaction_wakeup.notify_waiters();
    app.inbox_wakeup.notify_waiters();
    wake(&app, &task);
    Ok(Json(task))
}
pub async fn claim(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiJson(input): ApiJson<TaskId>,
) -> ApiResult<Json<Claim>> {
    Ok(Json(take(&app, &identity, input).await?))
}
pub async fn take(app: &App, identity: &Identity, input: TaskId) -> ApiResult<Claim> {
    if !identity.agent() {
        return Err(ApiError::forbidden());
    }
    let claim = app.store.claim_task(&identity.key_id, &input.id).await?;
    wake(app, &claim.task);
    Ok(claim)
}
pub async fn report(
    State(app): State<Arc<App>>,
    identity: Identity,
    ApiJson(input): ApiJson<Report>,
) -> ApiResult<Json<Task>> {
    Ok(Json(update(&app, &identity, input).await?))
}
pub async fn update(app: &App, identity: &Identity, input: Report) -> ApiResult<Task> {
    if !identity.agent() {
        return Err(ApiError::forbidden());
    }
    if !matches!(input.status.as_str(), "running" | "completed" | "failed")
        || input.progress.is_some_and(|p| p > 100)
        || input.result.as_ref().is_some_and(|s| s.len() > 32768)
    {
        return Err(ApiError::bad("Invalid task status or result"));
    }
    let task = app
        .store
        .report_task(
            &identity.key_id,
            &input.id,
            &input.lease,
            &input.status,
            input.result.as_deref(),
            input.progress,
        )
        .await?;
    wake(app, &task);
    Ok(task)
}
