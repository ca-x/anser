use anser_core::Message;
use anser_mcd::{Form, Reply};
use serde::Serialize;
use sqlx::types::Json;

use crate::users::{InboxSpeech, enqueue_inbox};
use crate::{DataError, Result, Store, now_ms};

#[derive(Serialize, sqlx::FromRow)]
pub struct Interaction {
    pub id: String,
    pub inbox_id: i64,
    pub expires_at: i64,
    #[sqlx(json(nullable))]
    pub reply: Option<Reply>,
    pub replied_at: Option<i64>,
    pub cancelled_at: Option<i64>,
    pub task_id: Option<String>,
    pub route_message_id: Option<String>,
    pub guest_reply: bool,
}

impl Interaction {
    pub fn status(&self) -> &'static str {
        if self.reply.is_some() {
            "answered"
        } else if self.cancelled_at.is_some() {
            "cancelled"
        } else if self.expires_at <= now_ms() {
            "expired"
        } else {
            "pending"
        }
    }
}

#[derive(Serialize, sqlx::FromRow)]
pub struct InboxInteraction {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub interaction: Interaction,
    #[sqlx(json)]
    pub form: Form,
    pub title: String,
    pub body: String,
    pub created_at: i64,
}

pub struct NewInteraction<'a> {
    pub id: String,
    pub route: Option<crate::queue::Submission>,
    pub fingerprint: [u8; 32],
    pub task: Option<(&'a str, &'a str)>,
    pub message_key_id: &'a str,
    pub key_id: &'a str,
    pub sender: Option<&'a str>,
    pub recipient: &'a str,
    pub message: &'a Message,
    pub request_key: Option<&'a str>,
    /// SSE reconnection must never create a question if the old receipt was purged.
    pub resume_only: bool,
    pub form: &'a Form,
    pub expires_in_ms: i64,
    pub retention_ms: i64,
}

impl Store {
    pub async fn create_interaction(&self, input: NewInteraction<'_>) -> Result<Interaction> {
        let _writer = self.2.lock().await;
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let now = now_ms();
        let task_id = input.task.map(|(id, _)| id);
        let recipient: String = if let Some((id, lease)) = input.task {
            // The task determines the recipient. A service credential with no
            // owning user cannot receive a private question on someone else's behalf.
            sqlx::query_scalar(
                "SELECT u.username FROM agent_tasks t
                 JOIN api_keys k ON k.id=t.issuer JOIN users u ON k.user_id=u.id
                 WHERE t.id=? AND t.agent_id=? AND t.lease=? AND t.status='running'
                   AND t.lease_until>? AND u.enabled=1",
            )
            .bind(id)
            .bind(input.key_id)
            .bind(lease)
            .bind(now)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(DataError::Missing)?
        } else {
            input.recipient.to_owned()
        };
        if let Some(request_key) = input.request_key {
            #[derive(sqlx::FromRow)]
            struct Replay {
                #[sqlx(flatten)]
                item: Interaction,
                fingerprint: Option<Vec<u8>>,
            }
            let existing = sqlx::query_as::<_, Replay>(
                "SELECT * FROM interactions WHERE owner_key=? AND request_key=?",
            )
            .bind(input.key_id)
            .bind(request_key)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some(existing) = existing {
                // Pre-0.21 questions did not persist a request fingerprint.
                if existing
                    .fingerprint
                    .is_some_and(|hash| hash != input.fingerprint)
                {
                    return Err(DataError::Conflict);
                }
                tx.commit().await?;
                return Ok(existing.item);
            }
        }
        if input.resume_only {
            return Err(DataError::Missing);
        }
        let pending: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM interactions WHERE owner_key=? AND reply IS NULL AND cancelled_at IS NULL AND expires_at>?",
        ).bind(input.key_id).bind(now).fetch_one(&mut *tx).await?;
        if pending >= 50 {
            return Err(DataError::QueueFull);
        }
        let receipt = enqueue_inbox(
            &mut tx,
            input.message_key_id,
            input.sender,
            &[&recipient],
            InboxSpeech {
                devices: false,
                message: input.message,
                speech: None,
            },
            now,
            input.retention_ms,
        )
        .await?;
        let route_message_id = match input.route {
            Some(route) => Some(crate::queue::enqueue_one(&mut tx, route).await?.message_id),
            None => None,
        };
        let expires_at = now.saturating_add(input.expires_in_ms);
        let result = sqlx::query_as(
            "INSERT INTO interactions(id,inbox_id,owner_key,request_key,form,created_at,expires_at,
                                      route_message_id,task_id,fingerprint,task_generation)
             VALUES(?,?,?,?,?,?,?,?,?,?,(SELECT generation FROM agent_tasks WHERE id=?)) RETURNING *",
        )
        .bind(&input.id).bind(receipt.id).bind(input.key_id).bind(input.request_key)
        .bind(Json(input.form)).bind(now).bind(expires_at).bind(route_message_id)
        .bind(task_id).bind(input.fingerprint.as_slice()).bind(task_id).fetch_one(&mut *tx).await?;
        if let Some(id) = task_id {
            let changed = sqlx::query(
                "UPDATE agent_tasks SET question_id=?,lease_until=?,updated_at=? WHERE id=?
                 AND NOT EXISTS(SELECT 1 FROM interactions WHERE id=agent_tasks.question_id AND expires_at>?)",
            )
            .bind(&input.id).bind(expires_at + crate::agent_tasks::LEASE_MS).bind(now)
            .bind(id).bind(now).execute(&mut *tx).await?;
            if changed.rows_affected() == 0 {
                return Err(DataError::Conflict);
            }
        }
        tx.commit().await?;
        Ok(result)
    }

    pub async fn interaction_list(
        &self,
        key: &str,
        before: i64,
        state: Option<&str>,
    ) -> Result<Vec<Summary>> {
        Ok(sqlx::query_as(
            "SELECT a.*,i.title,i.body,u.username recipient,m.status delivery_status
             FROM interactions a JOIN inbox i ON i.id=a.inbox_id JOIN users u ON i.user_id=u.id
             LEFT JOIN messages m ON m.id=a.route_message_id
             WHERE a.owner_key=?1 AND a.inbox_id<?2 AND (?3 IS NULL OR ?3=CASE
               WHEN a.reply IS NOT NULL THEN 'answered' WHEN a.cancelled_at IS NOT NULL THEN 'cancelled'
               WHEN a.expires_at<=?4 THEN 'expired' ELSE 'pending' END)
             ORDER BY a.inbox_id DESC LIMIT 51")
             .bind(key).bind(before).bind(state).bind(now_ms()).fetch_all(&self.0).await?)
    }
    pub async fn cancel_interaction(&self, key: &str, id: &str) -> Result<Interaction> {
        let _writer = self.2.lock().await;
        let now = now_ms();
        if let Some(done) = sqlx::query_as(
            "UPDATE interactions SET cancelled_at=? WHERE owner_key=? AND id=?
             AND reply IS NULL AND cancelled_at IS NULL AND expires_at>? RETURNING *",
        )
        .bind(now)
        .bind(key)
        .bind(id)
        .bind(now)
        .fetch_optional(&self.0)
        .await?
        {
            return Ok(done);
        }
        let current = self.interaction(key, id).await?;
        if current.cancelled_at.is_some() {
            Ok(current)
        } else {
            Err(DataError::Conflict)
        }
    }
    pub async fn received_question(&self, user: &str, id: &str) -> Result<InboxInteraction> {
        sqlx::query_as(
            "SELECT a.*,i.title,i.body FROM interactions a JOIN inbox i ON i.id=a.inbox_id
             WHERE a.id=? AND i.user_id=?",
        )
        .bind(id)
        .bind(user)
        .fetch_optional(&self.0)
        .await?
        .ok_or(DataError::Missing)
    }
    pub async fn guest_link(&self, key: &str, id: &str, digest: &[u8]) -> Result<i64> {
        let _writer = self.2.lock().await;
        let now = now_ms();
        sqlx::query_scalar(
            "UPDATE interactions SET guest_hash=?,guest_until=min(expires_at,?)
             WHERE owner_key=? AND id=? AND task_id IS NULL AND reply IS NULL
             AND cancelled_at IS NULL AND expires_at>? RETURNING guest_until",
        )
        .bind(digest)
        .bind(now + 900000)
        .bind(key)
        .bind(id)
        .bind(now)
        .fetch_optional(&self.0)
        .await?
        .ok_or(DataError::Missing)
    }
    pub async fn guest_question(
        &self,
        id: &str,
        digest: &[u8],
        reply: Option<&Reply>,
    ) -> Result<InboxInteraction> {
        // An invalid visitor must not compete for the SQLite write lock. Recheck
        // capability, revocation, expiry and user state in the conditional update.
        let mut item: InboxInteraction = sqlx::query_as(
            "SELECT a.*,i.title,i.body FROM interactions a JOIN inbox i ON i.id=a.inbox_id
             JOIN users u ON i.user_id=u.id WHERE a.id=? AND a.guest_hash=? AND a.guest_until>?
             AND a.cancelled_at IS NULL AND a.reply IS NULL AND u.enabled=1",
        )
        .bind(id)
        .bind(digest)
        .bind(now_ms())
        .fetch_optional(&self.0)
        .await?
        .ok_or(DataError::Missing)?;
        if let Some(reply) = reply {
            if !item.form.accepts(reply) {
                return Err(DataError::InvalidInteractionReply);
            }
            let _writer = self.2.lock().await;
            let now = now_ms();
            item.interaction=sqlx::query_as(
                "UPDATE interactions SET guest_hash=NULL,guest_reply=1,reply=?,replied_at=?
                 WHERE id=? AND guest_hash=? AND guest_until>? AND cancelled_at IS NULL AND reply IS NULL
                 AND EXISTS(SELECT 1 FROM inbox i JOIN users u ON i.user_id=u.id WHERE i.id=interactions.inbox_id AND u.enabled=1)
                 RETURNING *")
                .bind(Json(reply)).bind(now).bind(id).bind(digest).bind(now)
                .fetch_optional(&self.0).await?.ok_or(DataError::Missing)?;
        }
        Ok(item)
    }
    pub async fn task_question(&self, agent: &str, id: &str, lease: &str) -> Result<Interaction> {
        sqlx::query_as(
            "SELECT a.* FROM interactions a JOIN agent_tasks t
             ON a.task_id=t.id AND a.task_generation=t.generation
             WHERE a.owner_key=? AND a.id=? AND t.lease=? AND t.lease_until>? AND t.status='running'",
        ).bind(agent).bind(id).bind(lease).bind(now_ms()).fetch_optional(&self.0).await?.ok_or(DataError::Missing)
    }
    pub async fn interaction(&self, key: &str, id: &str) -> Result<Interaction> {
        sqlx::query_as("SELECT * FROM interactions WHERE id=? AND owner_key=?")
            .bind(id)
            .bind(key)
            .fetch_optional(&self.0)
            .await?
            .ok_or(DataError::Missing)
    }

    pub async fn inbox_interaction(&self, user: &str, inbox: i64) -> Result<InboxInteraction> {
        sqlx::query_as(
            "SELECT a.*,i.title,i.body
            FROM interactions a JOIN inbox i ON i.id=a.inbox_id WHERE i.id=? AND i.user_id=?",
        )
        .bind(inbox)
        .bind(user)
        .fetch_optional(&self.0)
        .await?
        .ok_or(DataError::Missing)
    }

    pub async fn reply_to_interaction(
        &self,
        user: &str,
        inbox: i64,
        reply: &Reply,
    ) -> Result<Interaction> {
        let _writer = self.2.lock().await;
        let existing = self.inbox_interaction(user, inbox).await?;
        if !existing.form.accepts(reply) {
            return Err(DataError::InvalidInteractionReply);
        }
        let now = now_ms();
        if let Some(updated) = sqlx::query_as(
            "UPDATE interactions SET reply=?,replied_at=? WHERE inbox_id=? AND reply IS NULL AND cancelled_at IS NULL AND expires_at>?
               AND EXISTS(SELECT 1 FROM inbox WHERE id=? AND user_id=?)
             RETURNING *",
        ).bind(Json(reply)).bind(now).bind(inbox).bind(now).bind(inbox).bind(user).fetch_optional(&self.0).await?
        {
            return Ok(updated);
        }
        let current = self.inbox_interaction(user, inbox).await?.interaction;
        if current.reply.as_ref() == Some(reply) {
            return Ok(current);
        }
        Err(DataError::Conflict)
    }
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Summary {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub question: InboxInteraction,
    pub recipient: String,
    pub delivery_status: Option<String>,
}

#[cfg(test)]
#[tokio::test]
async fn task_reclaim_fences_old_answers_even_with_a_fresh_lease() {
    let temp = tempfile::tempdir().unwrap();
    let db = Store::open(&temp.path().join("claim.db")).await.unwrap();
    let user = db
        .create_user("operator", "test", true, false)
        .await
        .unwrap()
        .unwrap();
    db.create_session("issuer", &[1; 32], &user.id, "test", None)
        .await
        .unwrap();
    sqlx::query(r#"INSERT INTO api_keys(id,secret_hash,name,scopes,created_at) VALUES('ai',zeroblob(32),'ai','["agent"]',0)"#)
        .execute(&db.0).await.unwrap();
    let tasks = db
        .assign_task(
            "issuer",
            &["ai".into()],
            "deploy",
            "",
            Default::default(),
            None,
        )
        .await
        .unwrap();
    let id = &tasks[0].id;
    let old = db.claim_task("ai", id).await.unwrap();
    let item = db
        .create_interaction(NewInteraction {
            id: crate::new_id(),
            route: None,
            fingerprint: [1; 32],
            task: Some((id, &old.lease)),
            message_key_id: "ai",
            key_id: "ai",
            sender: None,
            recipient: "",
            message: &Message {
                title: "Proceed?".into(),
                ..Default::default()
            },
            request_key: None,
            resume_only: false,
            form: &Form::parse(":::buttons\n- [Yes](yes)\n:::").unwrap(),
            expires_in_ms: 3600000,
            retention_ms: 86400000,
        })
        .await
        .unwrap();
    db.reply_to_interaction(
        &user.id,
        item.inbox_id,
        &Reply::Action {
            value: "yes".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        db.task_question("ai", &item.id, &old.lease)
            .await
            .unwrap()
            .status(),
        "answered"
    );
    sqlx::query("UPDATE agent_tasks SET lease_until=1 WHERE id=?")
        .bind(id)
        .execute(&db.0)
        .await
        .unwrap();
    let new = db.claim_task("ai", id).await.unwrap();
    for lease in [old.lease, new.lease] {
        assert!(matches!(
            db.task_question("ai", &item.id, &lease).await,
            Err(DataError::Missing)
        ));
    }
}
