//! Integrations in SQLite, with their secrets encrypted.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use super::{Integration, def};
use crate::crypto::SecretBox;
use crate::db::{self, DbResult, clip, is_http};

#[derive(Clone, Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationRow {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub url: String,
    pub external_url: String,
    pub app_id: Option<String>,
}

/// What the edit form may see: secret values only for public kinds (usernames and such).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationForm {
    #[serde(flatten)]
    pub row: IntegrationRow,
    /// kind -> value for public secrets, or null for saved write-only ones.
    pub secrets: BTreeMap<String, Option<String>>,
}

pub async fn list(pool: &SqlitePool) -> DbResult<Vec<IntegrationRow>> {
    sqlx::query_as("SELECT id, name, kind, url, external_url, app_id FROM integrations ORDER BY name COLLATE NOCASE")
        .fetch_all(pool)
        .await
}

pub async fn row(pool: &SqlitePool, id: &str) -> DbResult<Option<IntegrationRow>> {
    sqlx::query_as(
        "SELECT id, name, kind, url, external_url, app_id FROM integrations WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn form(
    pool: &SqlitePool,
    sb: &SecretBox,
    id: &str,
) -> DbResult<Option<IntegrationForm>> {
    let Some(row) = row(pool, id).await? else {
        return Ok(None);
    };
    let secrets: Vec<(String, String)> =
        sqlx::query_as("SELECT kind, value FROM integration_secrets WHERE integration_id = ?")
            .bind(id)
            .fetch_all(pool)
            .await?;
    let secrets = secrets
        .into_iter()
        .map(|(k, v)| {
            let shown = super::secret_is_public(&k).then(|| sb.open(&v).unwrap_or_default());
            (k, shown)
        })
        .collect();
    Ok(Some(IntegrationForm { row, secrets }))
}

/// The integration with secrets decrypted, for calling it.
pub async fn load(pool: &SqlitePool, sb: &SecretBox, id: &str) -> DbResult<Option<Integration>> {
    let Some(row) = row(pool, id).await? else {
        return Ok(None);
    };
    let secrets: Vec<(String, String)> =
        sqlx::query_as("SELECT kind, value FROM integration_secrets WHERE integration_id = ?")
            .bind(id)
            .fetch_all(pool)
            .await?;
    Ok(Some(Integration {
        id: row.id,
        name: row.name,
        kind: row.kind,
        url: row.url,
        external_url: row.external_url,
        secrets: secrets
            .into_iter()
            .filter_map(|(k, v)| Some((k, sb.open(&v)?)))
            .collect(),
    }))
}

#[derive(Deserialize, Default, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct IntegrationInput {
    pub name: String,
    pub kind: String,
    pub url: String,
    pub external_url: String,
    pub app_id: Option<String>,
    /// Secret kind -> value. Empty values keep what's saved (when editing).
    pub secrets: HashMap<String, String>,
}

impl IntegrationInput {
    /// Check the input. `saved` is the set of secret kinds already stored (when editing).
    pub fn validate(mut self, saved: &[String]) -> Result<Self, String> {
        self.name = clip(&self.name, 80);
        self.url = self.url.trim().trim_end_matches('/').to_string();
        self.external_url = self.external_url.trim().trim_end_matches('/').to_string();
        if self.name.is_empty() {
            return Err("Give the integration a name.".into());
        }
        let d = def(&self.kind).ok_or("Pick a kind of integration.")?;
        if !is_http(&self.url) {
            return Err("The address must start with http:// or https://.".into());
        }
        if !self.external_url.is_empty() && !is_http(&self.external_url) {
            return Err("The external address must start with http:// or https://.".into());
        }
        self.app_id = self.app_id.filter(|a| !a.is_empty());
        for v in self.secrets.values_mut() {
            *v = v.trim_end().to_string();
        }
        self.secrets.retain(|_, v| !v.is_empty());
        // The secrets present afterwards must complete one of the kind's options exactly.
        let have = |k: &str| self.secrets.contains_key(k) || saved.iter().any(|s| s == k);
        let ok = d.secrets.iter().any(|set| set.iter().all(|k| have(k)));
        if !ok {
            let options: Vec<String> = d
                .secrets
                .iter()
                .map(|set| {
                    if set.is_empty() {
                        "nothing".to_string()
                    } else {
                        set.iter()
                            .map(|k| super::secret_label(k).to_lowercase())
                            .collect::<Vec<_>>()
                            .join(" and ")
                    }
                })
                .collect();
            return Err(format!("{} needs {}.", d.name, options.join(", or ")));
        }
        let allowed: Vec<&str> = d
            .secrets
            .iter()
            .flat_map(|s| s.iter().copied())
            .chain(d.optional_secrets.iter().copied())
            .collect();
        self.secrets.retain(|k, _| allowed.contains(&k.as_str()));
        Ok(self)
    }
}

pub async fn saved_secret_kinds(pool: &SqlitePool, id: &str) -> DbResult<Vec<String>> {
    sqlx::query_scalar("SELECT kind FROM integration_secrets WHERE integration_id = ?")
        .bind(id)
        .fetch_all(pool)
        .await
}

pub async fn create(pool: &SqlitePool, sb: &SecretBox, i: &IntegrationInput) -> DbResult<String> {
    let id = db::new_id();
    let mut tx = pool.begin().await?;
    sqlx::query("INSERT INTO integrations (id, name, kind, url, external_url, app_id) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(&i.name)
        .bind(&i.kind)
        .bind(&i.url)
        .bind(&i.external_url)
        .bind(&i.app_id)
        .execute(&mut *tx)
        .await?;
    for (k, v) in &i.secrets {
        sqlx::query("INSERT INTO integration_secrets (integration_id, kind, value, updated_at) VALUES (?, ?, ?, ?)")
            .bind(&id)
            .bind(k)
            .bind(sb.seal(v))
            .bind(db::now())
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(id)
}

pub async fn update(
    pool: &SqlitePool,
    sb: &SecretBox,
    id: &str,
    i: &IntegrationInput,
) -> DbResult<bool> {
    let mut tx = pool.begin().await?;
    let r = sqlx::query(
        "UPDATE integrations SET name = ?, url = ?, external_url = ?, app_id = ? WHERE id = ?",
    )
    .bind(&i.name)
    .bind(&i.url)
    .bind(&i.external_url)
    .bind(&i.app_id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    for (k, v) in &i.secrets {
        sqlx::query(
            "INSERT INTO integration_secrets (integration_id, kind, value, updated_at) VALUES (?, ?, ?, ?)
             ON CONFLICT (integration_id, kind) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        )
        .bind(id)
        .bind(k)
        .bind(sb.seal(v))
        .bind(db::now())
        .execute(&mut *tx)
        .await?;
    }
    // Drop secrets that belong to none of the kind's options any more (e.g. switched from
    // username/password to an API key).
    if let Some(d) = def(&i.kind) {
        let now: Vec<String> =
            sqlx::query_scalar("SELECT kind FROM integration_secrets WHERE integration_id = ?")
                .bind(id)
                .fetch_all(&mut *tx)
                .await?;
        let chosen = d
            .secrets
            .iter()
            .filter(|set| set.iter().all(|k| now.iter().any(|n| n == k)))
            .max_by_key(|set| {
                set.iter().filter(|k| i.secrets.contains_key(**k)).count() * 10 + set.len()
            });
        if let Some(set) = chosen {
            for k in now
                .iter()
                .filter(|k| !set.contains(&k.as_str()) && !d.optional_secrets.contains(&k.as_str()))
            {
                sqlx::query(
                    "DELETE FROM integration_secrets WHERE integration_id = ? AND kind = ?",
                )
                .bind(id)
                .bind(k)
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    tx.commit().await?;
    super::invalidate(id);
    Ok(r.rows_affected() > 0)
}

pub async fn delete(pool: &SqlitePool, id: &str) -> DbResult<bool> {
    super::invalidate(id);
    Ok(sqlx::query("DELETE FROM integrations WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected()
        > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(kind: &str, secrets: &[(&str, &str)]) -> IntegrationInput {
        IntegrationInput {
            name: "x".into(),
            kind: kind.into(),
            url: "http://localhost:1/".into(),
            secrets: secrets
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn secrets_must_complete_an_option() {
        assert!(input("sonarr", &[]).validate(&[]).is_err());
        assert!(input("sonarr", &[("apiKey", "k")]).validate(&[]).is_ok());
        assert!(
            input("qBittorrent", &[("username", "u")])
                .validate(&[])
                .is_err()
        );
        assert!(
            input("qBittorrent", &[("username", "u"), ("password", "p")])
                .validate(&[])
                .is_ok()
        );
        // Editing: a saved key counts.
        assert!(input("sonarr", &[]).validate(&["apiKey".into()]).is_ok());
    }

    #[test]
    fn unknown_secret_kinds_are_dropped() {
        let i = input("sonarr", &[("apiKey", "k"), ("password", "p")])
            .validate(&[])
            .unwrap();
        assert_eq!(i.secrets.len(), 1);
        assert_eq!(i.url, "http://localhost:1");
    }
}
