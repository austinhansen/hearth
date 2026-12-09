//! The shapes integrations return, mirroring Homarr's interfaces
//! (packages/integrations/src/interfaces). Field names are camelCase on the wire, as in
//! Homarr, so the widget scripts read the same names Homarr's components do.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServiceVersion {
    pub version: String,
}

/// A headline number for the "stats" widget.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stat {
    pub label: String,
    pub value: String,
}

pub fn stat(label: impl Into<String>, value: impl ToString) -> Stat {
    Stat {
        label: label.into(),
        value: value.to_string(),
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemHealthMonitoring {
    pub version: String,
    pub cpu_model_name: String,
    /// Percent
    pub cpu_utilization: f64,
    pub mem_used_in_bytes: f64,
    pub mem_available_in_bytes: f64,
    /// Seconds
    pub uptime: f64,
    pub load_average: Option<LoadAverage>,
    pub reboot_required: bool,
    pub available_pkg_updates: u64,
    pub cpu_temp: Option<f64>,
    pub file_system: Vec<FileSystem>,
    #[serde(default)]
    pub smart: Vec<SmartDisk>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LoadAverage {
    #[serde(rename = "1min")]
    pub one: f64,
    #[serde(rename = "5min")]
    pub five: f64,
    #[serde(rename = "15min")]
    pub fifteen: f64,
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
    pub healthy: bool,
}

// --- notifications -------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub id: String,
    pub time: Option<DateTime<Utc>>,
    pub title: String,
    pub body: String,
    pub href: Option<String>,
}
