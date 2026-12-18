//! The shapes integrations return, mirroring Homarr's interfaces
//! (packages/integrations/src/interfaces). Field names are camelCase on the wire, as in
//! Homarr, so the widget scripts read the same names Homarr's components do.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServiceVersion {
    pub version: String,
}

/// A headline number for the "stats" widget, shaped like one of Homarr's typed stats metrics
/// (packages/integrations/src/stats/types.ts): a `key` the widget's entries refer to, a
/// `label`, a `unit` the browser formats `raw` by, and `value`, ready-made text for when
/// there's no `raw`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stat {
    pub key: String,
    pub label: String,
    pub value: String,
    /// count, bytes, grams, percent, seconds, milliseconds, bytesPerSecond, celsius, watts,
    /// kilowattHours or text.
    pub unit: String,
    /// The value as a number (or null when the service didn't say), for typed metrics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<serde_json::Value>,
}

/// A stat whose value is already text. Its key comes from its label ("Blocked today" →
/// "blockedToday"), and its unit is `text`.
pub fn stat(label: impl Into<String>, value: impl ToString) -> Stat {
    let label = label.into();
    Stat {
        key: stat_key(&label),
        label,
        value: value.to_string(),
        unit: "text".into(),
        raw: None,
    }
}

/// A typed stat, as Homarr declares them: the browser formats `raw` by `unit`.
pub fn metric(key: &str, label: &str, unit: &str, raw: Option<f64>) -> Stat {
    let value = match raw {
        Some(n) if n.fract() == 0.0 && n.abs() < 9e15 => format!("{}", n as i64),
        Some(n) => format!("{n:.2}"),
        None => "–".into(),
    };
    Stat {
        key: key.into(),
        label: label.into(),
        value,
        unit: unit.into(),
        raw: Some(raw.map_or(serde_json::Value::Null, |n| serde_json::json!(n))),
    }
}

/// Count metrics read from the same-named fields of `v`: `(key, label)` pairs.
pub fn count_metrics(v: &serde_json::Value, metrics: &[(&str, &str)]) -> Vec<Stat> {
    metrics
        .iter()
        .map(|(key, label)| metric(key, label, "count", v[*key].as_f64()))
        .collect()
}

/// camelCase from a label's letters and digits: "Blocked today" → "blockedToday".
pub fn stat_key(label: &str) -> String {
    let mut out = String::new();
    for (i, word) in label
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .enumerate()
    {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            if i == 0 {
                out.extend(first.to_lowercase());
            } else {
                out.extend(first.to_uppercase());
            }
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() { "value".into() } else { out }
}

#[cfg(test)]
mod stat_tests {
    use super::*;

    #[test]
    fn keys_come_from_labels() {
        assert_eq!(stat_key("Blocked today"), "blockedToday");
        assert_eq!(stat_key("  "), "value");
        let s = stat("Queries today", "1,024");
        assert_eq!((s.key.as_str(), s.unit.as_str()), ("queriesToday", "text"));
        assert!(s.raw.is_none());
    }

    #[test]
    fn metrics_carry_their_raw_value() {
        let m = metric("cpu", "CPU", "percent", Some(12.5));
        assert_eq!(m.value, "12.50");
        assert_eq!(m.raw, Some(serde_json::json!(12.5)));
        assert_eq!(
            metric("uptime", "Uptime", "seconds", Some(60.0)).value,
            "60"
        );
        let none = metric("cpuTemp", "CPU temperature", "celsius", None);
        assert_eq!(none.value, "–");
        assert_eq!(none.raw, Some(serde_json::Value::Null));
    }
}

// --- calendar ------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarQuery {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub include_unmonitored: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEvent {
    pub title: String,
    pub sub_title: Option<String>,
    pub description: Option<String>,
    pub start_date: DateTime<Utc>,
    pub end_date: Option<DateTime<Utc>>,
    #[serde(default)]
    pub is_all_day: bool,
    pub image: Option<CalendarImage>,
    pub location: Option<String>,
    /// e.g. Radarr's release type: "inCinemas", "digitalRelease", "physicalRelease".
    pub release_type: Option<String>,
    pub indicator_color: String,
    #[serde(default)]
    pub links: Vec<CalendarLink>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarImage {
    pub src: String,
    pub badge: Option<CalendarImageBadge>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CalendarImageBadge {
    pub content: String,
    pub color: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarLink {
    pub name: String,
    pub href: String,
    pub color: Option<String>,
    pub logo: Option<String>,
}

// --- downloads -----------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadsQuery {
    pub limit: usize,
    /// SABnzbd: also page through its archived history (Homarr's `includeArchivedHistory`).
    #[serde(default)]
    pub include_archived_history: bool,
    /// SABnzbd: how many days of finished jobs to show when `include_archived_history` is on.
    #[serde(default)]
    pub history_window_days: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadClientJobsAndStatus {
    pub status: DownloadClientStatus,
    pub items: Vec<DownloadClientItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadClientStatus {
    pub paused: bool,
    pub rates: Rates,
    /// "usenet", "torrent", "miscellaneous"
    pub types: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Rates {
    pub down: f64,
    pub up: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadClientItem {
    pub id: String,
    pub index: usize,
    pub name: String,
    /// "torrent", "usenet", "miscellaneous"
    #[serde(rename = "type")]
    pub kind: String,
    /// Bytes
    pub size: f64,
    pub sent: Option<f64>,
    pub received: Option<f64>,
    pub down_speed: Option<f64>,
    pub up_speed: Option<f64>,
    /// Positive: ms until done (0 = unknown). Negative: ms since completion.
    pub time: f64,
    /// Unix ms
    pub added: Option<f64>,
    /// downloading, queued, paused, completed, failed, processing, leeching, stalled, seeding, unknown
    pub state: String,
    /// 0..1
    pub progress: f64,
    pub category: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum DownloadAction {
    PauseQueue,
    ResumeQueue,
    PauseItem { id: String },
    ResumeItem { id: String },
    DeleteItem { id: String, from_disk: bool },
}

// --- DNS hole ------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DnsHoleSummary {
    /// "enabled" or "disabled", when known
    pub status: Option<String>,
    pub domains_being_blocked: f64,
    pub ads_blocked_today: f64,
    pub ads_blocked_today_percentage: f64,
    pub dns_queries_today: f64,
}

impl DnsHoleSummary {
    /// Homarr's stats metrics for Pi-hole, AdGuard Home and Technitium DNS.
    pub fn stats(&self) -> Vec<Stat> {
        vec![
            metric(
                "dnsQueriesToday",
                "Queries today",
                "count",
                Some(self.dns_queries_today),
            ),
            metric(
                "adsBlockedToday",
                "Blocked today",
                "count",
                Some(self.ads_blocked_today),
            ),
            metric(
                "adsBlockedTodayPercentage",
                "Blocked",
                "percent",
                Some(self.ads_blocked_today_percentage),
            ),
            metric(
                "domainsBeingBlocked",
                "Blocked domains",
                "count",
                Some(self.domains_being_blocked),
            ),
        ]
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum DnsToggle {
    Enable,
    /// Seconds; none means until re-enabled.
    Disable {
        duration: Option<u64>,
    },
}

// --- media server --------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrentSessionsInput {
    pub show_only_playing: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamSession {
    pub session_id: String,
    pub session_name: String,
    pub user: SessionUser,
    pub currently_playing: Option<NowPlaying>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionUser {
    pub user_id: String,
    pub username: String,
    pub profile_picture_url: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    /// "audio", "video", "tv", "movie", or for OrbitWatch "book" and "audiobook"
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub season_name: Option<String>,
    pub episode_name: Option<String>,
    pub album_name: Option<String>,
    pub episode_count: Option<u32>,
    /// A book's author.
    #[serde(default)]
    pub author_name: Option<String>,
    /// The page a reader is on.
    #[serde(default)]
    pub page_number: Option<u32>,
    pub playback: Playback,
    /// "lan" or "wan"
    pub location: Option<String>,
    pub bitrate_kbps: Option<f64>,
    pub transcoding: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playback {
    /// "playing", "paused", "buffering"
    pub state: Option<String>,
    pub position_ms: Option<f64>,
    pub duration_ms: Option<f64>,
    /// 0..100, for sources that know how far along it is but not the duration.
    #[serde(default)]
    pub percent: Option<f64>,
}

// --- media requests ------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaRequest {
    pub id: i64,
    pub name: String,
    /// "movie" or "tv"
    #[serde(rename = "type")]
    pub kind: String,
    pub backdrop_image_url: String,
    pub poster_image_path: String,
    pub href: String,
    pub created_at: Option<DateTime<Utc>>,
    pub air_date: Option<DateTime<Utc>>,
    /// pending, approved, declined, failed, completed
    pub status: String,
    /// available, partiallyAvailable, processing, requested, pending, unknown, deleted, blacklisted
    pub availability: String,
    pub requested_by: Option<RequestUser>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestStats {
    pub total: u64,
    pub movie: u64,
    pub tv: u64,
    pub pending: u64,
    pub approved: u64,
    pub declined: u64,
    pub processing: u64,
    pub available: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestUser {
    pub id: i64,
    pub display_name: String,
    pub avatar: String,
    pub request_count: u64,
    pub link: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MediaRequestStats {
    pub stats: RequestStats,
    pub users: Vec<RequestUser>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum MediaRequestAction {
    Approve {
        id: i64,
    },
    Decline {
        id: i64,
    },
    /// Request a movie or show found through search; `seasons` for shows.
    Request {
        media_type: String,
        id: i64,
        seasons: Option<Vec<u32>>,
    },
}

/// One hit from an integration's media search (Overseerr and friends).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub id: i64,
    pub name: String,
    pub media_type: String,
    pub image: Option<String>,
    pub overview: Option<String>,
    pub year: Option<String>,
    pub href: Option<String>,
}

// --- media organizer (missing and queued) ----------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaList<T> {
    pub items: Vec<T>,
    pub total_count: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingMediaItem {
    pub id: i64,
    pub title: String,
    /// "movie", "episode", "book"
    #[serde(rename = "type")]
    pub kind: String,
    pub year: Option<i32>,
    pub season_number: Option<i32>,
    pub episode_number: Option<i32>,
    pub series_title: Option<String>,
    pub image_url: Option<String>,
    pub link: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedMediaItem {
    pub id: i64,
    pub title: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub status: String,
    pub time_left: Option<String>,
    pub percent_complete: f64,
    pub year: Option<i32>,
    pub season_number: Option<i32>,
    pub episode_number: Option<i32>,
    pub series_title: Option<String>,
    pub image_url: Option<String>,
    pub link: String,
}

// --- releases ------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaRelease {
    pub id: String,
    /// movie, tv, music, book, game, video, article, unknown
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub description: Option<String>,
    pub release_date: Option<DateTime<Utc>>,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub producer: Option<String>,
    pub rating: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub href: String,
    pub length: Option<f64>,
}

// --- indexers ------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Indexer {
    pub id: String,
    pub name: String,
    pub url: String,
    pub enabled: bool,
    /// Healthy? None when the service doesn't say.
    pub status: Option<bool>,
}

// --- health monitoring ---------------------------------------------------------------------

/// A server's or NAS's health. A reading the provider didn't send is `None`, never 0, so
/// the widgets can show it as unavailable.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemHealthMonitoring {
    pub version: String,
    pub cpu_model_name: String,
    /// Percent
    pub cpu_utilization: Option<f64>,
    pub mem_used_in_bytes: Option<f64>,
    pub mem_available_in_bytes: Option<f64>,
    /// Installed memory, when the provider reports it apart from the current reading (Dash.).
    pub mem_total_in_bytes: Option<f64>,
    /// Seconds
    pub uptime: Option<f64>,
    pub load_average: Option<LoadAverage>,
    pub reboot_required: Option<bool>,
    pub available_pkg_updates: Option<u64>,
    pub cpu_temp: Option<f64>,
    pub file_system: Vec<FileSystem>,
    #[serde(default)]
    pub smart: Vec<SmartDisk>,
}

impl SystemHealthMonitoring {
    /// Used and installed memory, when both are known and there is some.
    pub fn memory(&self) -> Option<(f64, f64)> {
        let (used, available) = (self.mem_used_in_bytes?, self.mem_available_in_bytes?);
        let total = used + available;
        (total > 0.0).then_some((used, total))
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LoadAverage {
    #[serde(rename = "1min")]
    pub one: Option<f64>,
    #[serde(rename = "5min")]
    pub five: Option<f64>,
    #[serde(rename = "15min")]
    pub fifteen: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystem {
    pub device_name: String,
    pub used: String,
    pub available: String,
    pub percentage: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartDisk {
    pub device_name: String,
    pub temperature: Option<f64>,
    pub overall_status: String,
    /// None when the provider gives no verdict.
    pub healthy: Option<bool>,
}

// --- notifications -------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub id: String,
    /// A fingerprint of the notification as the service sent it, where the same ID can be
    /// reused for a newer message (Home Assistant), or when the same alert came back (Uptime
    /// Kuma: when the monitor went down). Bulk deletion skips changed messages, and the
    /// notifications widget chimes for them when sound is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    pub time: Option<DateTime<Utc>>,
    pub title: String,
    pub body: String,
    pub href: Option<String>,
}
