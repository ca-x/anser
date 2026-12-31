//! Device groups are selectors, never sessions. Expand them under the same
//! SQLite write transaction that records the immutable delivery snapshot.
use crate::{DataError, Result, Store, manage::conflict, new_id, now_ms};
use serde::Serialize;
use sqlx::SqliteConnection;
use std::collections::BTreeSet;

#[derive(Serialize, sqlx::FromRow)]
pub struct DeviceGroup {
    pub id: String,
    pub name: String,
    pub revision: i64,
    #[sqlx(json)]
    pub clients: Vec<String>,
    pub active: i64,
}

pub(crate) async fn expand(
    tx: &mut SqliteConnection,
    selectors: &[String],
    now: i64,
) -> Result<Vec<String>> {
    let rows: Vec<(String,String)> = sqlx::query_as("SELECT selector,client_id FROM inbox_device_selectors WHERE selector IN (SELECT value FROM json_each(?)) AND expires_at>?")
        .bind(serde_json::to_string(selectors)?).bind(now).fetch_all(tx).await?;
    let matched = rows
        .iter()
        .map(|(selector, _)| selector)
        .collect::<BTreeSet<_>>()
        .len();
    let clients = rows.into_iter().map(|(_, id)| id).collect::<BTreeSet<_>>();
    if matched != selectors.len() || !(1..=100).contains(&clients.len()) {
        return Err(DataError::Missing);
    }
    Ok(clients.into_iter().collect())
}

impl Store {
    pub async fn device_groups(&self) -> Result<Vec<DeviceGroup>> {
        Ok(sqlx::query_as("SELECT g.id,g.name,g.revision,
            (SELECT json_group_array(client_id ORDER BY client_id) FROM device_group_members WHERE group_id=g.id) clients,
            (SELECT count(*) FROM inbox_device_selectors WHERE selector=g.id AND expires_at>?) active
            FROM device_groups g ORDER BY g.name,g.id")
            .bind(now_ms()).fetch_all(&self.0).await?)
    }

    pub async fn save_device_group(
        &self,
        existing: Option<(&str, i64)>,
        name: &str,
        clients: &[String],
    ) -> Result<String> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let members = serde_json::to_string(clients)?;
        let n:i64=sqlx::query_scalar("SELECT count(*) FROM paired_inbox_targets WHERE expires_at>? AND id IN (SELECT value FROM json_each(?))")
            .bind(now_ms()).bind(&members).fetch_one(&mut *tx).await?;
        if !(1..=100).contains(&n) || n as usize != clients.len() {
            return Err(DataError::Missing);
        }
        let id = if let Some((id, revision)) = existing {
            let changed = sqlx::query(
                "UPDATE device_groups SET name=?,revision=revision+1 WHERE id=? AND revision=?",
            )
            .bind(name)
            .bind(id)
            .bind(revision)
            .execute(&mut *tx)
            .await
            .map_err(conflict)?;
            if changed.rows_affected() != 1 {
                return Err(DataError::Conflict);
            }
            sqlx::query("DELETE FROM device_group_members WHERE group_id=?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            id.to_owned()
        } else {
            let id = format!("group:{}", new_id());
            let changed=sqlx::query("INSERT INTO device_groups(id,name) SELECT ?,? WHERE (SELECT count(*) FROM device_groups)<100")
                .bind(&id).bind(name).execute(&mut *tx).await.map_err(conflict)?;
            if changed.rows_affected() != 1 {
                return Err(DataError::Conflict);
            }
            id
        };
        sqlx::query(
            "INSERT INTO device_group_members(group_id,client_id) SELECT ?,value FROM json_each(?)",
        )
        .bind(&id)
        .bind(members)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(id)
    }

    pub async fn delete_device_group(&self, id: &str, revision: i64) -> Result<()> {
        let changed=sqlx::query("DELETE FROM device_groups WHERE id=?1 AND revision=?2 AND NOT EXISTS (
            SELECT 1 FROM (SELECT policy FROM named_routes UNION ALL SELECT default_policy FROM spaces) p,
            json_each(p.policy,'$.targets') t, json_each(t.value,'$.inbox_clients') c WHERE c.value=?1)")
            .bind(id).bind(revision).execute(&self.0).await?;
        if changed.rows_affected() != 1 {
            return Err(DataError::Conflict);
        }
        Ok(())
    }
}
