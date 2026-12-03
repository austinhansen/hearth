//! Plex: current sessions, recently added media, a connection test and library stats.
//! Ported from Homarr's plex/plex-integration.ts.
//!
//! Homarr reads `/status/sessions` as XML; Plex answers the same endpoint in JSON when asked
//! (`Accept: application/json`), with the same attributes, so Hearth reads that instead.
//! Plex's artwork needs the token, and Homarr serves it through its image proxy. Hearth has
//! none, so the artwork of the newest releases is fetched small and inlined as data URLs,
//! keeping the token on the server.

use std::collections::{HashMap, HashSet};

use futures::stream::{self, StreamExt};
use serde::Deserialize;
use serde_json::Value;

use super::util::{date, num, opt_text, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("plex", |c| Box::pin(test(c)));
    r.media_sessions
        .insert("plex", |c, q| Box::pin(sessions(c, q)));
    r.media_releases.insert("plex", |c| Box::pin(releases(c)));
    r.stats.insert("plex", |c| Box::pin(stats(c)));
}

/// Same limit as the Jellyfin and Emby integrations.
const MEDIA_RELEASES_LIMIT: usize = 100;
/// Releases whose artwork is inlined; the rest go without, to keep the widget's data small.
const INLINE_ARTWORK_LIMIT: usize = 40;
/// Default page size of /library/recentlyAdded.
const EPISODES_PAGE_SIZE: usize = 50;

async fn get(c: &Ctx, path: &str) -> R<Value> {
    c.json(
        c.get(path)
            .header("X-Plex-Token", c.secret("apiKey")?)
            .header("Accept", "application/json"),
    )
    .await
}

async fn test(c: Ctx) -> R<()> {
    get(&c, "/prefs").await.map(|_| ())
}

// --- sessions ----------------------------------------------------------------------------------

/// Plex's JSON gives single children as objects; its XML (and Homarr's parser) as lists.
fn first(v: &Value) -> &Value {
    match v {
        Value::Array(a) => a.first().unwrap_or(&Value::Null),
        other => other,
    }
}

fn opt_num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

fn playing_type(kind: &str) -> &'static str {
    match kind {
        "movie" => "movie",
        "track" => "audio",
        _ => "video",
    }
}

fn map_session(m: &Value) -> Option<StreamSession> {
    let player = first(&m["Player"]);
    if !player.is_object() {
        return None;
    }
    let user = first(&m["User"]);
    let session = first(&m["Session"]);
    let transcode = first(&m["TranscodeSession"]);
    let media = first(&m["Media"]);
    let kind = m["type"].as_str().unwrap_or("");
    let episode = kind == "episode";
    // Plex says "transcode" when a stream is re-encoded; "copy" and no decision are direct.
    let direct = |d: &Value| d.as_str() != Some("transcode");
    let transcoding = !(direct(&transcode["videoDecision"]) && direct(&transcode["audioDecision"]));
    let live = m["live"] == "1" || m["live"] == 1 || m["live"] == true;
    Some(StreamSession {
        session_id: opt_text(&session["id"]).unwrap_or_else(|| "unknown".into()),
        session_name: format!("{} ({})", text(&player["product"]), text(&player["title"])),
        user: SessionUser {
            user_id: opt_text(&user["id"])
                .or_else(|| user["id"].as_i64().map(|i| i.to_string()))
                .unwrap_or_else(|| "Anonymous".into()),
            username: opt_text(&user["title"]).unwrap_or_else(|| "Anonymous".into()),
            profile_picture_url: opt_text(&user["thumb"]),
        },
        currently_playing: Some(NowPlaying {
            kind: if live { "tv" } else { playing_type(kind) }.into(),
            name: opt_text(&m["grandparentTitle"])
                .or_else(|| opt_text(&m["title"]))
                .unwrap_or_else(|| "Unknown".into()),
            season_name: opt_text(&m["parentTitle"]),
            episode_name: if episode { opt_text(&m["title"]) } else { None },
            album_name: if kind == "track" {
                opt_text(&m["parentTitle"])
            } else {
                None
            },
            episode_count: opt_num(&m["index"]).map(|n| n as u32),
            playback: Playback {
                state: player["state"]
                    .as_str()
                    .filter(|s| matches!(*s, "playing" | "paused" | "buffering"))
                    .map(str::to_string),
                position_ms: opt_num(&m["viewOffset"]),
                duration_ms: opt_num(&m["duration"]),
                percent: None,
            },
            location: session["location"]
                .as_str()
                .filter(|l| matches!(*l, "lan" | "wan"))
                .map(str::to_string),
            bitrate_kbps: opt_num(&session["bandwidth"]).or_else(|| opt_num(&media["bitrate"])),
            transcoding: Some(transcoding),
            ..Default::default()
        }),
    })
}

async fn sessions(c: Ctx, _q: CurrentSessionsInput) -> R<Vec<StreamSession>> {
    let v = get(&c, "/status/sessions").await?;
    Ok(v["MediaContainer"]["Metadata"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(map_session)
        .collect())
}

// --- recently added ----------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Episode {
    key: String,
    title: Option<String>,
    summary: Option<String>,
    duration: Option<f64>,
    index: Option<i64>,
    parent_key: Option<String>,
    parent_index: Option<i64>,
    parent_title: Option<String>,
    parent_thumb: Option<String>,
    thumb: Option<String>,
    grandparent_key: Option<String>,
    grandparent_title: Option<String>,
    grandparent_thumb: Option<String>,
    grandparent_art: Option<String>,
    art: Option<String>,
    added_at: f64,
    originally_available_at: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct Img {
    #[serde(rename = "type")]
    kind: String,
    url: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    key: String,
    parent_key: Option<String>,
    studio: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    title: String,
    parent_title: Option<String>,
    grandparent_title: Option<String>,
    summary: Option<String>,
    duration: Option<f64>,
    added_at: f64,
    rating: Option<f64>,
    tagline: Option<String>,
    originally_available_at: Option<String>,
    #[serde(rename = "Media")]
    media: Option<Vec<Value>>,
    #[serde(rename = "Image")]
    image: Option<Vec<Option<Img>>>,
    #[serde(rename = "Genre", default)]
    genre: Vec<Value>,
    #[serde(skip)]
    latest_episode: Option<Episode>,
}

impl Item {
    fn image(&self, kind: &str) -> Option<&str> {
        self.image
            .iter()
            .flatten()
            .flatten()
            .find(|i| i.kind == kind)
            .map(|i| i.url.as_str())
    }
}

/// Seasons are listed by "/library/metadata/{key}/children" and episodes point at theirs with
/// parentKey "/library/metadata/{key}", so both map to the season they belong to.
fn season_key(item: &Item) -> Option<String> {
    match item.kind.as_str() {
        "season" => Some(item.key.trim_end_matches("/children").to_string()),
        "episode" => item.parent_key.clone(),
        _ => None,
    }
}

fn episode_subtitle(e: &Episode) -> Option<String> {
    let (s, n) = (e.parent_index?, e.index?);
    let code = format!("S{s:02}E{n:02}");
    Some(match &e.title {
        Some(t) => format!("{code} \u{2013} {t}"),
        None => code,
    })
}

fn episode_images(e: &Episode) -> Option<Vec<Option<Img>>> {
    let mut out = Vec::new();
    if let Some(p) = e
        .grandparent_thumb
        .as_ref()
        .or(e.parent_thumb.as_ref())
        .or(e.thumb.as_ref())
    {
        out.push(Some(Img {
            kind: "coverPoster".into(),
            url: p.clone(),
        }));
    }
    if let Some(b) = e.art.as_ref().or(e.grandparent_art.as_ref()) {
        out.push(Some(Img {
            kind: "background".into(),
            url: b.clone(),
        }));
    }
    (!out.is_empty()).then_some(out)
}

/// `/library/recentlyAdded` dates seasons by when the season was added, so new episodes of an
/// existing season never surface. Merge in the newest episode of every season: entries with
/// newer episodes move up to the episode's date, and seasons no longer listed come back.
fn merge_episodes(items: Vec<Item>, episodes: &[Episode]) -> Vec<Item> {
    if episodes.is_empty() {
        return items;
    }
    // Episodes come newest first, so the first per season or show is the newest.
    let mut by_season: Vec<(String, &Episode)> = Vec::new();
    let mut by_show: HashMap<&str, &Episode> = HashMap::new();
    for e in episodes {
        if let Some(pk) = &e.parent_key {
            if !by_season.iter().any(|(k, _)| k == pk) {
                by_season.push((pk.clone(), e));
            }
        }
        if let Some(gk) = &e.grandparent_key {
            by_show.entry(gk.as_str()).or_insert(e);
        }
    }
    let season_of = |k: &str| by_season.iter().find(|(s, _)| s == k).map(|(_, e)| *e);

    let listed: HashSet<String> = items
        .iter()
        .filter_map(|i| {
            if i.kind == "show" {
                Some(i.key.clone())
            } else {
                season_key(i)
            }
        })
        .collect();
    let mut out: Vec<Item> = items
        .into_iter()
        .map(|item| {
            let ep = if item.kind == "show" {
                by_show.get(item.key.as_str()).copied()
            } else {
                season_key(&item).and_then(|k| season_of(&k))
            };
            let Some(ep) = ep else { return item };
            if item.kind != "show" && ep.added_at <= item.added_at {
                return item;
            }
            if item.kind == "episode" {
                return Item {
                    key: ep.key.clone(),
                    media: None,
                    title: ep.title.clone().unwrap_or(item.title.clone()),
                    parent_title: ep.parent_title.clone().or(item.parent_title.clone()),
                    grandparent_title: ep
                        .grandparent_title
                        .clone()
                        .or(item.grandparent_title.clone()),
                    image: episode_images(ep).or(item.image.clone()),
                    summary: ep.summary.clone(),
                    duration: ep.duration,
                    added_at: ep.added_at,
                    originally_available_at: ep.originally_available_at.clone(),
                    latest_episode: Some(ep.clone()),
                    ..item
                };
            }
            Item {
                added_at: item.added_at.max(ep.added_at),
                originally_available_at: ep
                    .originally_available_at
                    .clone()
                    .or(item.originally_available_at.clone()),
                latest_episode: Some(ep.clone()),
                ..item
            }
        })
        .collect();
    for (season, ep) in &by_season {
        if listed.contains(season) || listed.contains(ep.grandparent_key.as_deref().unwrap_or("")) {
            continue;
        }
        out.push(Item {
            key: format!("{season}/children"),
            kind: "season".into(),
            title: ep
                .parent_title
                .clone()
                .unwrap_or_else(|| match ep.parent_index {
                    Some(n) => format!("Season {n}"),
                    None => "Season".into(),
                }),
            parent_title: ep.grandparent_title.clone(),
            added_at: ep.added_at,
            originally_available_at: ep.originally_available_at.clone(),
            latest_episode: Some((*ep).clone()),
            image: episode_images(ep),
            ..Default::default()
        });
    }
    out.sort_by(|a, b| b.added_at.total_cmp(&a.added_at));
    out
}

fn release_type(kind: &str) -> &'static str {
    match kind {
        "movie" => "movie",
        "show" | "season" | "episode" => "tv",
        "album" | "artist" | "track" => "music",
        _ => "unknown",
    }
}

/// encodeURIComponent, for the details link.
fn encode_component(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Plex Web's details page. External addresses may already point at Plex Web.
fn details_href(c: &Ctx, machine: &str, key: &str) -> String {
    let external = !c.integ.external_url.is_empty();
    let base = if external {
        &c.integ.external_url
    } else {
        &c.integ.url
    };
    let mut base = base.trim_end_matches('/');
    if external {
        base = base
            .strip_suffix("/web/index.html")
            .or_else(|| base.strip_suffix("/web"))
            .unwrap_or(base);
    }
    format!(
        "{base}/web/index.html#!/server/{machine}/details?key={}",
        encode_component(&key.replace("/children", ""))
    )
}

fn map_release(c: &Ctx, machine: &str, item: &Item) -> MediaRelease {
    let mut subtitle = item.latest_episode.as_ref().and_then(|e| {
        episode_subtitle(e).or_else(|| {
            if item.kind == "show" {
                e.title.clone()
            } else {
                None
            }
        })
    });
    let title = match item.kind.as_str() {
        "episode" => item.grandparent_title.clone().unwrap_or(item.title.clone()),
        "season" => item.parent_title.clone().unwrap_or(item.title.clone()),
        _ => item.title.clone(),
    };
    if subtitle.is_none() {
        subtitle = if title == item.title {
            item.tagline.clone()
        } else {
            Some(item.title.clone())
        };
    }
    let release = item
        .originally_available_at
        .as_ref()
        .map(|d| Value::String(d.clone()));
    MediaRelease {
        id: item
            .media
            .as_ref()
            .and_then(|m| m.first())
            .map(|m| text(&m["id"]))
            .filter(|s| !s.is_empty())
            .unwrap_or(item.key.clone()),
        kind: release_type(&item.kind).into(),
        title,
        subtitle,
        description: item.summary.clone(),
        release_date: release
            .and_then(|d| date(&d))
            .or_else(|| super::util::unix(item.added_at)),
        poster: None,
        backdrop: None,
        producer: item.studio.clone(),
        rating: item.rating.map(|r| format!("{r:.1}")),
        tags: item
            .genre
            .iter()
            .filter_map(|g| opt_text(&g["tag"]))
            .collect(),
        href: details_href(c, machine, &item.key),
        length: item
            .duration
            .filter(|d| *d > 0.0)
            .map(|d| (d / 1000.0).round()),
    }
}

/// Base64, for data URLs.
pub fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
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

/// Fetch an image with the integration's credentials and return it as a data URL.
pub async fn data_url(req: reqwest::RequestBuilder, max_bytes: usize) -> Option<String> {
    let res = req.send().await.ok().filter(|r| r.status().is_success())?;
    let kind = res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_string();
    if !kind.starts_with("image/") {
        return None;
    }
    let bytes = res.bytes().await.ok().filter(|b| b.len() <= max_bytes)?;
    Some(format!("data:{kind};base64,{}", base64(&bytes)))
}

async fn artwork(c: &Ctx, path: &str, w: u32, h: u32) -> Option<String> {
    let req = c
        .get("/photo/:/transcode")
        .header("X-Plex-Token", c.secret("apiKey").ok()?)
        .query(&[
            ("width", w.to_string()),
            ("height", h.to_string()),
            ("minSize", "1".into()),
            ("upscale", "1".into()),
            ("url", path.into()),
        ]);
    data_url(req, 512 * 1024).await
}

/// The newest episodes of every show library, newest first. A library that fails is skipped.
async fn recent_episodes(c: &Ctx) -> Vec<Episode> {
    let Ok(sections) = get(c, "/library/sections").await else {
        return Vec::new();
    };
    let keys: Vec<String> = sections["MediaContainer"]["Directory"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["type"] == "show")
        .map(|d| text(&d["key"]))
        .collect();
    let paths: Vec<String> = keys
        .iter()
        .map(|k| {
            format!(
                "/library/sections/{}/all?type=4&sort=addedAt:desc&X-Plex-Container-Start=0&X-Plex-Container-Size={EPISODES_PAGE_SIZE}",
                encode_component(k)
            )
        })
        .collect();
    let pages = futures::future::join_all(paths.iter().map(|p| get(c, p))).await;
    let mut eps: Vec<Episode> = pages
        .into_iter()
        .flatten()
        .flat_map(|v| {
            serde_json::from_value::<Vec<Episode>>(v["MediaContainer"]["Metadata"].clone())
                .unwrap_or_default()
        })
        .collect();
    eps.sort_by(|a, b| b.added_at.total_cmp(&a.added_at));
    eps
}

async fn releases(c: Ctx) -> R<Vec<MediaRelease>> {
    let (identity, recent, episodes) = tokio::join!(
        get(&c, "/identity"),
        get(&c, "/library/recentlyAdded"),
        recent_episodes(&c)
    );
    let machine = text(&identity?["MediaContainer"]["machineIdentifier"]);
    let items: Vec<Item> = match &recent?["MediaContainer"]["Metadata"] {
        Value::Null => Vec::new(),
        v => serde_json::from_value(v.clone())?,
    };
    let items: Vec<Item> = merge_episodes(items, &episodes)
        .into_iter()
        .filter(|i| i.image.is_some())
        .take(MEDIA_RELEASES_LIMIT)
        .collect();
    let mut out: Vec<MediaRelease> = items.iter().map(|i| map_release(&c, &machine, i)).collect();
    let wanted: Vec<(usize, bool, String)> = items
        .iter()
        .enumerate()
        .take(INLINE_ARTWORK_LIMIT)
        .flat_map(|(n, i)| {
            [
                (true, i.image("coverPoster")),
                (false, i.image("background")),
            ]
            .into_iter()
            .filter_map(move |(poster, url)| Some((n, poster, url?.to_string())))
        })
        .collect();
    let fetched: Vec<(usize, bool, Option<String>)> = stream::iter(wanted)
        .map(|(n, poster, url)| {
            let c = c.clone();
            async move {
                let img = if poster {
                    artwork(&c, &url, 164, 246).await
                } else {
                    artwork(&c, &url, 480, 270).await
                };
                (n, poster, img)
            }
        })
        .buffer_unordered(8)
        .collect()
        .await;
    for (n, poster, img) in fetched {
        if poster {
            out[n].poster = img
        } else {
            out[n].backdrop = img
        }
    }
    Ok(out)
}

// --- stats -------------------------------------------------------------------------------------

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let (sessions, sections) =
        tokio::try_join!(get(&c, "/status/sessions"), get(&c, "/library/sections"))?;
    let dirs: Vec<(String, String)> = sections["MediaContainer"]["Directory"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|d| (text(&d["key"]), text(&d["type"])))
        .collect();
    let paths: Vec<String> = dirs
        .iter()
        .map(|(k, _)| {
            format!(
                "/library/sections/{}/all?X-Plex-Container-Start=0&X-Plex-Container-Size=0",
                encode_component(k)
            )
        })
        .collect();
    let sizes = futures::future::join_all(paths.iter().map(|p| get(&c, p))).await;
    let mut totals: HashMap<&str, f64> = HashMap::new();
    for ((_, kind), size) in dirs.iter().zip(sizes) {
        if let Ok(v) = size {
            *totals.entry(kind.as_str()).or_default() += num(&v["MediaContainer"]["totalSize"]);
        }
    }
    let streams = sessions["MediaContainer"]["Metadata"]
        .as_array()
        .map_or(0, Vec::len);
    let mut out = vec![stat("Streams", streams)];
    for (kind, label) in [
        ("movie", "Movies"),
        ("show", "Shows"),
        ("artist", "Artists"),
    ] {
        if let Some(n) = totals.get(kind) {
            out.push(stat(label, thousands(*n)));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::jellyfin::tests::ctx;
    use super::*;

    #[test]
    fn maps_sessions() {
        let v = json!({ "MediaContainer": { "size": 2, "Metadata": [
            { "type": "episode", "grandparentTitle": "Show", "parentTitle": "Season 2", "title": "Ep", "index": 3,
              "viewOffset": 1000, "duration": 4000,
              "User": { "id": "1", "title": "bob", "thumb": "https://plex.tv/users/1/avatar" },
              "Player": { "product": "Plex Web", "title": "Chrome", "state": "paused" },
              "Session": { "id": "s1", "bandwidth": 8000, "location": "wan" },
              "TranscodeSession": { "videoDecision": "transcode", "audioDecision": "copy" },
              "Media": [{ "bitrate": 5000 }] },
            { "type": "track", "title": "Song", "parentTitle": "Album", "grandparentTitle": "Artist" }
        ]}});
        let s: Vec<_> = v["MediaContainer"]["Metadata"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(map_session)
            .collect();
        assert_eq!(s.len(), 1, "sessions without a player are skipped");
        let p = s[0].currently_playing.as_ref().unwrap();
        assert_eq!(s[0].session_name, "Plex Web (Chrome)");
        assert_eq!(p.name, "Show");
        assert_eq!(p.kind, "video");
        assert_eq!(p.episode_name.as_deref(), Some("Ep"));
        assert_eq!(p.playback.state.as_deref(), Some("paused"));
        assert_eq!(p.location.as_deref(), Some("wan"));
        assert_eq!(p.bitrate_kbps, Some(8000.0));
        assert_eq!(p.transcoding, Some(true));
    }

    #[test]
    fn merges_new_episodes() {
        let items: Vec<Item> = serde_json::from_value(json!([
            { "key": "/library/metadata/10/children", "type": "season", "title": "Season 1", "parentTitle": "Show",
              "addedAt": 100, "Image": [{ "type": "coverPoster", "url": "/p" }] },
            { "key": "/library/metadata/50", "type": "movie", "title": "Film", "addedAt": 150, "tagline": "Wow",
              "duration": 5_400_000, "rating": 8.04, "Genre": [{ "tag": "Drama" }], "Media": [{ "id": 77 }],
              "originallyAvailableAt": "2020-05-01", "Image": [{ "type": "coverPoster", "url": "/m" }] }
        ]))
        .unwrap();
        let eps: Vec<Episode> = serde_json::from_value(json!([
            { "key": "/library/metadata/12", "title": "Newest", "parentKey": "/library/metadata/10", "parentIndex": 1,
              "index": 4, "grandparentKey": "/library/metadata/9", "grandparentTitle": "Show", "addedAt": 200 },
            { "key": "/library/metadata/31", "title": "Other", "parentKey": "/library/metadata/30", "parentIndex": 2,
              "parentTitle": "Season 2", "index": 1, "grandparentKey": "/library/metadata/29", "grandparentTitle": "Another",
              "grandparentThumb": "/t", "addedAt": 120 }
        ]))
        .unwrap();
        let merged = merge_episodes(items, &eps);
        assert_eq!(
            merged.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
            [
                "/library/metadata/10/children",
                "/library/metadata/50",
                "/library/metadata/30/children"
            ]
        );
        assert_eq!(merged[0].added_at, 200.0);

        let c = ctx("plex", "http://plex:32400");
        let season = map_release(&c, "abc", &merged[0]);
        assert_eq!(season.title, "Show");
        assert_eq!(season.subtitle.as_deref(), Some("S01E04 \u{2013} Newest"));
        assert_eq!(season.kind, "tv");
        assert_eq!(
            season.href,
            "http://plex:32400/web/index.html#!/server/abc/details?key=%2Flibrary%2Fmetadata%2F10"
        );
        let film = map_release(&c, "abc", &merged[1]);
        assert_eq!(film.id, "77");
        assert_eq!(film.subtitle.as_deref(), Some("Wow"));
        assert_eq!(film.rating.as_deref(), Some("8.0"));
        assert_eq!(film.length, Some(5400.0));
        assert_eq!(film.tags, ["Drama"]);
        assert_eq!(
            film.release_date.unwrap().to_rfc3339(),
            "2020-05-01T00:00:00+00:00"
        );
        let added = map_release(&c, "abc", &merged[2]);
        assert_eq!(added.title, "Another");
    }

    #[test]
    fn encodes() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(encode_component("/a b"), "%2Fa%20b");
    }
}
