//! Board-wide settings, stored as one JSON document in SQLite and kept in memory, so page
//! loads never touch the file. Unknown or missing fields fall back to defaults, so older
//! and newer versions of Hearth can read each other's settings.

use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::scenes;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub title: String,
    /// One of `scenes::SCENES`, or "custom" for `custom_background`.
    pub scene: String,
    pub custom_background: String,
    /// Frosted-glass blur in px (0–40).
    pub blur: i32,
    /// Glass tint opacity in percent (0–80).
    pub glass: i32,
    /// Darkening over the background in percent (0–80).
    pub dim: i32,

    pub greeting: bool,
    pub name: String,
    pub clock_24h: bool,

    pub search: bool,
    pub search_engine: String,
    /// For the "custom" engine: a URL with `%s` where the query goes.
    pub search_url: String,

    pub weather: bool,
    pub weather_place: String,
    pub weather_lat: f64,
    pub weather_lon: f64,
    pub fahrenheit: bool,

    pub resources: bool,
    /// Mount point whose disk usage to show.
    pub disk_path: String,

    /// How often to check whether apps answer.
    pub status_seconds: i32,
    pub new_tab: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            title: "Hearth".into(),
            scene: scenes::DEFAULT.into(),
            custom_background: String::new(),
            blur: 18,
            glass: 22,
            dim: 10,
            greeting: true,
            name: String::new(),
            clock_24h: false,
            search: true,
            search_engine: "duckduckgo".into(),
            search_url: String::new(),
            weather: false,
            weather_place: String::new(),
            weather_lat: 0.0,
            weather_lon: 0.0,
            fahrenheit: false,
            resources: true,
            disk_path: "/".into(),
            status_seconds: 30,
            new_tab: true,
        }
    }
}

pub struct SearchEngine {
    pub id: &'static str,
    pub label: &'static str,
    pub url: &'static str,
}

pub const SEARCH_ENGINES: &[SearchEngine] = &[
    SearchEngine { id: "duckduckgo", label: "DuckDuckGo", url: "https://duckduckgo.com/?q=%s" },
    SearchEngine { id: "google", label: "Google", url: "https://www.google.com/search?q=%s" },
    SearchEngine { id: "kagi", label: "Kagi", url: "https://kagi.com/search?q=%s" },
    SearchEngine { id: "brave", label: "Brave", url: "https://search.brave.com/search?q=%s" },
    SearchEngine { id: "startpage", label: "Startpage", url: "https://www.startpage.com/do/search?q=%s" },
    SearchEngine { id: "bing", label: "Bing", url: "https://www.bing.com/search?q=%s" },
    SearchEngine { id: "custom", label: "Custom", url: "" },
];

impl Settings {
    /// Clamp every field into range, so a hand-edited request can't break the page.
    pub fn normalized(mut self) -> Self {
        self.title = clip(self.title.trim(), 60);
        if self.title.is_empty() {
            self.title = "Hearth".into();
        }
        if self.scene != "custom" && scenes::get(&self.scene).is_none() {
            self.scene = scenes::DEFAULT.into();
        }
        if !self.custom_background.is_empty() && !is_safe_image_url(&self.custom_background) {
            self.custom_background.clear();
        }
        if self.scene == "custom" && self.custom_background.is_empty() {
            self.scene = scenes::DEFAULT.into();
        }
        self.blur = self.blur.clamp(0, 40);
        self.glass = self.glass.clamp(0, 80);
        self.dim = self.dim.clamp(0, 80);
        self.name = clip(self.name.trim(), 40);
        if !SEARCH_ENGINES.iter().any(|e| e.id == self.search_engine) {
            self.search_engine = "duckduckgo".into();
        }
        self.search_url = self.search_url.trim().to_string();
        if self.search_engine == "custom"
            && !(is_http(&self.search_url) && self.search_url.contains("%s"))
        {
            self.search_engine = "duckduckgo".into();
        }
        self.weather_place = clip(self.weather_place.trim(), 80);
        if !(-90.0..=90.0).contains(&self.weather_lat) || !(-180.0..=180.0).contains(&self.weather_lon) {
            self.weather_lat = 0.0;
            self.weather_lon = 0.0;
        }
        self.disk_path = clip(self.disk_path.trim(), 200);
        if self.disk_path.is_empty() {
            self.disk_path = "/".into();
        }
        self.status_seconds = self.status_seconds.clamp(10, 3600);
        self
    }

    /// The search URL template for the chosen engine.
    pub fn search_template(&self) -> &str {
        if self.search_engine == "custom" {
            return &self.search_url;
        }
        SEARCH_ENGINES
            .iter()
            .find(|e| e.id == self.search_engine)
            .map_or(SEARCH_ENGINES[0].url, |e| e.url)
    }

    pub fn weather_ready(&self) -> bool {
        self.weather && !(self.weather_lat == 0.0 && self.weather_lon == 0.0)
    }
}

pub fn is_http(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    (l.starts_with("http://") || l.starts_with("https://")) && s.len() > 8
}

/// Backgrounds may be a web address or an image uploaded to Hearth itself.
fn is_safe_image_url(s: &str) -> bool {
    is_http(s) || s.starts_with("/uploads/")
}

pub fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

pub struct Store {
    pool: SqlitePool,
    current: RwLock<Arc<Settings>>,
}

impl Store {
    pub async fn load(pool: SqlitePool) -> Result<Self, sqlx::Error> {
        let json: Option<String> = sqlx::query_scalar("SELECT json FROM settings WHERE id = 1")
            .fetch_optional(&pool)
            .await?;
        let settings = json
            .and_then(|j| serde_json::from_str::<Settings>(&j).ok())
            .unwrap_or_default()
            .normalized();
        Ok(Store { pool, current: RwLock::new(Arc::new(settings)) })
    }

    pub fn get(&self) -> Arc<Settings> {
        self.current.read().unwrap().clone()
    }

    pub async fn save(&self, s: Settings) -> Result<Arc<Settings>, sqlx::Error> {
        let s = s.normalized();
        let json = serde_json::to_string(&s).expect("settings serialize");
        sqlx::query(
            "INSERT INTO settings (id, json) VALUES (1, ?) ON CONFLICT (id) DO UPDATE SET json = excluded.json",
        )
        .bind(json)
        .execute(&self.pool)
        .await?;
        let s = Arc::new(s);
        *self.current.write().unwrap() = s.clone();
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_bad_values() {
        let s = Settings {
            blur: 500,
            scene: "nope".into(),
            custom_background: "javascript:alert(1)".into(),
            search_engine: "custom".into(),
            search_url: "https://example.com/no-placeholder".into(),
            status_seconds: 1,
            ..Settings::default()
        }
        .normalized();
        assert_eq!(s.blur, 40);
        assert_eq!(s.scene, scenes::DEFAULT);
        assert!(s.custom_background.is_empty());
        assert_eq!(s.search_engine, "duckduckgo");
        assert_eq!(s.status_seconds, 10);
    }

    #[test]
    fn reads_partial_json() {
        let s: Settings = serde_json::from_str(r#"{"title":"Lab","unknown":1}"#).unwrap();
        assert_eq!(s.title, "Lab");
        assert_eq!(s.blur, Settings::default().blur);
    }
}
