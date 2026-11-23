//! Live numbers from the services on the board (queue sizes, streams, speeds), shown in a
//! row under the app's card. Each integration reads one or two cheap API endpoints.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::Serialize;
use serde_json::Value;

use crate::board::App;

pub struct Kind {
    pub id: &'static str,
    pub label: &'static str,
    /// Label for the username field, if this service needs one.
    pub username: Option<&'static str>,
    /// Label for the secret field (API key, token or password).
    pub secret: Option<&'static str>,
    /// Whether the secret is optional (e.g. OrbitWatch without a password).
    pub optional: bool,
}

const fn key(id: &'static str, label: &'static str) -> Kind {
    Kind { id, label, username: None, secret: Some("API key"), optional: false }
}

pub const KINDS: &[Kind] = &[
    key("sonarr", "Sonarr"),
    key("radarr", "Radarr"),
    key("lidarr", "Lidarr"),
    key("readarr", "Readarr"),
    key("prowlarr", "Prowlarr"),
    key("jellyfin", "Jellyfin"),
    key("emby", "Emby"),
    Kind { id: "plex", label: "Plex", username: None, secret: Some("Plex token"), optional: false },
    key("tautulli", "Tautulli"),
    key("overseerr", "Overseerr / Jellyseerr"),
    Kind { id: "qbittorrent", label: "qBittorrent", username: Some("Username"), secret: Some("Password"), optional: false },
    Kind { id: "pihole", label: "Pi-hole (v6)", username: None, secret: Some("App password"), optional: false },
    Kind { id: "adguard", label: "AdGuard Home", username: Some("Username"), secret: Some("Password"), optional: false },
    Kind { id: "orbitwatch", label: "OrbitWatch", username: Some("Username"), secret: Some("Password"), optional: true },
];

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == id)
}

#[derive(Clone, Serialize)]
pub struct Stat {
    pub label: &'static str,
    pub value: String,
}

fn stat(label: &'static str, value: impl Into<String>) -> Stat {
    Stat { label, value: value.into() }
}

#[derive(Clone, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Reading {
    Ok { stats: Vec<Stat> },
    Error { message: String },
}

/// Short-lived cache, so several open tabs don't multiply the load on each service.
#[derive(Default)]
pub struct Cache {
    entries: Mutex<HashMap<i64, (Instant, Reading)>>,
}

const TTL: Duration = Duration::from_secs(15);

impl Cache {
    pub async fn read(&self, client: &reqwest::Client, app: &App) -> Reading {
        if let Some((at, r)) = self.entries.lock().unwrap().get(&app.id)
            && at.elapsed() < TTL {
                return r.clone();
            }
        let reading = match fetch(client, app).await {
            Ok(stats) => Reading::Ok { stats },
            Err(message) => Reading::Error { message },
        };
        self.entries.lock().unwrap().insert(app.id, (Instant::now(), reading.clone()));
        reading
    }

    pub fn forget(&self, id: i64) {
        self.entries.lock().unwrap().remove(&id);
    }
}

type R<T> = Result<T, String>;

async fn get_json(client: &reqwest::Client, url: String, headers: HeaderMap) -> R<Value> {
    let res = client
        .get(url)
        .headers(headers)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(describe)?;
    read_json(res).await
}

async fn read_json(res: reqwest::Response) -> R<Value> {
    match res.status().as_u16() {
        401 | 403 => return Err("The API key or password was refused.".into()),
        404 => return Err("No API at that address. Check the URL.".into()),
        s if s >= 400 => return Err(format!("The service answered with an error ({s}).")),
        _ => {}
    }
    res.json().await.map_err(|_| "The service didn't send the expected data.".into())
}

fn describe(e: reqwest::Error) -> String {
    if e.is_timeout() {
        "The service took too long to answer.".into()
    } else if e.is_connect() {
        "Can't connect to the service.".into()
    } else {
        "Couldn't reach the service.".into()
    }
}

fn header(name: &'static str, value: &str) -> R<HeaderMap> {
    let mut h = HeaderMap::new();
    let v = HeaderValue::from_str(value).map_err(|_| "The API key contains characters that can't be sent.".to_string())?;
    h.insert(HeaderName::from_static(name), v);
    Ok(h)
}

fn basic(user: &str, pass: &str) -> R<HeaderMap> {
    use base64_lite::encode;
    header("authorization", &format!("Basic {}", encode(format!("{user}:{pass}").as_bytes())))
}

fn n(v: &Value) -> u64 {
    v.as_u64().or_else(|| v.as_f64().map(|f| f.max(0.0) as u64)).unwrap_or(0)
}

pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn speed(bytes_per_sec: u64) -> String {
    let b = bytes_per_sec as f64;
    if b < 1024.0 {
        format!("{b:.0} B/s")
    } else if b < 1024.0 * 1024.0 {
        format!("{:.0} KB/s", b / 1024.0)
    } else {
        format!("{:.1} MB/s", b / 1024.0 / 1024.0)
    }
}

async fn fetch(client: &reqwest::Client, app: &App) -> R<Vec<Stat>> {
    let base = app.api_base();
    if base.is_empty() {
        return Err("Add the app's address to read its stats.".into());
    }
    let k = kind(&app.integration).ok_or("Unknown integration.")?;
    if k.secret.is_some() && !k.optional && app.secret.is_empty() {
        return Err(format!("Add the {} to read stats.", k.secret.unwrap_or("key")));
    }
    let key = app.secret.as_str();
    match k.id {
        "sonarr" | "radarr" | "lidarr" | "readarr" => arr(client, base, k.id, key).await,
        "prowlarr" => {
            let h = header("x-api-key", key)?;
            let idx = get_json(client, format!("{base}/api/v1/indexer"), h).await?;
            let list = idx.as_array().cloned().unwrap_or_default();
            let enabled = list.iter().filter(|i| i["enable"].as_bool().unwrap_or(false)).count();
            Ok(vec![stat("Indexers", thousands(list.len() as u64)), stat("Enabled", thousands(enabled as u64))])
        }
        "jellyfin" | "emby" => {
            let h = header("x-emby-token", key)?;
            let (sessions, counts) = tokio::join!(
                get_json(client, format!("{base}/Sessions?ActiveWithinSeconds=900"), h.clone()),
                get_json(client, format!("{base}/Items/Counts"), h),
            );
            let playing = sessions?
                .as_array()
                .map_or(0, |s| s.iter().filter(|s| s.get("NowPlayingItem").is_some()).count());
            let counts = counts?;
            Ok(vec![
                stat("Playing", playing.to_string()),
                stat("Movies", thousands(n(&counts["MovieCount"]))),
                stat("Series", thousands(n(&counts["SeriesCount"]))),
            ])
        }
        "plex" => {
            let h = header("x-plex-token", key)?;
            let (sessions, libs) = tokio::join!(
                get_json(client, format!("{base}/status/sessions"), h.clone()),
                get_json(client, format!("{base}/library/sections"), h),
            );
            let playing = n(&sessions?["MediaContainer"]["size"]);
            let libs = n(&libs?["MediaContainer"]["size"]);
            Ok(vec![stat("Playing", playing.to_string()), stat("Libraries", libs.to_string())])
        }
        "tautulli" => {
            let url = format!("{base}/api/v2?apikey={}&cmd=get_activity", urlencode(key));
            let v = get_json(client, url, HeaderMap::new()).await?;
            let d = &v["response"]["data"];
            if v["response"]["result"] != "success" {
                return Err("The API key was refused.".into());
            }
            Ok(vec![
                stat("Streams", n(&d["stream_count"]).to_string()),
                stat("Transcoding", n(&d["stream_count_transcode"]).to_string()),
                stat("Bandwidth", format!("{:.1} Mbps", n(&d["total_bandwidth"]) as f64 / 1000.0)),
            ])
        }
        "overseerr" => {
            let v = get_json(client, format!("{base}/api/v1/request/count"), header("x-api-key", key)?).await?;
            Ok(vec![
                stat("Pending", thousands(n(&v["pending"]))),
                stat("Processing", thousands(n(&v["processing"]))),
                stat("Available", thousands(n(&v["available"]))),
            ])
        }
        "qbittorrent" => qbittorrent(client, base, &app.username, key).await,
        "pihole" => pihole(client, base, key).await,
        "adguard" => {
            let v = get_json(client, format!("{base}/control/stats"), basic(&app.username, key)?).await?;
            let total = n(&v["num_dns_queries"]);
            let blocked = n(&v["num_blocked_filtering"]);
            let pct = if total == 0 { 0.0 } else { blocked as f64 * 100.0 / total as f64 };
            Ok(vec![
                stat("Queries", thousands(total)),
                stat("Blocked", thousands(blocked)),
                stat("Blocked %", format!("{pct:.1}%")),
            ])
        }
        "orbitwatch" => {
            let h = if app.username.is_empty() { HeaderMap::new() } else { basic(&app.username, key)? };
            let v = get_json(client, format!("{base}/api/activity"), h).await?;
            let items = v.as_array().cloned().unwrap_or_default();
            let listening = items.iter().filter(|i| i["kind"] != "reading").count();
            let mut stats = vec![
                stat("Reading", (items.len() - listening).to_string()),
                stat("Listening", listening.to_string()),
            ];
            if let Some(first) = items.first() {
                let who = first["display_name"].as_str().or(first["username"].as_str()).unwrap_or("");
                let title = first["title"].as_str().unwrap_or("");
                stats.push(stat("Latest", format!("{who}: {title}")));
            }
            Ok(stats)
        }
        _ => Err("Unknown integration.".into()),
    }
}

async fn arr(client: &reqwest::Client, base: &str, id: &str, key: &str) -> R<Vec<Stat>> {
    let v = if id == "sonarr" || id == "radarr" { "v3" } else { "v1" };
    let h = header("x-api-key", key)?;
    let (queue, missing) = tokio::join!(
        get_json(client, format!("{base}/api/{v}/queue?pageSize=1"), h.clone()),
        get_json(client, format!("{base}/api/{v}/wanted/missing?pageSize=1"), h.clone()),
    );
    let queue = n(&queue?["totalRecords"]);
    // Radarr before v5 has no wanted/missing endpoint; count from the library instead.
    let (missing, library_label, library) = match (id, missing) {
        ("radarr", m) => {
            let movies = get_json(client, format!("{base}/api/v3/movie"), h).await?;
            let list = movies.as_array().cloned().unwrap_or_default();
            let wanted = match m {
                Ok(m) => n(&m["totalRecords"]),
                Err(_) => list
                    .iter()
                    .filter(|m| m["monitored"].as_bool().unwrap_or(false) && !m["hasFile"].as_bool().unwrap_or(false))
                    .count() as u64,
            };
            (wanted, "Movies", list.len() as u64)
        }
        (_, m) => {
            let (path, label) = match id {
                "sonarr" => ("series", "Series"),
                "lidarr" => ("artist", "Artists"),
                _ => ("author", "Authors"),
            };
            let lib = get_json(client, format!("{base}/api/{v}/{path}"), h).await?;
            (n(&m?["totalRecords"]), label, lib.as_array().map_or(0, |a| a.len() as u64))
        }
    };
    Ok(vec![
        stat("Wanted", thousands(missing)),
        stat("Queued", thousands(queue)),
        stat(library_label, thousands(library)),
    ])
}

async fn qbittorrent(client: &reqwest::Client, base: &str, user: &str, pass: &str) -> R<Vec<Stat>> {
    let login = client
        .post(format!("{base}/api/v2/auth/login"))
        .header("Referer", base)
        .form(&[("username", user), ("password", pass)])
        .send()
        .await
        .map_err(describe)?;
    let sid = login
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|c| c.split(';').next().filter(|kv| kv.starts_with("SID=")).map(str::to_string))
        .ok_or("The username or password was refused.")?;
    let h = header("cookie", &sid)?;
    let (info, torrents) = tokio::join!(
        get_json(client, format!("{base}/api/v2/transfer/info"), h.clone()),
        get_json(client, format!("{base}/api/v2/torrents/info"), h),
    );
    let info = info?;
    let list = torrents?.as_array().cloned().unwrap_or_default();
    let leeching = list
        .iter()
        .filter(|t| matches!(t["state"].as_str(), Some("downloading" | "forcedDL" | "stalledDL" | "metaDL")))
        .count();
    Ok(vec![
        stat("Down", speed(n(&info["dl_info_speed"]))),
        stat("Up", speed(n(&info["up_info_speed"]))),
        stat("Leeching", leeching.to_string()),
        stat("Torrents", thousands(list.len() as u64)),
    ])
}

async fn pihole(client: &reqwest::Client, base: &str, password: &str) -> R<Vec<Stat>> {
    let auth = client
        .post(format!("{base}/api/auth"))
        .json(&serde_json::json!({ "password": password }))
        .send()
        .await
        .map_err(describe)?;
    let auth = read_json(auth).await?;
    let sid = auth["session"]["sid"].as_str().ok_or("The app password was refused.")?.to_string();
    let h = header("x-ftl-sid", &sid)?;
    let summary = get_json(client, format!("{base}/api/stats/summary"), h.clone()).await;
    // End the session either way; Pi-hole allows only a few at once.
    let _ = client.delete(format!("{base}/api/auth")).headers(h).send().await;
    let q = &summary?["queries"];
    Ok(vec![
        stat("Queries", thousands(n(&q["total"]))),
        stat("Blocked", thousands(n(&q["blocked"]))),
        stat("Blocked %", format!("{:.1}%", q["percent_blocked"].as_f64().unwrap_or(0.0))),
    ])
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Minimal base64 for basic auth headers (avoids a dependency for one call).
mod base64_lite {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn encode(input: &[u8]) -> String {
        let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
        for chunk in input.chunks(3) {
            let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    #[cfg(test)]
    #[test]
    fn known_values() {
        assert_eq!(encode(b"user:pass"), "dXNlcjpwYXNz");
        assert_eq!(encode(b"ab"), "YWI=");
        assert_eq!(encode(b"a"), "YQ==");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_numbers() {
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(thousands(12), "12");
        assert_eq!(speed(2_500_000), "2.4 MB/s");
    }
}
