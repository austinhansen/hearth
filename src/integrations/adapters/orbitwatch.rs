//! OrbitWatch (a Hearth extra; Homarr has no OrbitWatch integration): who's reading or
//! listening in BookOrbit right now, for the media server widget, and how much over the past
//! week, for the stats widget.
//!
//! OrbitWatch's JSON API: `GET /api/activity` lists what each user has touched within its
//! active window: `user_id`, `username`, `display_name`, `book_id`, `title`, `author`,
//! `format`, `kind` ("read" or "listen"), `percentage`, `page_number`, `position_seconds`,
//! `last_update`, `device`. `GET /api/stats?days=7` has
//! `totals { seconds, sessions, books, users }`.
//! Basic auth when OrbitWatch has a login set, none otherwise.

use reqwest::Method;
use serde_json::Value;

use super::util::{expect_array, num, opt_text, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("orbitWatch", |c| Box::pin(test(c)));
    r.stats.insert("orbitWatch", |c| Box::pin(stats(c)));
    r.media_sessions
        .insert("orbitWatch", |c, q| Box::pin(sessions(c, q)));
}

async fn get(c: &Ctx, path: &str) -> R<Value> {
    let req = c.authed(Method::GET, path)?;
    c.json(req).await
}

async fn test(c: Ctx) -> R<()> {
    get(&c, "/api/activity").await.map(|_| ())
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let (activity, week) =
        tokio::try_join!(get(&c, "/api/activity"), get(&c, "/api/stats?days=7"))?;
    Ok(summarize(expect_array(activity, "activity")?, &week))
}

/// OrbitWatch has no paused state (anything in its active window counts), so
/// "show only playing" doesn't filter anything out.
async fn sessions(c: Ctx, _q: CurrentSessionsInput) -> R<Vec<StreamSession>> {
    let activity = expect_array(get(&c, "/api/activity").await?, "activity")?;
    Ok(activity.iter().map(map_session).collect())
}

/// How OrbitWatch labels BookOrbit's reading sources.
fn device_label(source: &str) -> String {
    match source {
        "web" => "Web".into(),
        "ios" => "iOS".into(),
        "watchos" => "watchOS".into(),
        "android" => "Android".into(),
        "koreader" => "KOReader".into(),
        "kobo" => "Kobo".into(),
        "manual" => "Manual".into(),
        other => other.to_string(),
    }
}

fn who(item: &Value) -> String {
    opt_text(&item["display_name"])
        .or_else(|| opt_text(&item["username"]))
        .unwrap_or_default()
}

pub fn map_session(a: &Value) -> StreamSession {
    let listening = a["kind"] == "listen";
    let device = opt_text(&a["device"])
        .filter(|d| d != "unknown")
        .map(|d| device_label(&d));
    let format = opt_text(&a["format"]).map(|f| f.to_uppercase());
    let session_name = match (device, format) {
        (Some(d), Some(f)) => format!("{d} · {f}"),
        (Some(d), None) => d,
        (None, Some(f)) => f,
        (None, None) => "BookOrbit".into(),
    };
    StreamSession {
        session_id: format!("{}-{}", text(&a["user_id"]), text(&a["book_id"])),
        session_name,
        user: SessionUser {
            user_id: text(&a["user_id"]),
            username: who(a),
            profile_picture_url: None,
        },
        currently_playing: Some(NowPlaying {
            kind: if listening { "audiobook" } else { "book" }.into(),
            name: text(&a["title"]),
            author_name: opt_text(&a["author"]),
            page_number: if listening {
                None
            } else {
                a["page_number"].as_u64().map(|n| n as u32)
            },
            playback: Playback {
                state: None,
                position_ms: if listening {
                    a["position_seconds"].as_f64().map(|s| s * 1000.0)
                } else {
                    None
                },
                duration_ms: None,
                percent: a["percentage"].as_f64().map(|p| p.clamp(0.0, 100.0)),
            },
            ..Default::default()
        }),
    }
}

pub fn summarize(activity: Vec<Value>, week: &Value) -> Vec<Stat> {
    let listening = activity.iter().filter(|i| i["kind"] == "listen").count();
    let reading = activity.len() - listening;
    let t = &week["totals"];
    let mut out = vec![
        stat("Reading now", reading),
        stat("Listening now", listening),
        stat("Hours this week", thousands(num(&t["seconds"]) / 3600.0)),
        stat("Books this week", thousands(num(&t["books"]))),
    ];
    if let Some(first) = activity.first() {
        out.push(stat(
            "Latest",
            format!("{}: {}", who(first), text(&first["title"])),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn counts_reading_and_listening() {
        let activity = vec![
            json!({ "kind": "listen", "display_name": "Sam", "username": "sam", "title": "Dune" }),
            json!({ "kind": "read", "display_name": "", "username": "alex", "title": "Emma" }),
            json!({ "kind": "read", "username": "kit", "title": "Ulysses" }),
        ];
        let week =
            json!({ "totals": { "seconds": 45000, "sessions": 30, "books": 6, "users": 3 } });
        let s = summarize(activity, &week);
        let get = |l: &str| s.iter().find(|x| x.label == l).unwrap().value.clone();
        assert_eq!(get("Reading now"), "2");
        assert_eq!(get("Listening now"), "1");
        assert_eq!(get("Hours this week"), "13");
        assert_eq!(get("Books this week"), "6");
        assert_eq!(get("Latest"), "Sam: Dune");
    }

    #[test]
    fn maps_sessions() {
        let listen = map_session(&json!({
            "user_id": 4, "username": "sam", "display_name": "Sam", "book_id": 9,
            "title": "Dune", "author": "Frank Herbert", "format": "m4b", "kind": "listen",
            "percentage": 42.5, "page_number": null, "position_seconds": 3723.0,
            "last_update": "2026-12-03T10:00:00Z", "device": "ios", "today_seconds": 600
        }));
        assert_eq!(listen.session_id, "4-9");
        assert_eq!(listen.session_name, "iOS · M4B");
        assert_eq!(listen.user.username, "Sam");
        let p = listen.currently_playing.unwrap();
        assert_eq!((p.kind.as_str(), p.name.as_str()), ("audiobook", "Dune"));
        assert_eq!(p.author_name.as_deref(), Some("Frank Herbert"));
        assert_eq!(p.playback.position_ms, Some(3_723_000.0));
        assert_eq!(p.playback.percent, Some(42.5));
        assert_eq!(p.page_number, None);

        let read = map_session(&json!({
            "user_id": 5, "username": "alex", "display_name": "", "book_id": 2,
            "title": "Emma", "author": null, "format": "epub", "kind": "read",
            "percentage": 10.0, "page_number": 37, "position_seconds": null, "device": null
        }));
        assert_eq!(read.session_name, "EPUB");
        assert_eq!(read.user.username, "alex");
        let p = read.currently_playing.unwrap();
        assert_eq!(p.kind, "book");
        assert_eq!(p.page_number, Some(37));
        assert_eq!(p.playback.position_ms, None);
        assert_eq!(p.author_name, None);
    }

    #[test]
    fn nobody_active() {
        let s = summarize(vec![], &json!({ "totals": {} }));
        assert_eq!(s.len(), 4);
    }
}
