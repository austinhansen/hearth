//! Jellyfin: current sessions, recently added media, a connection test and library stats.
//! Ported from Homarr's jellyfin/jellyfin-integration.ts.
//!
//! Jellyfin accepts an API key, or a username and password exchanged for an access token at
//! `/Users/AuthenticateByName`. Either way the token goes in a `MediaBrowser … Token="…"`
//! authorization header. Tokens from a login are kept per integration and renewed on a 401.
//!
//! The session mapping and location helpers are shared with Emby, whose API is the same shape.

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::{LazyLock, Mutex};

use futures::future::join_all;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::util::{date, expect_array, num, opt_text, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("jellyfin", AdapterAuth::Dynamic(http_auth));
    r.test.insert("jellyfin", |c| Box::pin(test(c)));
    r.media_sessions
        .insert("jellyfin", |c, q| Box::pin(sessions(c, q)));
    r.media_releases
        .insert("jellyfin", |c| Box::pin(releases(c)));
    r.stats.insert("jellyfin", |c| Box::pin(stats(c)));
}

/// Hearth's device id; its own sessions are left out of the list.
const DEVICE_ID: &str = "hearth";
const AUTH_PREFIX: &str =
    r#"MediaBrowser Client="Hearth", Device="Hearth", DeviceId="hearth", Version="0.1.0""#;

// --- authentication ------------------------------------------------------------------------

/// Access tokens from username/password logins, by integration id.
static TOKENS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

async fn login(c: &Ctx) -> R<String> {
    let body = json!({ "Username": c.secret("username")?, "Pw": c.secret("password")? });
    let res = c
        .post("/Users/AuthenticateByName")
        .header("Authorization", AUTH_PREFIX)
        .json(&body)
        .send()
        .await?;
    if !res.status().is_success() {
        return Err(Error::from_status(res.status()));
    }
    let v: Value = res.json().await?;
    let token = opt_text(&v["AccessToken"]).ok_or(Error::Unauthorized)?;
    TOKENS
        .lock()
        .unwrap()
        .insert(c.integ.id.clone(), token.clone());
    Ok(token)
}

async fn token(c: &Ctx, fresh: bool) -> R<String> {
    if c.has_secret("apiKey") {
        return Ok(c.secret("apiKey")?.to_string());
    }
    if !fresh && let Some(t) = TOKENS.lock().unwrap().get(&c.integ.id) {
        return Ok(t.clone());
    }
    login(c).await
}

/// An authenticated JSON request, logging in again once if a stored token was refused.
async fn call(c: &Ctx, method: Method, path: &str, query: &[(&str, String)]) -> R<Value> {
    let send = |t: String| {
        c.request(method.clone(), path)
            .header("Authorization", format!(r#"{AUTH_PREFIX}, Token="{t}""#))
            .query(query)
            .send()
    };
    let mut res = send(token(c, false).await?).await?;
    if res.status() == StatusCode::UNAUTHORIZED && !c.has_secret("apiKey") {
        res = send(token(c, true).await?).await?;
    }
    if !res.status().is_success() {
        return Err(Error::from_status(res.status()));
    }
    let bytes = res.bytes().await?;
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_slice(&bytes)?)
}

// --- shared with Emby ----------------------------------------------------------------------

pub fn ticks_to_ms(v: &Value) -> Option<f64> {
    v.as_f64().map(|t| (t / 10_000.0).round())
}

/// The host part of a `RemoteEndPoint` ("1.2.3.4:5678", "[::1]:80", "::1", "1.2.3.4").
fn extract_host(ep: &str) -> &str {
    if let Some(rest) = ep.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(rest);
    }
    if ep.split(':').count() == 2 {
        &ep[..ep.rfind(':').unwrap_or(ep.len())]
    } else {
        ep
    }
}

/// Whether a client is on the local network, from its address. Jellyfin and Emby don't say.
pub fn parse_location(ep: &Value) -> Option<String> {
    let ep = ep.as_str().filter(|s| !s.is_empty())?;
    let ip: IpAddr = extract_host(ep).parse().ok()?;
    let ip = match ip {
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(v6)),
        v4 => v4,
    };
    let lan = match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            v6.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    };
    Some(if lan { "lan" } else { "wan" }.into())
}

/// Homarr's mapping of Jellyfin item kinds to what's playing.
pub fn convert_type(kind: &str) -> &'static str {
    match kind {
        "Audio" | "MusicVideo" => "audio",
        "Episode" | "Video" => "video",
        "Movie" => "movie",
        _ => "tv",
    }
}

/// One `/Sessions` entry. `avatar` builds a user's picture URL from their id.
pub fn map_session(
    s: &Value,
    own_device: &str,
    only_playing: bool,
    avatar: impl Fn(&str) -> String,
) -> Option<StreamSession> {
    let user_id = s["UserId"].as_str()?;
    if s["DeviceId"].as_str() == Some(own_device) {
        return None;
    }
    let item = &s["NowPlayingItem"];
    if only_playing && !item.is_object() {
        return None;
    }
    let currently_playing = item.is_object().then(|| {
        let ti = &s["TranscodingInfo"];
        let streams_bps: f64 = item["MediaStreams"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| num(&m["BitRate"]))
            .sum();
        let bps = ti["Bitrate"]
            .as_f64()
            .or_else(|| item["MediaSources"][0]["Bitrate"].as_f64())
            .or((streams_bps > 0.0).then_some(streams_bps));
        let is_episode = item["Type"] == "Episode";
        let video_direct = ti["IsVideoDirect"].as_bool().unwrap_or(true);
        let audio_direct = ti["IsAudioDirect"].as_bool().unwrap_or(true);
        NowPlaying {
            kind: convert_type(item["Type"].as_str().unwrap_or("")).into(),
            name: opt_text(&item["SeriesName"])
                .or_else(|| opt_text(&item["Name"]))
                .unwrap_or_default(),
            season_name: opt_text(&item["SeasonName"]),
            episode_name: if is_episode {
                opt_text(&item["EpisodeTitle"]).or_else(|| {
                    item["SeriesName"]
                        .is_string()
                        .then(|| opt_text(&item["Name"]))
                        .flatten()
                })
            } else {
                None
            },
            album_name: opt_text(&item["Album"]),
            episode_count: item["EpisodeCount"].as_u64().map(|n| n as u32),
            playback: Playback {
                state: Some(
                    if s["PlayState"]["IsPaused"] == true {
                        "paused"
                    } else {
                        "playing"
                    }
                    .into(),
                ),
                position_ms: ticks_to_ms(&s["PlayState"]["PositionTicks"]),
                duration_ms: ticks_to_ms(&item["RunTimeTicks"]),
                percent: None,
            },
            location: parse_location(&s["RemoteEndPoint"]),
            bitrate_kbps: bps.map(|b| (b / 1000.0).round()),
            transcoding: Some(!(video_direct && audio_direct)),
            ..Default::default()
        }
    });
    Some(StreamSession {
        session_id: text(&s["Id"]),
        session_name: format!("{} ({})", text(&s["Client"]), text(&s["DeviceName"])),
        user: SessionUser {
            user_id: user_id.into(),
            username: text(&s["UserName"]),
            profile_picture_url: Some(avatar(user_id)),
        },
        currently_playing,
    })
}

/// Homarr's release kinds for Jellyfin and Emby item types.
pub fn release_type(kind: &str) -> &'static str {
    match kind {
        "Audio" | "AudioBook" | "MusicAlbum" => "music",
        "Book" => "book",
        "Episode" | "Series" | "Season" => "tv",
        "Movie" => "movie",
        "Video" => "video",
        _ => "unknown",
    }
}

pub fn rating(v: &Value) -> Option<String> {
    v.as_f64().map(|r| format!("{r:.1}"))
}

pub fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str().map(str::to_string))
        .collect()
}

// --- capabilities --------------------------------------------------------------------------

async fn test(c: Ctx) -> R<()> {
    call(&c, Method::GET, "/System/Info", &[]).await.map(|_| ())
}

async fn sessions(c: Ctx, q: CurrentSessionsInput) -> R<Vec<StreamSession>> {
    let v = call(&c, Method::GET, "/Sessions", &[]).await?;
    Ok(expect_array(v, "sessions")?
        .iter()
        .filter_map(|s| {
            map_session(s, DEVICE_ID, q.show_only_playing, |id| {
                c.external_url(&format!("/Users/{id}/Images/Primary"))
            })
        })
        .collect())
}

/// Episodes only carry their own name, so the show's name is the title.
fn release_title(item: &Value) -> String {
    if item["Type"] == "Episode"
        && let Some(series) = opt_text(&item["SeriesName"])
    {
        return series;
    }
    text(&item["Name"])
}

fn episode_subtitle(item: &Value) -> Option<String> {
    if !item["SeriesName"].is_string() {
        return item["Taglines"][0].as_str().map(str::to_string);
    }
    let name = opt_text(&item["Name"])
        .or_else(|| opt_text(&item["EpisodeTitle"]))
        .unwrap_or_default();
    match (
        item["ParentIndexNumber"].as_i64(),
        item["IndexNumber"].as_i64(),
    ) {
        (Some(s), Some(e)) => {
            let code = format!("S{s:02}E{e:02}");
            Some(if name.is_empty() {
                code
            } else {
                format!("{code} – {name}")
            })
        }
        _ => (!name.is_empty()).then_some(name),
    }
}

/// Recent episodes by series, keeping those added within a day of each series' newest one
/// (Jellyfin groups additions the same way).
fn group_recent_episodes(items: &[Value]) -> HashMap<String, Vec<&Value>> {
    let mut by_series: HashMap<String, Vec<&Value>> = HashMap::new();
    for i in items {
        if i["Type"] == "Episode"
            && let Some(sid) = opt_text(&i["SeriesId"])
        {
            by_series.entry(sid).or_default().push(i);
        }
    }
    for eps in by_series.values_mut() {
        let dated: Vec<(&Value, i64)> = eps
            .iter()
            .filter_map(|e| Some((*e, date(&e["DateCreated"])?.timestamp_millis())))
            .collect();
        let Some(newest) = dated.iter().map(|(_, t)| *t).max() else {
            continue;
        };
        let cutoff = newest - 24 * 60 * 60 * 1000;
        *eps = dated
            .into_iter()
            .filter(|(_, t)| *t >= cutoff)
            .map(|(e, _)| e)
            .collect();
    }
    by_series
}

/// Collapse batches of episodes from one series into the series, as Jellyfin's home page does.
/// `series` holds the series fetched for every batch of more than one episode.
fn collapse(items: &[Value], series: &HashMap<String, Value>) -> Vec<Value> {
    let recent = group_recent_episodes(items);
    let mut shown = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let sid = opt_text(&item["SeriesId"]);
        let Some(sid) = sid.filter(|_| item["Type"] == "Episode") else {
            out.push(item.clone());
            continue;
        };
        match series.get(&sid) {
            Some(parent) => {
                if shown.insert(sid) {
                    out.push(parent.clone());
                }
            }
            None => {
                // A single addition shows its newest episode only.
                if let Some(eps) = recent.get(&sid)
                    && eps.len() == 1
                    && eps[0]["Id"] != item["Id"]
                {
                    continue;
                }
                out.push(item.clone());
            }
        }
    }
    out
}

fn map_release(c: &Ctx, item: &Value) -> Option<MediaRelease> {
    let id = item["Id"].as_str()?;
    let is_episode = item["Type"] == "Episode";
    let backdrop_id = if item["BackdropImageTags"]
        .as_array()
        .is_some_and(|a| !a.is_empty())
    {
        Some(id.to_string())
    } else if item["ParentBackdropImageTags"]
        .as_array()
        .is_some_and(|a| !a.is_empty())
    {
        opt_text(&item["ParentBackdropItemId"])
    } else {
        None
    };
    Some(MediaRelease {
        id: id.into(),
        kind: release_type(item["Type"].as_str().unwrap_or("")).into(),
        title: release_title(item),
        subtitle: if is_episode {
            episode_subtitle(item)
        } else {
            item["Taglines"][0].as_str().map(str::to_string)
        },
        description: opt_text(&item["Overview"]),
        release_date: date(&item["PremiereDate"]).or_else(|| date(&item["DateCreated"])),
        poster: Some(c.external_url(&format!(
            "/Items/{id}/Images/Primary?maxHeight=492&maxWidth=328&quality=90"
        ))),
        backdrop: backdrop_id.map(|b| {
            c.external_url(&format!(
                "/Items/{b}/Images/Backdrop/0?maxWidth=960&quality=70"
            ))
        }),
        producer: opt_text(&item["Studios"][0]["Name"]),
        rating: rating(&item["CommunityRating"]),
        tags: strings(&item["Genres"]),
        href: c.external_url(&format!(
            "/web/index.html#!/details?id={id}&serverId={}",
            text(&item["ServerId"])
        )),
        length: None,
    })
}

/// The newer `/Items/…?userId=` routes, falling back to the `/Users/{id}/…` ones older
/// servers serve.
async fn user_route(c: &Ctx, user: &str, path: &str, query: &[(&str, String)]) -> R<Value> {
    let mut q = query.to_vec();
    q.push(("userId", user.to_string()));
    match call(c, Method::GET, path, &q).await {
        Err(Error::NotFound) => call(c, Method::GET, &format!("/Users/{user}{path}"), query).await,
        other => other,
    }
}

async fn releases(c: Ctx) -> R<Vec<MediaRelease>> {
    let users = call(&c, Method::GET, "/Users", &[]).await?;
    let user = users[0]["Id"]
        .as_str()
        .ok_or_else(|| Error::Other("Jellyfin has no users.".into()))?
        .to_string();
    let latest = user_route(
        &c,
        &user,
        "/Items/Latest",
        &[
            (
                "fields",
                "CustomRating,Studios,Genres,ChildCount,DateCreated,Overview,Taglines".into(),
            ),
            ("limit", "100".into()),
            // Grouping uses the first library's type and can leave out items from others.
            ("groupItems", "false".into()),
        ],
    )
    .await?;
    let items = expect_array(latest, "items")?;
    let batches: Vec<String> = group_recent_episodes(&items)
        .into_iter()
        .filter(|(_, e)| e.len() > 1)
        .map(|(id, _)| id)
        .collect();
    let paths: Vec<String> = batches.iter().map(|id| format!("/Items/{id}")).collect();
    let fetched = join_all(paths.iter().map(|p| user_route(&c, &user, p, &[]))).await;
    let series: HashMap<String, Value> = fetched
        .into_iter()
        .flatten()
        .filter(|s| s["Type"] == "Series")
        .filter_map(|s| Some((opt_text(&s["Id"])?, s)))
        .collect();
    Ok(collapse(&items, &series)
        .iter()
        .filter_map(|i| map_release(&c, i))
        .collect())
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let (counts, sessions) = tokio::try_join!(
        call(&c, Method::GET, "/Items/Counts", &[]),
        call(&c, Method::GET, "/Sessions", &[])
    )?;
    Ok(counts_stats(&counts, &sessions, DEVICE_ID))
}

/// Streams playing now and library sizes from `/Items/Counts` (Jellyfin and Emby).
pub fn counts_stats(counts: &Value, sessions: &Value, own_device: &str) -> Vec<Stat> {
    let playing = sessions
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["NowPlayingItem"].is_object() && s["DeviceId"].as_str() != Some(own_device))
        .count();
    vec![
        stat("Streams", playing),
        stat("Movies", thousands(num(&counts["MovieCount"]))),
        stat("Series", thousands(num(&counts["SeriesCount"]))),
        stat("Episodes", thousands(num(&counts["EpisodeCount"]))),
        stat("Songs", thousands(num(&counts["SongCount"]))),
    ]
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move {
        let t = token(&c, false).await?;
        Ok(req.header("Authorization", format!(r#"{AUTH_PREFIX}, Token="{t}""#)))
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use super::*;

    pub fn ctx(kind: &str, url: &str) -> Ctx {
        Arc::new(Context {
            integ: Integration {
                id: "t".into(),
                name: "T".into(),
                kind: kind.into(),
                url: url.into(),
                external_url: String::new(),
                secrets: HashMap::new(),
            },
            client: reqwest::Client::new(),
        })
    }

    #[test]
    fn locations() {
        assert_eq!(
            parse_location(&json!("192.168.1.5:5000")).as_deref(),
            Some("lan")
        );
        assert_eq!(
            parse_location(&json!("::ffff:10.0.0.2")).as_deref(),
            Some("lan")
        );
        assert_eq!(
            parse_location(&json!("[fe80::1]:8096")).as_deref(),
            Some("lan")
        );
        assert_eq!(parse_location(&json!("8.8.8.8")).as_deref(), Some("wan"));
        assert_eq!(
            parse_location(&json!("2001:db8::1")).as_deref(),
            Some("wan")
        );
        assert_eq!(parse_location(&json!("nonsense")), None);
    }

    #[test]
    fn maps_sessions() {
        let s = json!({
            "Id": "abc", "Client": "Jellyfin Web", "DeviceName": "Firefox", "DeviceId": "dev1",
            "UserId": "u1", "UserName": "alice", "RemoteEndPoint": "192.168.0.20",
            "PlayState": { "IsPaused": true, "PositionTicks": 600_000_000i64 },
            "NowPlayingItem": {
                "Type": "Episode", "Name": "Pilot", "SeriesName": "The Show", "SeasonName": "Season 1",
                "RunTimeTicks": 36_000_000_000i64, "MediaStreams": [{ "BitRate": 4_000_000 }, { "BitRate": 192_000 }]
            },
            "TranscodingInfo": { "IsVideoDirect": false, "IsAudioDirect": true }
        });
        let m = map_session(&s, DEVICE_ID, true, |id| format!("http://x/{id}")).unwrap();
        assert_eq!(m.session_name, "Jellyfin Web (Firefox)");
        assert_eq!(m.user.profile_picture_url.as_deref(), Some("http://x/u1"));
        let p = m.currently_playing.unwrap();
        assert_eq!(p.kind, "video");
        assert_eq!(p.name, "The Show");
        assert_eq!(p.episode_name.as_deref(), Some("Pilot"));
        assert_eq!(p.playback.state.as_deref(), Some("paused"));
        assert_eq!(p.playback.position_ms, Some(60_000.0));
        assert_eq!(p.playback.duration_ms, Some(3_600_000.0));
        assert_eq!(p.bitrate_kbps, Some(4192.0));
        assert_eq!(p.transcoding, Some(true));
        assert_eq!(p.location.as_deref(), Some("lan"));

        // Idle sessions, Hearth's own and ones without a user are left out as asked.
        let idle = json!({ "Id": "x", "UserId": "u1" });
        assert!(map_session(&idle, DEVICE_ID, true, |_| String::new()).is_none());
        assert!(
            map_session(&idle, DEVICE_ID, false, |_| String::new())
                .unwrap()
                .currently_playing
                .is_none()
        );
        assert!(map_session(&json!({ "Id": "x" }), DEVICE_ID, false, |_| String::new()).is_none());
        assert!(
            map_session(
                &json!({ "Id": "x", "UserId": "u", "DeviceId": "hearth" }),
                DEVICE_ID,
                false,
                |_| String::new()
            )
            .is_none()
        );
    }

    #[test]
    fn collapses_episode_batches() {
        let items = vec![
            json!({ "Id": "m1", "Type": "Movie", "Name": "Film", "ServerId": "s", "CommunityRating": 7.25,
                    "BackdropImageTags": ["t"], "Genres": ["Drama"], "Studios": [{ "Name": "Studio" }],
                    "PremiereDate": "2024-01-02T00:00:00.0000000Z" }),
            json!({ "Id": "e1", "Type": "Episode", "SeriesId": "s1", "SeriesName": "Show", "Name": "One",
                    "ParentIndexNumber": 1, "IndexNumber": 1, "DateCreated": "2024-02-01T10:00:00Z" }),
            json!({ "Id": "e2", "Type": "Episode", "SeriesId": "s1", "SeriesName": "Show", "Name": "Two",
                    "ParentIndexNumber": 1, "IndexNumber": 2, "DateCreated": "2024-02-01T12:00:00Z" }),
            json!({ "Id": "e3", "Type": "Episode", "SeriesId": "s2", "SeriesName": "Other", "Name": "Solo",
                    "ParentIndexNumber": 2, "IndexNumber": 5, "DateCreated": "2024-02-01T12:00:00Z",
                    "ParentBackdropImageTags": ["t"], "ParentBackdropItemId": "s2" }),
        ];
        let groups = group_recent_episodes(&items);
        assert_eq!(groups["s1"].len(), 2);
        let series = HashMap::from([(
            "s1".to_string(),
            json!({ "Id": "s1", "Type": "Series", "Name": "Show" }),
        )]);
        let out = collapse(&items, &series);
        assert_eq!(
            out.iter().map(|i| text(&i["Id"])).collect::<Vec<_>>(),
            ["m1", "s1", "e3"]
        );

        let c = ctx("jellyfin", "http://jf:8096/");
        let film = map_release(&c, &out[0]).unwrap();
        assert_eq!(film.kind, "movie");
        assert_eq!(film.rating.as_deref(), Some("7.2"));
        assert_eq!(film.producer.as_deref(), Some("Studio"));
        assert_eq!(
            film.href,
            "http://jf:8096/web/index.html#!/details?id=m1&serverId=s"
        );
        assert!(
            film.backdrop
                .unwrap()
                .contains("/Items/m1/Images/Backdrop/0")
        );
        let ep = map_release(&c, &out[2]).unwrap();
        assert_eq!(ep.title, "Other");
        assert_eq!(ep.subtitle.as_deref(), Some("S02E05 – Solo"));
        assert!(ep.backdrop.unwrap().contains("/Items/s2/"));
    }

    #[test]
    fn counts() {
        let s = counts_stats(
            &json!({ "MovieCount": 1200, "SeriesCount": 3 }),
            &json!([{ "NowPlayingItem": {} }, {}]),
            DEVICE_ID,
        );
        assert_eq!(s[0].value, "1");
        assert_eq!(s[1].value, "1,200");
    }
}
