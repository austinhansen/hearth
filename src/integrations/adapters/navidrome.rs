//! Navidrome: what's playing, library counts for the "audioStats" widget, a connection test
//! and headline stats, through the Subsonic API. Ported from Homarr's
//! navidrome/navidrome-integration.ts.
//!
//! `extra` "audioStats" returns `{ artistCount, albumCount, songCount }` (Homarr's
//! NavidromeDashboardData).

use serde_json::{Value, json};

use super::util::{num, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("navidrome", AdapterAuth::Dynamic(http_auth));
    r.test.insert("navidrome", |c| Box::pin(test(c)));
    r.media_sessions
        .insert("navidrome", |c, q| Box::pin(sessions(c, q)));
    r.extra
        .insert(("navidrome", "audioStats"), |c, _| Box::pin(dashboard(c)));
    r.stats.insert("navidrome", |c| Box::pin(stats(c)));
}

const ALBUM_PAGE_SIZE: usize = 500;
const MAX_ALBUM_PAGES: usize = 20;
const EMPTY_LIBRARY: &str = "Library not found or empty";

/// Subsonic answers 200 with `status: "failed"`; turn that into an error. Codes 40 and 41 are
/// wrong credentials. An empty library is fine where `tolerate_empty` is set.
fn check(v: Value, tolerate_empty: bool) -> R<Value> {
    let body = v
        .get("subsonic-response")
        .cloned()
        .ok_or_else(|| Error::Parse("not a Subsonic response".into()))?;
    if body["status"] != "failed" {
        return Ok(body);
    }
    let message = text(&body["error"]["message"]);
    if tolerate_empty && message == EMPTY_LIBRARY {
        return Ok(body);
    }
    match body["error"]["code"].as_i64() {
        Some(40 | 41) => Err(Error::Unauthorized),
        _ => Err(Error::Other(if message.is_empty() {
            "The Subsonic request failed.".into()
        } else {
            message
        })),
    }
}

async fn subsonic(
    c: &Ctx,
    path: &str,
    params: &[(&str, String)],
    tolerate_empty: bool,
) -> R<Value> {
    let mut q: Vec<(&str, String)> = vec![
        ("u", c.secret("username")?.to_string()),
        ("p", c.secret("password")?.to_string()),
        ("v", "1.16.1".into()),
        ("c", "hearth".into()),
        ("f", "json".into()),
    ];
    q.extend(params.iter().cloned());
    check(c.json(c.get(path).query(&q)).await?, tolerate_empty)
}

/// Subsonic JSON gives a single child as an object and several as a list.
fn as_list(v: &Value) -> Vec<&Value> {
    match v {
        Value::Array(a) => a.iter().collect(),
        Value::Null => Vec::new(),
        other => vec![other],
    }
}

async fn test(c: Ctx) -> R<()> {
    subsonic(&c, "/rest/ping.view", &[], false)
        .await
        .map(|_| ())
}

fn map_now_playing(body: &Value) -> Vec<StreamSession> {
    as_list(&body["nowPlaying"]["entry"])
        .into_iter()
        .map(|e| {
            let (user, player) = (text(&e["username"]), text(&e["playerName"]));
            StreamSession {
                session_id: format!("{user}-{player}"),
                session_name: player,
                user: SessionUser {
                    user_id: user.clone(),
                    username: user,
                    profile_picture_url: None,
                },
                currently_playing: Some(NowPlaying {
                    kind: "audio".into(),
                    name: text(&e["title"]),
                    season_name: e["artist"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(str::to_string),
                    album_name: Some(text(&e["album"])),
                    ..Default::default()
                }),
            }
        })
        .collect()
}

async fn sessions(c: Ctx, _q: CurrentSessionsInput) -> R<Vec<StreamSession>> {
    Ok(map_now_playing(
        &subsonic(&c, "/rest/getNowPlaying.view", &[], true).await?,
    ))
}

fn artist_count(body: &Value) -> usize {
    as_list(&body["artists"]["index"])
        .into_iter()
        .map(|i| as_list(&i["artist"]).len())
        .sum()
}

async fn dashboard(c: Ctx) -> R<Value> {
    let artists = subsonic(&c, "/rest/getArtists.view", &[], true).await?;
    let (mut albums, mut songs) = (0usize, 0f64);
    for page in 0..MAX_ALBUM_PAGES {
        let params = [
            ("type", "alphabeticalByName".to_string()),
            ("size", ALBUM_PAGE_SIZE.to_string()),
            ("offset", (page * ALBUM_PAGE_SIZE).to_string()),
        ];
        let body = subsonic(&c, "/rest/getAlbumList2.view", &params, true).await?;
        let list = as_list(&body["albumList2"]["album"]);
        albums += list.len();
        songs += list.iter().map(|a| num(&a["songCount"])).sum::<f64>();
        if list.len() < ALBUM_PAGE_SIZE {
            break;
        }
    }
    Ok(
        json!({ "artistCount": artist_count(&artists), "albumCount": albums, "songCount": songs as u64 }),
    )
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let d = dashboard(c).await?;
    Ok(vec![
        stat("Artists", thousands(num(&d["artistCount"]))),
        stat("Albums", thousands(num(&d["albumCount"]))),
        stat("Songs", thousands(num(&d["songCount"]))),
    ])
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move {
        Ok(req.query(&[
            ("u", c.secret("username")?),
            ("p", c.secret("password")?),
            ("v", "1.16.1"),
            ("c", "hearth"),
            ("f", "json"),
        ]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_responses() {
        let ok = json!({ "subsonic-response": { "status": "ok", "version": "1.16.1" } });
        assert!(check(ok, false).is_ok());
        let auth = json!({ "subsonic-response": { "status": "failed", "error": { "code": 40, "message": "Wrong username or password" } } });
        assert!(matches!(check(auth, false), Err(Error::Unauthorized)));
        let empty = json!({ "subsonic-response": { "status": "failed", "error": { "code": 70, "message": EMPTY_LIBRARY } } });
        assert!(check(empty.clone(), true).is_ok());
        assert!(check(empty, false).is_err());
    }

    #[test]
    fn counts_and_now_playing() {
        let body = json!({
            "artists": { "index": [
                { "name": "A", "artist": [{ "id": "1", "name": "ABBA" }, { "id": "2", "name": "AC/DC" }] },
                { "name": "B", "artist": { "id": "3", "name": "Beck" } }
            ]},
            "nowPlaying": { "entry": { "title": "Loser", "artist": "Beck", "album": "Mellow Gold", "username": "ann", "playerName": "Feishin" } }
        });
        assert_eq!(artist_count(&body), 3);
        let s = map_now_playing(&body);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].session_id, "ann-Feishin");
        let p = s[0].currently_playing.as_ref().unwrap();
        assert_eq!(p.season_name.as_deref(), Some("Beck"));
        assert_eq!(p.album_name.as_deref(), Some("Mellow Gold"));
        assert_eq!(p.kind, "audio");
    }
}
