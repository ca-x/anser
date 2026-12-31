//! An agent is a restricted API key. Rotation preserves the mailbox; leases fence stale workers.
use crate::{DataError, Result, Store, new_id, now_ms};
use anser_core::api::Page;
use serde::Serialize;

const LEASE_MS: i64 = 300_000;
#[derive(Serialize, sqlx::FromRow)]
pub struct Task {
    pub id: String,
    pub agent_id: String,
    pub batch_id: String,
    title: String,
    body: String,
    status: String,
    lease_until: Option<i64>,
    result: Option<String>,
    created_at: i64,
    updated_at: i64,
}
#[derive(Serialize)]
pub struct Claim {
    pub task: Task,
    pub lease: String,
}

impl Store {
    pub async fn assign_task(
        &self,
        issuer: &str,
        agents: &[String],
        title: &str,
        body: &str,
        key: Option<&str>,
    ) -> Result<Vec<Task>> {
        let mut ids = agents.to_vec();
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() || ids.len() > 100 {
            return Err(DataError::Conflict);
        }
        let _writer = self.2.lock().await;
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        if let Some(key) = key {
            let old = sqlx::query_as::<_, Task>(
                "SELECT * FROM agent_tasks WHERE issuer=? AND request_key=? ORDER BY agent_id",
            )
            .bind(issuer)
            .bind(key)
            .fetch_all(&mut *tx)
            .await?;
            if !old.is_empty() {
                if old.iter().map(|t| &t.agent_id).ne(ids.iter())
                    || old.iter().any(|t| t.title != title || t.body != body)
                {
                    return Err(DataError::Conflict);
                }
                tx.commit().await?;
                return Ok(old);
            }
        }
        let now = now_ms();
        let batch = new_id();
        let mut tasks = Vec::with_capacity(ids.len());
        for agent in ids {
            let task = sqlx::query_as("INSERT INTO agent_tasks(id,batch_id,agent_id,issuer,title,body,request_key,created_at,updated_at)
                SELECT ?1,?2,id,?3,?4,?5,?6,?7,?7 FROM api_keys WHERE id=?8 AND enabled=1 AND session=0 AND topic_prefix IS NULL
                AND (expires_at IS NULL OR expires_at>?7) AND json_extract(scopes,'$[0]')='agent' AND json_array_length(scopes)=1 RETURNING *")
                .bind(new_id()).bind(&batch).bind(issuer).bind(title).bind(body).bind(key).bind(now).bind(agent)
                .fetch_optional(&mut *tx).await?.ok_or(DataError::Missing)?;
            tasks.push(task);
        }
        tx.commit().await?;
        Ok(tasks)
    }
    // Include lease expiry: it makes a task claimable without an UPDATE.
    pub async fn agent_revision(&self, id: &str, hash: &[u8]) -> Result<Option<(i64, i64)>> {
        Ok(sqlx::query_as("SELECT inbox_revision,(SELECT count(*) FROM agent_tasks WHERE agent_id=?1 AND lease_until<=?3)
            FROM api_keys WHERE id=?1 AND secret_hash=?2 AND enabled=1 AND (expires_at IS NULL OR expires_at>?3)
            AND session=0 AND topic_prefix IS NULL AND json_extract(scopes,'$[0]')='agent' AND json_array_length(scopes)=1")
            .bind(id).bind(hash).bind(now_ms()).fetch_optional(&self.0).await?)
    }
    pub async fn agent_task(&self, agent: Option<&str>, id: &str) -> Result<Task> {
        sqlx::query_as("SELECT id,batch_id,agent_id,title,body,CASE WHEN lease_until<=?1 THEN 'pending' ELSE status END status,
            CASE WHEN lease_until>?1 THEN lease_until END lease_until,result,created_at,updated_at FROM agent_tasks WHERE id=?2 AND (?3 IS NULL OR agent_id=?3)")
            .bind(now_ms()).bind(id).bind(agent).fetch_optional(&self.0).await?.ok_or(DataError::Missing)
    }
    pub async fn agent_tasks(
        &self,
        agent: Option<&str>,
        after: &str,
        limit: u32,
    ) -> Result<Page<Task>> {
        // Keep sparse mailboxes indexable instead of scanning global history on every poll.
        let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
            "SELECT id,batch_id,agent_id,title,body,CASE WHEN lease_until<=",
        );
        let now = now_ms();
        query
            .push_bind(now)
            .push(" THEN 'pending' ELSE status END status, CASE WHEN lease_until>")
            .push_bind(now)
            .push(
                " THEN lease_until END lease_until,result,created_at,updated_at
            FROM agent_tasks WHERE 1=1",
            );
        if let Some(id) = agent {
            query
                .push(" AND status IN ('pending','running') AND agent_id=")
                .push_bind(id);
        }
        if !after.is_empty() {
            query
                .push(" AND (created_at,id)<(SELECT created_at,id FROM agent_tasks WHERE id=")
                .push_bind(after);
            if let Some(id) = agent {
                query.push(" AND agent_id=").push_bind(id);
            }
            query.push(")");
        }
        query
            .push(" ORDER BY created_at DESC,id DESC LIMIT ")
            .push_bind(limit + 1);
        let mut tasks = query.build_query_as::<Task>().fetch_all(&self.0).await?;
        Ok(crate::manage::page(&mut tasks, limit, |t| &t.id))
    }
    pub async fn claim_task(&self, agent: &str, id: &str) -> Result<Claim> {
        let _writer = self.2.lock().await;
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let now = now_ms();
        let lease = new_id();
        let task = sqlx::query_as("UPDATE agent_tasks SET status='running',lease=?1,lease_until=?2,updated_at=?3 WHERE id=?4 AND agent_id=?5 AND (status='pending' OR (status='running' AND lease_until<=?3)) RETURNING *")
      .bind(&lease).bind(now+LEASE_MS).bind(now).bind(id).bind(agent).fetch_optional(&mut *tx).await?.ok_or(DataError::Missing)?;
        tx.commit().await?;
        Ok(Claim { task, lease })
    }
    pub async fn report_task(
        &self,
        agent: &str,
        id: &str,
        lease: &str,
        status: &str,
        result: Option<&str>,
    ) -> Result<Task> {
        let _writer = self.2.lock().await;
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let now = now_ms();
        let task = sqlx::query_as("UPDATE agent_tasks SET status=?1,result=coalesce(?2,result),updated_at=?3,lease=CASE WHEN ?1='running' THEN lease END,lease_until=CASE WHEN ?1='running' THEN ?4 END
      WHERE id=?5 AND agent_id=?6 AND lease=?7 AND status='running' AND lease_until>?3 RETURNING *")
      .bind(status).bind(result).bind(now).bind(now+LEASE_MS).bind(id).bind(agent).bind(lease).fetch_optional(&mut *tx).await?.ok_or(DataError::Missing)?;
        tx.commit().await?;
        Ok(task)
    }
    pub async fn cancel_task(&self, id: &str) -> Result<Task> {
        let _writer = self.2.lock().await;
        sqlx::query_as("UPDATE agent_tasks SET status='cancelled',lease=NULL,lease_until=NULL,updated_at=? WHERE id=? AND status IN ('pending','running') RETURNING *")
      .bind(now_ms()).bind(id).fetch_optional(&self.0).await?.ok_or(DataError::Missing)
    }
}

#[tokio::test]
async fn expired_worker_cannot_renew_or_finish_after_reclaim() {
    let temp = tempfile::tempdir().unwrap();
    let db = Store::open(&temp.path().join("tasks.db")).await.unwrap();
    sqlx::query(r#"INSERT INTO api_keys(id,secret_hash,name,scopes,created_at) VALUES('ai',zeroblob(32),'ai','["agent"]',0)"#).execute(&db.0).await.unwrap();
    let tasks = db
        .assign_task("admin", &["ai".into()], "title", "", None)
        .await
        .unwrap();
    let id = &tasks[0].id;
    let old = db.claim_task("ai", id).await.unwrap();
    sqlx::query("UPDATE agent_tasks SET lease_until=1 WHERE id=?")
        .bind(id)
        .execute(&db.0)
        .await
        .unwrap();
    assert!(
        db.report_task("ai", id, &old.lease, "running", None)
            .await
            .is_err()
    );
    let new = db.claim_task("ai", id).await.unwrap();
    assert_ne!(old.lease, new.lease);
    assert!(
        db.report_task("ai", id, &old.lease, "completed", None)
            .await
            .is_err()
    );
    db.report_task("ai", id, &new.lease, "running", Some("working"))
        .await
        .unwrap();
    db.report_task("ai", id, &new.lease, "completed", Some("done"))
        .await
        .unwrap();
    assert!(db.claim_task("ai", id).await.is_err());
    assert_eq!(
        db.agent_task(Some("ai"), id)
            .await
            .unwrap()
            .result
            .as_deref(),
        Some("done")
    );
}
