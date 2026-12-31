//! User credentials, session exchange, and the native notification inbox.

use anser_core::Message;
use anser_core::api::Page;
use sea_orm::sea_query::OnConflict;
use sea_orm::{ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use serde::{Deserialize, Serialize};

use crate::entities::{topic, user, user_profile};
use crate::totp::{FactorProof, consume_factor};
use crate::{DataError, Result, Store, affected, new_id, now_ms};

#[derive(Clone, Serialize, sqlx::FromRow, sea_orm::FromQueryResult)]
pub struct User {
    pub id: String,
    pub username: String,
    #[serde(skip)]
    pub password_hash: String,
    pub admin: bool,
    pub enabled: bool,
    pub created_at: i64,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UserProfile {
    pub nickname: Option<String>,
    pub avatar: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct InboxItem {
    pub id: i64,
    pub from_username: Option<String>,
    pub topic: Option<String>,
    pub title: String,
    pub body: String,
    pub format: String,
    pub created_at: i64,
    pub read_at: Option<i64>,
    pub starred: bool,
    pub archived: bool,
    pub pinned: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interaction_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interaction_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interaction_expires_at: Option<i64>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct InboxReceipt {
    pub id: i64,
    pub message_id: String,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct PairedClient {
    pub id: String,
    pub name: String,
    pub username: String,
    pub user_id: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub expires_at: i64,
    pub enabled: bool,
}

pub struct InboxSpeech<'a> {
    pub devices: bool,
    pub message: &'a Message,
    pub speech: Option<crate::speech::SpeechWrite>,
}

impl Store {
    pub async fn session_days(&self) -> Result<u32> {
        Ok(
            sqlx::query_scalar("SELECT days FROM session_policy WHERE id=1")
                .fetch_one(&self.0)
                .await?,
        )
    }

    pub async fn set_session_days(&self, days: u32) -> Result<()> {
        let result = sqlx::query("UPDATE session_policy SET days=? WHERE id=1")
            .bind(days)
            .execute(&self.0)
            .await?;
        affected(result.rows_affected())
    }

    pub async fn profile(&self, user_id: &str) -> Result<UserProfile> {
        let profile = user_profile::Entity::find_by_id(user_id)
            .one(self.business_db())
            .await?;
        Ok(
            profile.map_or_else(UserProfile::default, |profile| UserProfile {
                nickname: profile.nickname,
                avatar: profile.avatar,
            }),
        )
    }

    pub async fn set_profile(&self, user_id: &str, profile: &UserProfile) -> Result<()> {
        user_profile::Entity::insert(user_profile::ActiveModel {
            user_id: Set(user_id.to_owned()),
            nickname: Set(profile.nickname.clone()),
            avatar: Set(profile.avatar.clone()),
        })
        .on_conflict(
            OnConflict::column(user_profile::Column::UserId)
                .update_columns([user_profile::Column::Nickname, user_profile::Column::Avatar])
                .to_owned(),
        )
        .exec_without_returning(self.business_db())
        .await?;
        Ok(())
    }

    pub async fn create_user(
        &self,
        username: &str,
        password_hash: &str,
        admin: bool,
        bootstrap: bool,
    ) -> Result<Option<User>> {
        let result = sqlx::query_as("INSERT INTO users(id,username,password_hash,admin,created_at) SELECT ?,?,?,?,? WHERE NOT ? OR NOT EXISTS(SELECT 1 FROM users) RETURNING id,username,password_hash,admin,enabled,created_at")
            .bind(new_id()).bind(username).bind(password_hash).bind(admin).bind(now_ms()).bind(bootstrap)
            .fetch_optional(&self.0).await.map_err(super::manage::conflict)?;
        Ok(result)
    }

    pub async fn user(&self, id: &str) -> Result<User> {
        user::Entity::find_by_id(id)
            .into_model::<User>()
            .one(self.business_db())
            .await?
            .ok_or(DataError::Missing)
    }

    pub async fn user_named(&self, name: &str) -> Result<User> {
        user::Entity::find()
            .filter(user::Column::Username.eq(name))
            .into_model::<User>()
            .one(self.business_db())
            .await?
            .ok_or(DataError::Missing)
    }

    pub async fn users(&self, after: &str, limit: u32) -> Result<Page<User>> {
        let mut users = user::Entity::find()
            .filter(user::Column::Username.gt(after))
            .order_by_asc(user::Column::Username)
            .limit(u64::from(limit) + 1)
            .into_model::<User>()
            .all(self.business_db())
            .await?;
        Ok(super::manage::page(&mut users, limit, |value| {
            &value.username
        }))
    }

    pub async fn update_user(
        &self,
        id: &str,
        enabled: Option<bool>,
        admin: Option<bool>,
        password: Option<&str>,
    ) -> Result<User> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let user: User = sqlx::query_as(
            "SELECT id,username,password_hash,admin,enabled,created_at FROM users WHERE id=?",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DataError::Missing)?;
        if user.admin && user.enabled && (admin == Some(false) || enabled == Some(false)) {
            let admins: i64 =
                sqlx::query_scalar("SELECT count(*) FROM users WHERE admin=1 AND enabled=1")
                    .fetch_one(&mut *tx)
                    .await?;
            if admins < 2 {
                return Err(DataError::Conflict);
            }
        }
        let result = sqlx::query_as("UPDATE users SET enabled=COALESCE(?,enabled),admin=COALESCE(?,admin),password_hash=COALESCE(?,password_hash) WHERE id=? RETURNING id,username,password_hash,admin,enabled,created_at")
            .bind(enabled).bind(admin).bind(password).bind(id).fetch_one(&mut *tx).await?;
        if password.is_some() || enabled == Some(false) || admin.is_some() {
            sqlx::query("UPDATE api_keys SET enabled=0 WHERE user_id=? AND session=1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM pair_codes WHERE user_id=?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(result)
    }

    pub async fn topic_password(&self, topic: &str) -> Result<Option<String>> {
        topic::in_default_space()
            .filter(topic::Column::Name.eq(topic))
            .select_only()
            .column(topic::Column::PasswordHash)
            .into_tuple::<Option<String>>()
            .one(self.business_db())
            .await?
            .ok_or(DataError::Missing)
    }

    pub async fn topic_membership(&self, topic: &str, user_id: &str) -> Result<bool> {
        let exists: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM subscriptions s JOIN topics t ON t.id=s.topic_id WHERE t.space_id='default' AND t.name=? AND s.user_id=?)")
            .bind(topic).bind(user_id).fetch_one(&self.0).await?;
        Ok(exists != 0)
    }

    pub async fn create_session(
        &self,
        id: &str,
        hash: &[u8],
        user_id: &str,
        expected_password: &str,
        factor: Option<FactorProof<'_>>,
    ) -> Result<User> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let user = session(&mut tx, id, hash, user_id, Some(expected_password)).await?;
        consume_factor(&mut tx, user_id, factor).await?;
        tx.commit().await?;
        Ok(user)
    }

    pub async fn revoke_session(&self, id: &str) -> Result<()> {
        let result = sqlx::query("UPDATE api_keys SET enabled=0 WHERE id=? AND session=1")
            .bind(id)
            .execute(&self.0)
            .await?;
        affected(result.rows_affected())
    }

    pub async fn active_user_session(&self, id: &str, user_id: &str) -> Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM api_keys k JOIN users u ON u.id=k.user_id WHERE k.id=? AND u.id=? AND k.enabled=1 AND u.enabled=1 AND k.session=1 AND k.expires_at>?)")
            .bind(id).bind(user_id).bind(now_ms()).fetch_one(&self.0).await?)
    }

    pub async fn paired_clients(&self, after: &str, limit: u32) -> Result<Page<PairedClient>> {
        let mut clients = sqlx::query_as::<_, PairedClient>(
            "SELECT k.id,k.name,u.username,u.id AS user_id,k.created_at,k.last_used_at,k.expires_at,(k.enabled AND u.enabled) AS enabled
             FROM api_keys k JOIN users u ON u.id=k.user_id
             WHERE k.paired=1 AND k.session=1 AND (?='' OR (k.created_at,k.id)<(SELECT created_at,id FROM api_keys WHERE id=?))
             ORDER BY k.created_at DESC,k.id DESC LIMIT ?"
        ).bind(after).bind(after).bind(limit + 1).fetch_all(&self.0).await?;
        Ok(super::manage::page(&mut clients, limit, |client| {
            &client.id
        }))
    }

    pub async fn rename_paired_client(&self, id: &str, name: &str) -> Result<()> {
        let result =
            sqlx::query("UPDATE api_keys SET name=? WHERE paired=1 AND session=1 AND id=?")
                .bind(name)
                .bind(id)
                .execute(&self.0)
                .await?;
        affected(result.rows_affected())
    }

    pub async fn revoke_paired_client(&self, id: &str) -> Result<()> {
        let result =
            sqlx::query("UPDATE api_keys SET enabled=0 WHERE paired=1 AND session=1 AND id=?")
                .bind(id)
                .execute(&self.0)
                .await?;
        affected(result.rows_affected())
    }

    pub async fn make_pair(
        &self,
        user_id: &str,
        key_id: &str,
        hash: &[u8],
        expiry: i64,
        name: &str,
    ) -> Result<()> {
        let result = sqlx::query("INSERT INTO pair_codes(user_id,code_hash,expires_at,client_name,issuer_id) SELECT u.id,?,?,?,k.id FROM users u JOIN api_keys k ON k.user_id=u.id WHERE u.id=? AND k.id=? AND u.enabled=1 AND k.enabled=1 AND k.session=1 AND k.expires_at>?")
            .bind(hash).bind(expiry).bind(name).bind(user_id).bind(key_id).bind(now_ms()).execute(&self.0).await?;
        affected(result.rows_affected())
    }

    pub async fn exchange_pair(
        &self,
        code_hash: &[u8],
        device_name: &str,
        id: &str,
        hash: &[u8],
    ) -> Result<User> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let (user, name): (String, String) = sqlx::query_as(
            "DELETE FROM pair_codes WHERE code_hash=? AND expires_at>? AND (issuer_id IS NULL OR EXISTS(SELECT 1 FROM api_keys WHERE id=issuer_id AND enabled=1 AND expires_at>?)) RETURNING user_id,client_name",
        )
        .bind(code_hash)
        .bind(now_ms())
        .bind(now_ms())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DataError::Missing)?;
        let user = session(&mut tx, id, hash, &user, None).await?;
        sqlx::query("UPDATE api_keys SET paired=1,name=? WHERE id=?")
            .bind(if name.is_empty() { device_name } else { &name })
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(user)
    }

    pub async fn inbox(
        &self,
        key_id: &str,
        user_id: &str,
        after: Option<i64>,
        limit: u32,
    ) -> Result<Page<InboxItem>> {
        self.inbox_page(key_id, user_id, after, limit, None).await
    }

    pub async fn search_inbox(
        &self,
        key: &str,
        user: &str,
        search: &InboxSearch,
    ) -> Result<Page<InboxItem>> {
        self.inbox_page(
            key,
            user,
            None,
            search.limit.unwrap_or(50).clamp(1, 100),
            Some(search),
        )
        .await
    }

    async fn inbox_page(
        &self,
        key_id: &str,
        user_id: &str,
        after: Option<i64>,
        limit: u32,
        search: Option<&InboxSearch>,
    ) -> Result<Page<InboxItem>> {
        let mut values = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
            "SELECT i.starred,i.pinned,i.archived,i.id,i.from_username,i.topic,i.title,i.body,i.format,i.created_at,i.read_at,
              '/v1/speech/audio/' || audio.token || '.mp3' AS audio_path, a.id AS interaction_id,a.expires_at AS interaction_expires_at,CASE WHEN a.id IS NULL THEN NULL WHEN a.reply IS NOT NULL THEN 'answered' WHEN a.cancelled_at IS NOT NULL THEN 'cancelled' WHEN a.expires_at<=CAST(unixepoch('subsec')*1000 AS INTEGER) THEN 'expired' ELSE 'pending' END interaction_status
             FROM inbox i LEFT JOIN interactions a ON a.inbox_id=i.id
             LEFT JOIN notification_audio audio ON i.include_audio=1 AND COALESCE(i.message_id,i.client_message_id)=audio.message_id
             AND audio.expires_at>",
        );
        values
            .push_bind(now_ms())
            .push(" WHERE i.user_id=")
            .push_bind(user_id)
            .push(" AND (i.client_id IS NULL OR i.client_id=")
            .push_bind(key_id)
            .push(")");
        if let Some(filter) = search {
            if let Some(before) = filter.cursor {
                values.push(" AND i.id<").push_bind(before);
            }
            if let Some(v) = filter.archived {
                values.push(" AND i.archived=").push_bind(v);
            }
            if let Some(v) = filter.starred {
                values.push(" AND i.starred=").push_bind(v);
            }
            if let Some(v) = filter.pinned {
                values.push(" AND i.pinned=").push_bind(v);
            }
            if filter.pending == Some(true) {
                values
                    .push(" AND a.reply IS NULL AND a.cancelled_at IS NULL AND a.expires_at>")
                    .push_bind(now_ms());
            }
            if let Some(v) = filter.unread {
                values.push(" AND (i.read_at IS NULL)=").push_bind(v);
            }
            let q = filter.q.trim();
            if q.chars().count() >= 3 {
                let literal = format!("\"{}\"", q.replace('"', "\"\""));
                values
                    .push(" AND i.id IN (SELECT rowid FROM inbox_fts WHERE inbox_fts MATCH ")
                    .push_bind(literal)
                    .push(")");
            } else if !q.is_empty() {
                values.push(" AND instr(lower(i.title||char(0)||i.body||char(0)||coalesce(i.topic,'')||char(0)||coalesce(i.from_username,'')),lower(").push_bind(q).push("))>0");
            }
            values
                .push(" ORDER BY i.id DESC LIMIT ")
                .push_bind(limit + 1);
            let mut items = values
                .build_query_as::<InboxItem>()
                .fetch_all(&self.0)
                .await?;
            let more = items.len() > limit as usize;
            items.truncate(limit as usize);
            let next_cursor = items
                .last()
                .filter(|_| more)
                .map(|item| item.id.to_string());
            return Ok(Page { items, next_cursor });
        }
        if let Some(after) = after {
            values
                .push(" AND i.id>")
                .push_bind(after)
                .push(" ORDER BY i.id");
        } else {
            values.push(" ORDER BY i.id DESC");
        }
        values.push(" LIMIT ").push_bind(limit);
        let mut items = values
            .build_query_as::<InboxItem>()
            .fetch_all(&self.0)
            .await?;
        if after.is_none() {
            items.reverse();
        }
        let next_cursor = Some(
            items
                .last()
                .map_or(after.unwrap_or_default(), |item| item.id)
                .to_string(),
        );
        Ok(Page { items, next_cursor })
    }

    pub async fn read_inbox(&self, key_id: &str, user_id: &str, id: i64) -> Result<()> {
        let result =
            sqlx::query("UPDATE inbox SET read_at=COALESCE(read_at,?) WHERE id=? AND user_id=? AND (client_id IS NULL OR client_id=?)")
                .bind(now_ms())
                .bind(id)
                .bind(user_id).bind(key_id)
                .execute(&self.0)
                .await?;
        affected(result.rows_affected())
    }

    pub async fn enabled_inbox_clients(&self, ids: &[String]) -> Result<bool> {
        let mut conn = self.0.acquire().await?;
        match crate::device_groups::expand(&mut conn, ids, now_ms()).await {
            Ok(_) => Ok(true),
            Err(DataError::Missing) => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub async fn enabled_inbox_users(&self, ids: &[String]) -> Result<bool> {
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM users WHERE enabled=1 AND id IN (SELECT value FROM json_each(?))",
        )
        .bind(serde_json::to_string(ids)?)
        .fetch_one(&self.0)
        .await?;
        Ok(n == ids.len() as i64)
    }

    pub async fn send_inbox(
        &self,
        key_id: &str,
        sender: Option<&str>,
        recipient: &str,
        message: &Message,
        idempotency_key: Option<&str>,
        retention_ms: i64,
    ) -> Result<InboxReceipt> {
        self.send_inbox_with_speech(
            key_id,
            sender,
            &[recipient],
            InboxSpeech {
                devices: false,
                message,
                speech: None,
            },
            idempotency_key,
            retention_ms,
        )
        .await
    }

    pub async fn send_inbox_with_speech(
        &self,
        key_id: &str,
        sender: Option<&str>,
        recipient: &[&str],
        input: InboxSpeech<'_>,
        idempotency_key: Option<&str>,
        retention_ms: i64,
    ) -> Result<InboxReceipt> {
        let InboxSpeech {
            message,
            speech,
            devices,
        } = input;
        // Published messages use the raw validated key. Spaces cannot occur in a client key.
        let prefix = if speech.is_some() {
            "inbox speech"
        } else {
            "inbox"
        };
        let request_key = idempotency_key.map(|key| format!("{prefix} {key}"));
        let _writer = self.2.lock().await;
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let now = now_ms();
        if let Some(key) = &request_key
            && let Some(receipt) = sqlx::query_as(
                "SELECT inbox_id AS id,message_id FROM idempotency
                WHERE key_id=? AND request_key=? AND expires_at>? AND inbox_id IS NOT NULL",
            )
            .bind(key_id)
            .bind(key)
            .bind(now)
            .fetch_optional(&mut *tx)
            .await?
        {
            tx.commit().await?;
            return Ok(receipt);
        }
        let receipt = enqueue_inbox(
            &mut tx,
            key_id,
            sender,
            recipient,
            InboxSpeech {
                message,
                speech,
                devices,
            },
            now,
            retention_ms,
        )
        .await?;
        if let Some(key) = &request_key {
            crate::queue::remember_receipt(
                &mut tx,
                key_id,
                key,
                &receipt.message_id,
                Some(receipt.id),
                now,
            )
            .await?;
        }
        tx.commit().await?;
        Ok(receipt)
    }
}

pub(crate) async fn enqueue_inbox(
    tx: &mut sqlx::SqliteConnection,
    key_id: &str,
    sender: Option<&str>,
    recipient: &[&str],
    input: InboxSpeech<'_>,
    now: i64,
    retention_ms: i64,
) -> Result<InboxReceipt> {
    let InboxSpeech {
        message,
        speech,
        devices,
    } = input;
    let expanded;
    let refs;
    let recipient = if devices {
        let selectors = recipient.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        expanded = crate::device_groups::expand(tx, &selectors, now).await?;
        refs = expanded.iter().map(String::as_str).collect::<Vec<_>>();
        refs.as_slice()
    } else {
        recipient
    };
    let body = serde_json::to_string(message)?;
    let format = serde_json::to_value(message.format)?;
    let message_id = new_id();
    sqlx::query("INSERT INTO messages(id,key_id,body,request,status,inbox_deliveries,inbox_recipient,created_at,retain_until)
        VALUES(?1,?2,?3,?3,'success',?4,?5,?6,?7)")
        .bind(&message_id).bind(key_id).bind(body).bind(recipient.len() as i64).bind(match recipient { [one] if !devices=>Some(*one), _=>None }).bind(now).bind(now.saturating_add(retention_ms))
        .execute(&mut *tx).await?;
    if let Some(speech) = speech {
        speech.insert(tx, &message_id, now, retention_ms).await?;
    }
    let ids: Vec<i64> = sqlx::query_scalar(
        if devices {"INSERT INTO inbox(user_id,client_id,client_message_id,from_username,title,body,format,created_at)
        SELECT user_id,id,?1,?2,?3,?4,?5,?6 FROM paired_inbox_targets WHERE id IN (SELECT value FROM json_each(?7)) AND expires_at>?6 RETURNING inbox.id"} else {
        "INSERT INTO inbox(user_id,message_id,from_username,title,body,format,created_at)
        SELECT id,?,?,?,?,?,? FROM users WHERE username IN (SELECT value FROM json_each(?)) AND enabled=1 RETURNING id"},
    )
    .bind(&message_id)
    .bind(sender)
    .bind(&message.title)
    .bind(&message.body)
    .bind(format.as_str().unwrap_or("text"))
    .bind(now)
    .bind(serde_json::to_string(recipient)?)
    .fetch_all(&mut *tx).await?;
    if ids.len() != recipient.len() {
        return Err(DataError::Missing);
    }
    let id = *ids.first().ok_or(DataError::Missing)?;
    Ok(InboxReceipt { id, message_id })
}

async fn session(
    tx: &mut sqlx::SqliteConnection,
    id: &str,
    hash: &[u8],
    user_id: &str,
    expected_password: Option<&str>,
) -> Result<User> {
    let user: User = sqlx::query_as("SELECT id,username,password_hash,admin,enabled,created_at FROM users WHERE id=? AND enabled=1 AND (? IS NULL OR password_hash=?)")
        .bind(user_id).bind(expected_password).bind(expected_password).fetch_optional(&mut *tx).await?.ok_or(DataError::Missing)?;
    let scopes = if user.admin {
        r#"["send","subscribe","admin"]"#
    } else {
        r#"["send","subscribe"]"#
    };
    // Apply the policy in the same write transaction that issues the session.
    let days: u32 = sqlx::query_scalar("SELECT days FROM session_policy WHERE id=1")
        .fetch_one(&mut *tx)
        .await?;
    let now = now_ms();
    sqlx::query("INSERT INTO api_keys(id,secret_hash,name,scopes,expires_at,created_at,user_id,session) VALUES(?,?,?,?,?,?,?,1)")
        .bind(id).bind(hash).bind("login session").bind(scopes).bind(now + i64::from(days)*86_400_000).bind(now)
        .bind(user_id).execute(tx).await?;
    Ok(user)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InboxPatch {
    pub ids: Vec<i64>,
    pub read: Option<bool>,
    pub starred: Option<bool>,
    pub archived: Option<bool>,
    pub pinned: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct InboxSearch {
    pub q: String,
    pub cursor: Option<i64>,
    pub limit: Option<u32>,
    pub archived: Option<bool>,
    pub starred: Option<bool>,
    pub pinned: Option<bool>,
    pub unread: Option<bool>,
    pub pending: Option<bool>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct InboxChange {
    revision: i64,
    id: i64,
    deleted: bool,
    interaction_status: Option<String>,
    read_at: Option<i64>,
    starred: Option<bool>,
    archived: Option<bool>,
    pinned: Option<bool>,
}

#[derive(Serialize)]
pub struct InboxChanges {
    pub revision: i64,
    pub reset: bool,
    pub more: bool,
    pub items: Vec<InboxChange>,
}

impl Store {
    pub async fn patch_inbox(&self, key: &str, user: &str, patch: &InboxPatch) -> Result<()> {
        let mut tx = self.0.begin().await?;
        let count=sqlx::query("UPDATE inbox SET
            read_at=CASE ? WHEN 1 THEN COALESCE(read_at,?) WHEN 0 THEN NULL ELSE read_at END,
            starred=COALESCE(?,starred),archived=COALESCE(?,archived),pinned=COALESCE(?,pinned)
            WHERE user_id=? AND (client_id IS NULL OR client_id=?) AND id IN (SELECT value FROM json_each(?))")
            .bind(patch.read).bind(now_ms()).bind(patch.starred).bind(patch.archived).bind(patch.pinned)
            .bind(user).bind(key).bind(serde_json::to_string(&patch.ids)?)
            .execute(&mut *tx).await?.rows_affected();
        if count != patch.ids.len() as u64 {
            tx.rollback().await?;
            return Err(DataError::Missing);
        }
        tx.commit().await?;
        Ok(())
    }

    // Obtain the baseline before fetching the trailing window. Replaying a
    // change already in that window is safe: events carry absolute state.
    pub async fn inbox_changes(
        &self,
        key: &str,
        user: &str,
        after: Option<i64>,
    ) -> Result<InboxChanges> {
        let mut tx = self.0.begin().await?;
        let high: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(revision),0) FROM inbox_changes")
            .fetch_one(&mut *tx)
            .await?;
        let reset = after.is_some_and(|r| r < high - 10000 || r > high);
        let mut items = Vec::new();
        if let Some(after) = after.filter(|r| !reset && *r < high) {
            items=sqlx::query_as::<_,InboxChange>("SELECT c.revision,c.inbox_id AS id,i.id IS NULL AS deleted,i.read_at,i.starred,i.archived,i.pinned,
                (SELECT CASE WHEN a.reply IS NOT NULL THEN 'answered' WHEN a.cancelled_at IS NOT NULL THEN 'cancelled' WHEN a.expires_at<=CAST(unixepoch('subsec')*1000 AS INTEGER) THEN 'expired' ELSE 'pending' END FROM interactions a WHERE a.inbox_id=i.id) interaction_status
                FROM inbox_changes c LEFT JOIN inbox i ON i.id=c.inbox_id AND i.user_id=c.user_id AND i.client_id IS c.client_id
                WHERE c.user_id=? AND (c.client_id IS NULL OR c.client_id=?) AND c.revision>? ORDER BY c.revision LIMIT 101")
                .bind(user).bind(key).bind(after).fetch_all(&mut *tx).await?;
        }
        tx.commit().await?;
        let more = items.len() > 100;
        items.truncate(100);
        let revision = items
            .last()
            .filter(|_| more)
            .map_or(high, |item| item.revision);
        Ok(InboxChanges {
            items,
            revision,
            reset,
            more,
        })
    }
}

#[cfg(test)]
mod inbox_tests {
    use super::*;

    #[tokio::test]
    async fn index_upgrade_search_pagination_and_change_recovery() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let migrations = sqlx::migrate!();
        migrations.run_to(29, &pool).await.unwrap();
        sqlx::raw_sql("INSERT INTO users(id,username,password_hash,admin,created_at) VALUES
          ('a','alice','hash',0,0),('b','bob','hash',0,0);
          INSERT INTO inbox(user_id,title,body,format,created_at) VALUES
          ('a','部署','构建已完成','text',0),('a','部署','构建已完成 100%','text',1),('b','部署','构建已完成','text',1);")
          .execute(&pool).await.unwrap();
        migrations.run(&pool).await.unwrap();
        let db = sea_orm::SqlxSqliteConnector::from_sqlx_sqlite_pool(pool.clone());
        let store = Store(pool, db, tokio::sync::Mutex::new(()));
        let mut query = InboxSearch {
            q: "构建已完成".into(),
            limit: Some(1),
            ..Default::default()
        };
        let first = store.search_inbox("laptop", "a", &query).await.unwrap();
        assert_eq!(first.items[0].id, 2);
        query.cursor = Some(first.next_cursor.unwrap().parse().unwrap());
        let second = store.search_inbox("laptop", "a", &query).await.unwrap();
        assert_eq!(second.items[0].id, 1);
        assert!(second.next_cursor.is_none());
        query.cursor = None;
        query.q = "%".into();
        assert_eq!(
            store
                .search_inbox("laptop", "a", &query)
                .await
                .unwrap()
                .items[0]
                .id,
            2
        );
        query.q = "\" OR *".into();
        assert!(
            store
                .search_inbox("laptop", "a", &query)
                .await
                .unwrap()
                .items
                .is_empty()
        );
        store.read_inbox("laptop", "a", 2).await.unwrap();
        store.read_inbox("laptop", "a", 2).await.unwrap();
        let delta = store.inbox_changes("phone", "a", Some(0)).await.unwrap();
        assert_eq!(delta.items.len(), 1);
        assert!(delta.items[0].read_at.is_some());
        assert!(
            store
                .inbox_changes("phone", "b", Some(0))
                .await
                .unwrap()
                .items
                .is_empty()
        );
        sqlx::query("DELETE FROM inbox WHERE id=2")
            .execute(&store.0)
            .await
            .unwrap();
        let deletion = store
            .inbox_changes("phone", "a", Some(delta.revision))
            .await
            .unwrap();
        assert!(deletion.items[0].deleted);
        query.q = "100%".into();
        assert!(
            store
                .search_inbox("laptop", "a", &query)
                .await
                .unwrap()
                .items
                .is_empty()
        );
        sqlx::query("INSERT INTO inbox_changes(revision,user_id,inbox_id) VALUES(10004,'a',1)")
            .execute(&store.0)
            .await
            .unwrap();
        assert!(
            store
                .inbox_changes("phone", "a", Some(1))
                .await
                .unwrap()
                .reset
        );
    }
}
