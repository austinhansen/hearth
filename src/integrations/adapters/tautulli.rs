//! Tautulli (a Hearth extra; Homarr has no Tautulli integration): who's streaming from
//! Plex, for the media server and stats widgets.
//!
//! Every call is `GET /api/v2?apikey=…&cmd=…`, answering
//! `{ "response": { "result": "success" | "error", "message": …, "data": … } }`.

use serde_json::Value;

use super::util::{num, opt_text, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("tautulli", |c| Box::pin(test(c)));
    r.version.insert("tautulli", |c| Box::pin(version(c)));
    r.media_sessions
        .insert("tautulli", |c, q| Box::pin(sessions(c, q)));
    r.stats.insert("tautulli", |c| Box::pin(stats(c)));
}

/// Call a Tautulli command and return its `data`.
async fn cmd(c: &Ctx, command: &str) -> R<Value> {
    let req = c
        .get("/api/v2")
        .query(&[("apikey", c.secret("apiKey")?), ("cmd", command)]);
    unwrap(c.json(req).await?)
}

/// Tautulli answers a wrong API key with HTTP 200 and `result: "error"`.
fn unwrap(v: Value) -> R<Value> {
    let r = &v["response"];
    match r["result"].as_str() {
        Some("success") => Ok(r["data"].clone()),
        Some(_) => {
            let msg = text(&r["message"]);
            if msg.to_lowercase().contains("api") || msg.to_lowercase().contains("key") {
                Err(Error::Unauthorized)
            } else {
                Err(Error::Other(format!("Tautulli said: {msg}")))
            }
        }
        None => Err(Error::Parse("no response.result".into())),
    }
}

async fn test(c: Ctx) -> R<()> {
    cmd(&c, "get_tautulli_info").await.map(|_| ())
}

async fn version(c: Ctx) -> R<ServiceVersion> {
    let d = cmd(&c, "get_tautulli_info").await?;
    Ok(ServiceVersion {
        version: text(&d["tautulli_version"])
            .trim_start_matches('v')
            .to_string(),
    })
}

async fn sessions(c: Ctx, q: CurrentSessionsInput) -> R<Vec<StreamSession>> {
    let d = cmd(&c, "get_activity").await?;
    Ok(map_activity(&d, q.show_only_playing))
}

fn media_kind(t: &str) -> &'static str {
    match t {
        "movie" => "movie",
        "episode" => "tv",
        "track" => "audio",
        _ => "video",
    }
}

pub fn map_activity(d: &Value, only_playing: bool) -> Vec<StreamSession> {
    d["sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| !only_playing || s["state"] != "paused")
        .map(|s| {
            let media_type = s["media_type"].as_str().unwrap_or("");
            let is_episode = media_type == "episode";
            let is_track = media_type == "track";
            // Shows are named by the series, with the episode underneath, as Jellyfin does.
            let name = if is_episode || is_track {
                opt_text(&s["grandparent_title"]).unwrap_or_else(|| text(&s["title"]))
            } else {
                text(&s["title"])
            };
            let state = match s["state"].as_str() {
                Some(st @ ("playing" | "paused" | "buffering")) => Some(st.to_string()),
                _ => None,
            };
            let decision = s["transcode_decision"].as_str().unwrap_or("");
            StreamSession {
                session_id: opt_text(&s["session_id"]).unwrap_or_else(|| text(&s["session_key"])),
                session_name: format!("{} ({})", text(&s["product"]), text(&s["player"])),
                user: SessionUser {
                    user_id: text(&s["user_id"]),
                    username: opt_text(&s["friendly_name"]).unwrap_or_else(|| text(&s["user"])),
                    profile_picture_url: opt_text(&s["user_thumb"])
                        .filter(|u| u.starts_with("http")),
                },
                currently_playing: Some(NowPlaying {
                    kind: media_kind(media_type).into(),
                    name,
                    season_name: if is_episode {
                        opt_text(&s["parent_title"])
                    } else {
                        None
                    },
                    episode_name: if is_episode {
                        opt_text(&s["title"])
                    } else {
                        None
                    },
                    album_name: if is_track {
                        opt_text(&s["parent_title"])
                    } else {
                        None
                    },
                    episode_count: None,
                    playback: Playback {
                        state,
                        position_ms: Some(num(&s["view_offset"])),
                        duration_ms: Some(num(&s["duration"])).filter(|d| *d > 0.0),
                        percent: None,
                    },
                    location: s["location"]
                        .as_str()
                        .filter(|l| *l == "lan" || *l == "wan")
                        .map(str::to_string),
                    bitrate_kbps: Some(num(&s["bandwidth"])).filter(|b| *b > 0.0),
                    transcoding: Some(decision == "transcode"),
                    ..Default::default()
                }),
            }
        })
        .collect()
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let d = cmd(&c, "get_activity").await?;
    Ok(vec![
        stat("Streams", thousands(num(&d["stream_count"]))),
        stat("Transcoding", thousands(num(&d["stream_count_transcode"]))),
        stat(
            "Direct play",
            thousands(num(&d["stream_count_direct_play"])),
        ),
        stat(
            "Bandwidth",
            format!("{:.1} Mbps", num(&d["total_bandwidth"]) / 1000.0),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn activity() -> Value {
        json!({
            "stream_count": "2", "stream_count_transcode": 1, "stream_count_direct_play": 1, "total_bandwidth": 12500,
            "sessions": [
                { "session_id": "abc", "session_key": "7", "media_type": "episode", "title": "The Return",
                  "parent_title": "Season 2", "grandparent_title": "Severance", "state": "playing",
                  "view_offset": "600000", "duration": "3000000", "location": "wan", "bandwidth": "8000",
                  "transcode_decision": "transcode", "product": "Plex Web", "player": "Firefox",
                  "user_id": 12, "friendly_name": "Sam", "user": "sam", "user_thumb": "https://plex.tv/users/x/avatar" },
                { "session_key": "8", "media_type": "movie", "title": "Dune", "state": "paused",
                  "view_offset": 1000, "duration": 9000, "location": "lan", "bandwidth": 0,
                  "transcode_decision": "direct play", "product": "Plex for Apple TV", "player": "Living Room",
                  "user_id": "3", "user": "alex", "user_thumb": "" }
            ]
        })
    }

    #[test]
    fn maps_sessions() {
        let s = map_activity(&activity(), false);
        assert_eq!(s.len(), 2);
        let ep = s[0].currently_playing.as_ref().unwrap();
        assert_eq!((ep.kind.as_str(), ep.name.as_str()), ("tv", "Severance"));
        assert_eq!(ep.episode_name.as_deref(), Some("The Return"));
        assert_eq!(ep.playback.position_ms, Some(600000.0));
        assert_eq!(ep.transcoding, Some(true));
        assert_eq!(s[0].session_name, "Plex Web (Firefox)");
        assert_eq!(s[0].user.username, "Sam");
        let movie = s[1].currently_playing.as_ref().unwrap();
        assert_eq!(
            (movie.kind.as_str(), movie.transcoding),
            ("movie", Some(false))
        );
        assert_eq!(s[1].session_id, "8");
        assert_eq!(s[1].user.username, "alex");
        assert!(s[1].user.profile_picture_url.is_none());
        assert_eq!(movie.bitrate_kbps, None);
    }

    #[test]
    fn only_playing_hides_paused() {
        assert_eq!(map_activity(&activity(), true).len(), 1);
    }

    #[test]
    fn errors_are_reported() {
        let bad =
            json!({ "response": { "result": "error", "message": "Invalid apikey", "data": {} } });
        assert!(matches!(unwrap(bad), Err(Error::Unauthorized)));
        let ok = json!({ "response": { "result": "success", "data": { "x": 1 } } });
        assert_eq!(unwrap(ok).unwrap()["x"], 1);
    }
}
