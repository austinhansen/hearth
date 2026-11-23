//! The shared catalogue: apps (links with icons, used by app and bookmark items) and
//! search engines (used by the search bar).

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::db::{self, DbResult, clip, is_http, is_safe_url};

// --- apps --------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct App {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon_url: String,
    pub href: String,
    pub ping_url: String,
}

impl App {
    /// The address the status check calls, if any.
    pub fn check_url(&self) -> Option<&str> {
        let u = if self.ping_url.is_empty() { &self.href } else { &self.ping_url };
        is_http(u).then_some(u.as_str())
    }
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct AppInput {
    pub name: String,
    pub description: String,
    pub icon_url: String,
    pub href: String,
    pub ping_url: String,
}

/// Dashboard Icons names (`jellyfin`) become CDN addresses; anything else must be a URL.
pub fn resolve_icon(icon: &str) -> String {
    let icon = icon.trim();
    if icon.is_empty() || is_safe_url(icon) {
        return icon.to_string();
    }
    let slug = icon.trim_end_matches(".svg").trim_end_matches(".png").trim_end_matches(".webp");
    format!("https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/svg/{slug}.svg")
}

fn is_icon_slug(s: &str) -> bool {
    !s.is_empty() && s.len() <= 80 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_.".contains(c))
}

impl AppInput {
    pub fn validate(mut self) -> Result<Self, String> {
        self.name = clip(&self.name, 80);
        self.description = clip(&self.description, 300);
        self.href = self.href.trim().to_string();
        self.ping_url = self.ping_url.trim().to_string();
        self.icon_url = self.icon_url.trim().to_string();
        if self.name.is_empty() {
            return Err("Give the app a name.".into());
        }
        if !self.href.is_empty() && !is_http(&self.href) {
            return Err("The address must start with http:// or https://.".into());
        }
        if !self.ping_url.is_empty() && !is_http(&self.ping_url) {
            return Err("The status check address must start with http:// or https://.".into());
        }
        if !self.icon_url.is_empty() && !is_safe_url(&self.icon_url) && !is_icon_slug(&self.icon_url) {
            return Err("Use a Dashboard Icons name (like “jellyfin”) or an image address.".into());
        }
        self.icon_url = resolve_icon(&self.icon_url);
        Ok(self)
    }
}

pub async fn apps(pool: &SqlitePool) -> DbResult<Vec<App>> {
    sqlx::query_as("SELECT id, name, description, icon_url, href, ping_url FROM apps ORDER BY name COLLATE NOCASE")
        .fetch_all(pool)
        .await
}

pub async fn app(pool: &SqlitePool, id: &str) -> DbResult<Option<App>> {
    sqlx::query_as("SELECT id, name, description, icon_url, href, ping_url FROM apps WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn create_app(pool: &SqlitePool, a: &AppInput) -> DbResult<String> {
    let id = db::new_id();
    sqlx::query("INSERT INTO apps (id, name, description, icon_url, href, ping_url) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(&a.name)
        .bind(&a.description)
        .bind(&a.icon_url)
        .bind(&a.href)
        .bind(&a.ping_url)
        .execute(pool)
        .await?;
    Ok(id)
}

pub async fn update_app(pool: &SqlitePool, id: &str, a: &AppInput) -> DbResult<bool> {
    let r = sqlx::query("UPDATE apps SET name = ?, description = ?, icon_url = ?, href = ?, ping_url = ? WHERE id = ?")
        .bind(&a.name)
        .bind(&a.description)
        .bind(&a.icon_url)
        .bind(&a.href)
        .bind(&a.ping_url)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn delete_app(pool: &SqlitePool, id: &str) -> DbResult<()> {
    sqlx::query("DELETE FROM apps WHERE id = ?").bind(id).execute(pool).await.map(|_| ())
}

// --- search engines ------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct SearchEngine {
    pub id: String,
    pub name: String,
    pub short: String,
    pub icon_url: String,
    pub description: String,
    /// "generic" (url_template) or "integration" (searches through integration_id)
    #[serde(rename = "type")]
    #[sqlx(rename = "type")]
    pub kind: String,
    pub url_template: String,
    pub integration_id: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct SearchEngineInput {
    pub name: String,
    pub short: String,
    pub icon_url: String,
    pub description: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url_template: String,
    pub integration_id: Option<String>,
}

impl SearchEngineInput {
    pub fn validate(mut self) -> Result<Self, String> {
        self.name = clip(&self.name, 60);
        self.short = clip(&self.short, 8).to_lowercase();
        self.description = clip(&self.description, 200);
        self.icon_url = resolve_icon(&self.icon_url);
        self.url_template = self.url_template.trim().to_string();
        if self.name.is_empty() {
            return Err("Give the search engine a name.".into());
        }
        if self.short.is_empty() || !self.short.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("The short name is the letters you type before a search, like “g”.".into());
        }
        if self.kind == "integration" {
            self.url_template.clear();
            if self.integration_id.as_deref().unwrap_or("").is_empty() {
                return Err("Pick the integration to search.".into());
            }
        } else {
            self.kind = "generic".into();
            self.integration_id = None;
            if !is_http(&self.url_template) || !self.url_template.contains("%s") {
                return Err("The address must start with http(s):// and contain %s where the search goes.".into());
            }
        }
        Ok(self)
    }
}

const ENGINE_COLUMNS: &str = "id, name, short, icon_url, description, type, url_template, integration_id";

pub async fn search_engines(pool: &SqlitePool) -> DbResult<Vec<SearchEngine>> {
    sqlx::query_as(&format!("SELECT {ENGINE_COLUMNS} FROM search_engines ORDER BY name COLLATE NOCASE")).fetch_all(pool).await
}

pub async fn search_engine(pool: &SqlitePool, id: &str) -> DbResult<Option<SearchEngine>> {
    sqlx::query_as(&format!("SELECT {ENGINE_COLUMNS} FROM search_engines WHERE id = ?")).bind(id).fetch_optional(pool).await
}

pub async fn save_search_engine(pool: &SqlitePool, id: Option<&str>, e: &SearchEngineInput) -> DbResult<String> {
    let id = id.map_or_else(db::new_id, str::to_string);
    sqlx::query(
        "INSERT INTO search_engines (id, name, short, icon_url, description, type, url_template, integration_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, short = excluded.short, icon_url = excluded.icon_url,
            description = excluded.description, type = excluded.type, url_template = excluded.url_template,
            integration_id = excluded.integration_id",
    )
    .bind(&id)
    .bind(&e.name)
    .bind(&e.short)
    .bind(&e.icon_url)
    .bind(&e.description)
    .bind(&e.kind)
    .bind(&e.url_template)
    .bind(&e.integration_id)
    .execute(pool)
    .await?;
    Ok(id)
}

pub async fn delete_search_engine(pool: &SqlitePool, id: &str) -> DbResult<()> {
    sqlx::query("DELETE FROM search_engines WHERE id = ?").bind(id).execute(pool).await.map(|_| ())
}

/// The engines a fresh install starts with (Homarr ships a similar set).
pub async fn seed_search_engines(pool: &SqlitePool) -> DbResult<()> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM search_engines").fetch_one(pool).await?;
    if count > 0 {
        return Ok(());
    }
    let icon = |s: &str| format!("https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/svg/{s}.svg");
    for (name, short, slug, url) in [
        ("DuckDuckGo", "d", "duckduckgo", "https://duckduckgo.com/?q=%s"),
        ("Google", "g", "google", "https://www.google.com/search?q=%s"),
        ("Bing", "b", "bing", "https://www.bing.com/search?q=%s"),
        ("YouTube", "yt", "youtube", "https://www.youtube.com/results?search_query=%s"),
        ("Wikipedia", "w", "wikipedia", "https://en.wikipedia.org/wiki/Special:Search?search=%s"),
        ("GitHub", "gh", "github-light", "https://github.com/search?q=%s"),
    ] {
        let e = SearchEngineInput {
            name: name.into(),
            short: short.into(),
            icon_url: icon(slug),
            kind: "generic".into(),
            url_template: url.into(),
            ..Default::default()
        };
        save_search_engine(pool, None, &e).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_resolve() {
        assert_eq!(resolve_icon("jellyfin"), "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/svg/jellyfin.svg");
        assert_eq!(resolve_icon("https://x.y/i.png"), "https://x.y/i.png");
        assert!(AppInput { name: "x".into(), href: "javascript:1".into(), ..Default::default() }.validate().is_err());
    }

    #[test]
    fn engines_need_a_placeholder() {
        let e = SearchEngineInput { name: "x".into(), short: "x".into(), url_template: "https://x.y/?q=".into(), ..Default::default() };
        assert!(e.validate().is_err());
    }
}
