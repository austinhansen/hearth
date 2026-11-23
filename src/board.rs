//! The board itself: sections of apps, stored in SQLite.

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::integrations;
use crate::settings::{clip, is_http};

#[derive(Clone, Debug, FromRow, Serialize, Deserialize)]
pub struct Section {
    pub id: i64,
    pub name: String,
    pub position: i64,
    pub kind: String,
    pub wide: bool,
}

#[derive(Clone, Debug, FromRow, Serialize, Deserialize)]
pub struct App {
    pub id: i64,
    pub section_id: i64,
    pub position: i64,
    pub name: String,
    pub url: String,
    pub icon: String,
    pub description: String,
    pub ping: bool,
    pub ping_url: String,
    pub integration: String,
    pub integration_url: String,
    pub username: String,
    pub secret: String,
}

impl App {
    /// The address the status check calls.
    pub fn check_url(&self) -> Option<&str> {
        if !self.ping {
            return None;
        }
        let u = if self.ping_url.is_empty() { &self.url } else { &self.ping_url };
        is_http(u).then_some(u.as_str())
    }

    /// The address the integration calls.
    pub fn api_base(&self) -> &str {
        let u = if self.integration_url.is_empty() { &self.url } else { &self.integration_url };
        u.trim_end_matches('/')
    }
}

pub type DbResult<T> = Result<T, sqlx::Error>;

pub async fn sections(pool: &SqlitePool) -> DbResult<Vec<Section>> {
    sqlx::query_as("SELECT id, name, position, kind, wide FROM sections ORDER BY position, id")
        .fetch_all(pool)
        .await
}

pub async fn apps(pool: &SqlitePool) -> DbResult<Vec<App>> {
    sqlx::query_as(
        "SELECT id, section_id, position, name, url, icon, description, ping, ping_url,
                integration, integration_url, username, secret
         FROM apps ORDER BY section_id, position, id",
    )
    .fetch_all(pool)
    .await
}

pub async fn app(pool: &SqlitePool, id: i64) -> DbResult<Option<App>> {
    sqlx::query_as(
        "SELECT id, section_id, position, name, url, icon, description, ping, ping_url,
                integration, integration_url, username, secret
         FROM apps WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

// --- input ------------------------------------------------------------------------------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct SectionInput {
    pub name: String,
    pub kind: String,
    pub wide: bool,
}

impl SectionInput {
    pub fn validate(mut self) -> Result<Self, String> {
        self.name = clip(self.name.trim(), 60);
        if self.name.is_empty() {
            return Err("Give the section a name.".into());
        }
        if self.kind != "bookmarks" {
            self.kind = "apps".into();
        }
        Ok(self)
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct AppInput {
    pub section_id: i64,
    pub name: String,
    pub url: String,
    pub icon: String,
    pub description: String,
    pub ping: bool,
    pub ping_url: String,
    pub integration: String,
    pub integration_url: String,
    pub username: String,
    /// Empty when editing means "keep the saved one".
    pub secret: String,
}

impl AppInput {
    pub fn validate(mut self) -> Result<Self, String> {
        self.name = clip(self.name.trim(), 60);
        self.url = self.url.trim().to_string();
        self.icon = clip(self.icon.trim(), 500);
        self.description = clip(self.description.trim(), 140);
        self.ping_url = self.ping_url.trim().to_string();
        self.integration_url = self.integration_url.trim().to_string();
        self.username = clip(self.username.trim(), 200);
        self.secret = clip(self.secret.trim(), 500);
        if self.name.is_empty() {
            return Err("Give the app a name.".into());
        }
        for (label, u) in [("address", &self.url), ("status check address", &self.ping_url), ("API address", &self.integration_url)] {
            if !u.is_empty() && !is_http(u) {
                return Err(format!("The {label} must start with http:// or https://."));
            }
        }
        if !self.icon.is_empty() && !is_http(&self.icon) && !is_icon_slug(&self.icon) {
            return Err("Use a dashboard icon name (like “jellyfin”) or an image address.".into());
        }
        if !self.integration.is_empty() && integrations::kind(&self.integration).is_none() {
            return Err("Pick an integration from the list.".into());
        }
        if self.integration.is_empty() {
            self.integration_url.clear();
            self.username.clear();
            self.secret.clear();
        }
        Ok(self)
    }
}

pub fn is_icon_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'))
}

// --- writes -----------------------------------------------------------------------------

pub async fn create_section(pool: &SqlitePool, s: &SectionInput) -> DbResult<i64> {
    let id = sqlx::query(
        "INSERT INTO sections (name, kind, wide, position)
         VALUES (?, ?, ?, (SELECT COALESCE(MAX(position), -1) + 1 FROM sections))",
    )
    .bind(&s.name)
    .bind(&s.kind)
    .bind(s.wide)
    .execute(pool)
    .await?
    .last_insert_rowid();
    Ok(id)
}

pub async fn update_section(pool: &SqlitePool, id: i64, s: &SectionInput) -> DbResult<bool> {
    let r = sqlx::query("UPDATE sections SET name = ?, kind = ?, wide = ? WHERE id = ?")
        .bind(&s.name)
        .bind(&s.kind)
        .bind(s.wide)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn delete_section(pool: &SqlitePool, id: i64) -> DbResult<bool> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM apps WHERE section_id = ?").bind(id).execute(&mut *tx).await?;
    let r = sqlx::query("DELETE FROM sections WHERE id = ?").bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(r.rows_affected() > 0)
}

pub async fn section_exists(pool: &SqlitePool, id: i64) -> DbResult<bool> {
    Ok(sqlx::query_scalar::<_, i64>("SELECT 1 FROM sections WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .is_some())
}

pub async fn create_app(pool: &SqlitePool, a: &AppInput) -> DbResult<i64> {
    let id = sqlx::query(
        "INSERT INTO apps (section_id, position, name, url, icon, description, ping, ping_url,
                           integration, integration_url, username, secret)
         VALUES (?, (SELECT COALESCE(MAX(position), -1) + 1 FROM apps WHERE section_id = ?),
                 ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(a.section_id)
    .bind(a.section_id)
    .bind(&a.name)
    .bind(&a.url)
    .bind(&a.icon)
    .bind(&a.description)
    .bind(a.ping)
    .bind(&a.ping_url)
    .bind(&a.integration)
    .bind(&a.integration_url)
    .bind(&a.username)
    .bind(&a.secret)
    .execute(pool)
    .await?
    .last_insert_rowid();
    Ok(id)
}

pub async fn update_app(pool: &SqlitePool, id: i64, a: &AppInput) -> DbResult<bool> {
    // Moving to another section puts the app at the end of it.
    let r = sqlx::query(
        "UPDATE apps SET
            position = CASE WHEN section_id = ?1 THEN position
                            ELSE (SELECT COALESCE(MAX(position), -1) + 1 FROM apps WHERE section_id = ?1) END,
            section_id = ?1, name = ?2, url = ?3, icon = ?4, description = ?5, ping = ?6,
            ping_url = ?7, integration = ?8, integration_url = ?9, username = ?10,
            secret = CASE WHEN ?8 = '' THEN '' WHEN ?11 = '' THEN secret ELSE ?11 END
         WHERE id = ?12",
    )
    .bind(a.section_id)
    .bind(&a.name)
    .bind(&a.url)
    .bind(&a.icon)
    .bind(&a.description)
    .bind(a.ping)
    .bind(&a.ping_url)
    .bind(&a.integration)
    .bind(&a.integration_url)
    .bind(&a.username)
    .bind(&a.secret)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn delete_app(pool: &SqlitePool, id: i64) -> DbResult<bool> {
    let r = sqlx::query("DELETE FROM apps WHERE id = ?").bind(id).execute(pool).await?;
    Ok(r.rows_affected() > 0)
}

#[derive(Deserialize)]
pub struct LayoutSection {
    pub id: i64,
    pub apps: Vec<i64>,
}

/// Save the order of sections and of the apps in each, after a drag and drop.
/// Ids that don't exist are ignored.
pub async fn save_layout(pool: &SqlitePool, layout: &[LayoutSection]) -> DbResult<()> {
    let mut tx = pool.begin().await?;
    for (si, s) in layout.iter().enumerate() {
        sqlx::query("UPDATE sections SET position = ? WHERE id = ?")
            .bind(si as i64)
            .bind(s.id)
            .execute(&mut *tx)
            .await?;
        for (ai, app) in s.apps.iter().enumerate() {
            sqlx::query(
                "UPDATE apps SET position = ?, section_id = ?
                 WHERE id = ? AND EXISTS (SELECT 1 FROM sections WHERE id = ?)",
            )
            .bind(ai as i64)
            .bind(s.id)
            .bind(app)
            .bind(s.id)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await
}

// --- backup -----------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
pub struct Backup {
    #[serde(default)]
    pub hearth: u32,
    #[serde(default)]
    pub settings: serde_json::Value,
    pub sections: Vec<BackupSection>,
}

#[derive(Serialize, Deserialize)]
pub struct BackupSection {
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub wide: bool,
    #[serde(default)]
    pub apps: Vec<BackupApp>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BackupApp {
    pub name: String,
    pub url: String,
    pub icon: String,
    pub description: String,
    pub ping: bool,
    pub ping_url: String,
    pub integration: String,
    pub integration_url: String,
    pub username: String,
    pub secret: String,
}

pub async fn export(pool: &SqlitePool, settings: serde_json::Value) -> DbResult<Backup> {
    let apps = apps(pool).await?;
    let sections = sections(pool)
        .await?
        .into_iter()
        .map(|s| BackupSection {
            apps: apps
                .iter()
                .filter(|a| a.section_id == s.id)
                .map(|a| BackupApp {
                    name: a.name.clone(),
                    url: a.url.clone(),
                    icon: a.icon.clone(),
                    description: a.description.clone(),
                    ping: a.ping,
                    ping_url: a.ping_url.clone(),
                    integration: a.integration.clone(),
                    integration_url: a.integration_url.clone(),
                    username: a.username.clone(),
                    secret: a.secret.clone(),
                })
                .collect(),
            name: s.name,
            kind: s.kind,
            wide: s.wide,
        })
        .collect();
    Ok(Backup { hearth: 1, settings, sections })
}

/// Replace the whole board with a backup. Everything is validated first, so a bad file
/// changes nothing.
pub async fn import(pool: &SqlitePool, backup: Backup) -> Result<(), String> {
    let mut sections = Vec::new();
    for s in backup.sections {
        let section = SectionInput { name: s.name, kind: s.kind, wide: s.wide }.validate()?;
        let apps = s
            .apps
            .into_iter()
            .map(|a| {
                AppInput {
                    section_id: 0,
                    name: a.name,
                    url: a.url,
                    icon: a.icon,
                    description: a.description,
                    ping: a.ping,
                    ping_url: a.ping_url,
                    integration: a.integration,
                    integration_url: a.integration_url,
                    username: a.username,
                    secret: a.secret,
                }
                .validate()
            })
            .collect::<Result<Vec<_>, _>>()?;
        sections.push((section, apps));
    }
    let save = async {
        let mut tx = pool.begin().await?;
        sqlx::query("DELETE FROM apps").execute(&mut *tx).await?;
        sqlx::query("DELETE FROM sections").execute(&mut *tx).await?;
        for (si, (s, apps)) in sections.iter().enumerate() {
            let sid = sqlx::query("INSERT INTO sections (name, kind, wide, position) VALUES (?, ?, ?, ?)")
                .bind(&s.name)
                .bind(&s.kind)
                .bind(s.wide)
                .bind(si as i64)
                .execute(&mut *tx)
                .await?
                .last_insert_rowid();
            for (ai, a) in apps.iter().enumerate() {
                sqlx::query(
                    "INSERT INTO apps (section_id, position, name, url, icon, description, ping, ping_url,
                                       integration, integration_url, username, secret)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                )
                .bind(sid)
                .bind(ai as i64)
                .bind(&a.name)
                .bind(&a.url)
                .bind(&a.icon)
                .bind(&a.description)
                .bind(a.ping)
                .bind(&a.ping_url)
                .bind(&a.integration)
                .bind(&a.integration_url)
                .bind(&a.username)
                .bind(&a.secret)
                .execute(&mut *tx)
                .await?;
            }
        }
        tx.commit().await
    };
    save.await.map_err(|e| format!("Could not save the board: {e}"))
}

/// A starter board for a fresh install, so there's something to rearrange.
pub fn example() -> Backup {
    let app = |name: &str, url: &str, icon: &str, description: &str| BackupApp {
        name: name.into(),
        url: url.into(),
        icon: icon.into(),
        description: description.into(),
        ping: false,
        ..BackupApp::default()
    };
    Backup {
        hearth: 1,
        settings: serde_json::Value::Null,
        sections: vec![
            BackupSection {
                name: "Media".into(),
                kind: "apps".into(),
                wide: false,
                apps: vec![
                    app("Jellyfin", "http://localhost:8096", "jellyfin", "Movies and shows"),
                    app("Sonarr", "http://localhost:8989", "sonarr", "TV"),
                    app("Radarr", "http://localhost:7878", "radarr", "Films"),
                ],
            },
            BackupSection {
                name: "Network".into(),
                kind: "apps".into(),
                wide: false,
                apps: vec![
                    app("Pi-hole", "http://localhost:8053", "pi-hole", "DNS and ad blocking"),
                    app("Home Assistant", "http://localhost:8123", "home-assistant", "Lights, heating, sensors"),
                    app("Portainer", "http://localhost:9000", "portainer", "Containers"),
                ],
            },
            BackupSection {
                name: "Bookmarks".into(),
                kind: "bookmarks".into(),
                wide: false,
                apps: vec![
                    app("r/selfhosted", "https://www.reddit.com/r/selfhosted/", "reddit", ""),
                    app("GitHub", "https://github.com", "github-light", ""),
                    app("Dashboard icons", "https://dashboardicons.com", "dashboard-icons", ""),
                ],
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_script_urls() {
        let a = AppInput { name: "x".into(), url: "javascript:alert(1)".into(), ..Default::default() };
        assert!(a.validate().is_err());
    }

    #[test]
    fn clearing_integration_clears_credentials() {
        let a = AppInput { name: "x".into(), secret: "k".into(), username: "u".into(), ..Default::default() }
            .validate()
            .unwrap();
        assert!(a.secret.is_empty() && a.username.is_empty());
    }

    #[test]
    fn icon_names() {
        assert!(is_icon_slug("home-assistant"));
        assert!(!is_icon_slug("Home Assistant"));
        assert!(!is_icon_slug("../x\"y"));
    }
}
