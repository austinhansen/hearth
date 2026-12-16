//! Overseerr: media requests, request stats and top users, approve/decline, search and new
//! requests. Ported from Homarr's overseerr/overseerr-integration.ts.
//!
//! Jellyseerr and Seerr speak the same API (see `register_kind`); Jellyseerr only differs in
//! what availability codes 6 and 7 mean.

use futures::future::join_all;
use serde_json::{Value, json};

use super::util::{date, num, opt_text, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    register_kind(r, "overseerr");
}

/// Register the Overseerr API for a kind (Overseerr, Jellyseerr, Seerr).
pub fn register_kind(r: &mut Registry, kind: &'static str) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        kind,
        AdapterAuth::Static(HttpAuth::Header {
            name: "X-Api-Key",
            prefix: "",
            secret: "apiKey",
        }),
    );
    r.test.insert(kind, |c| Box::pin(test(c)));
    r.media_requests.insert(kind, |c| Box::pin(requests(c)));
    r.media_request_stats
        .insert(kind, |c| Box::pin(request_stats(c)));
    r.media_request_action
        .insert(kind, |c, a| Box::pin(action(c, a)));
    r.media_search.insert(kind, |c, q| Box::pin(search(c, q)));
    r.stats.insert(kind, |c| Box::pin(stats(c)));
}

async fn get(c: &Ctx, path: &str, query: &[(&str, &str)]) -> R<Value> {
    c.json(
        c.get(path)
            .header("X-Api-Key", c.secret("apiKey")?)
            .query(query),
    )
    .await
}

async fn test(c: Ctx) -> R<()> {
    let v = get(&c, "/api/v1/auth/me", &[]).await?;
    if v["id"].is_number() {
        Ok(())
    } else {
        Err(Error::Parse("no user id from /auth/me".into()))
    }
}

// --- mapping -----------------------------------------------------------------------------------

/// Upstream request status codes (1 pending … 5 completed).
pub fn request_status(code: i64) -> &'static str {
    match code {
        1 => "pending",
        2 => "approved",
        3 => "declined",
        5 => "completed",
        _ => "failed",
    }
}

/// Upstream availability codes, with "in progress" when something is downloading.
pub fn availability(code: i64, in_progress: bool, jellyseerr: bool) -> &'static str {
    match code {
        6 if jellyseerr => "blacklisted",
        7 if jellyseerr => "deleted",
        5 => {
            if in_progress {
                "processing"
            } else {
                "available"
            }
        }
        4 => {
            if in_progress {
                "processing"
            } else {
                "partiallyAvailable"
            }
        }
        3 => {
            if in_progress {
                "processing"
            } else {
                "requested"
            }
        }
        2 => "pending",
        6 => "deleted",
        _ => {
            if in_progress {
                "processing"
            } else {
                "unknown"
            }
        }
    }
}

fn avatar(c: &Ctx, avatar: &str) -> String {
    if avatar.starts_with("http://") || avatar.starts_with("https://") {
        avatar.to_string()
    } else {
        c.external_url(&format!("/{}", avatar.trim_start_matches('/')))
    }
}

/// What a request's details lookup gives: name, backdrop, poster, air date.
struct Info {
    name: String,
    backdrop: String,
    poster: String,
    air_date: Option<chrono::DateTime<chrono::Utc>>,
}

fn info(kind: &str, v: &Value) -> Info {
    let (name, air) = if kind == "tv" {
        (&v["name"], &v["firstAirDate"])
    } else {
        (&v["title"], &v["releaseDate"])
    };
    let (b, p) = (opt_text(&v["backdropPath"]), opt_text(&v["posterPath"]));
    Info {
        name: text(name),
        backdrop: b.clone().or(p.clone()).unwrap_or_default(),
        poster: p.or(b).unwrap_or_default(),
        air_date: date(air),
    }
}

fn map_request(c: &Ctx, r: &Value, info: &Info) -> MediaRequest {
    let kind = text(&r["type"]);
    let tmdb = num(&r["media"]["tmdbId"]) as i64;
    let in_progress = r["media"]["downloadStatus"]
        .as_array()
        .is_some_and(|a| !a.is_empty());
    let by = &r["requestedBy"];
    MediaRequest {
        id: num(&r["id"]) as i64,
        name: info.name.clone(),
        status: request_status(num(&r["status"]) as i64).into(),
        availability: availability(
            num(&r["media"]["status"]) as i64,
            in_progress,
            c.kind() == "jellyseerr",
        )
        .into(),
        backdrop_image_url: format!(
            "https://image.tmdb.org/t/p/w780/{}",
            info.backdrop.trim_start_matches('/')
        ),
        poster_image_path: format!(
            "https://image.tmdb.org/t/p/w154/{}",
            info.poster.trim_start_matches('/')
        ),
        href: c.external_url(&format!("/{kind}/{tmdb}")),
        kind,
        created_at: date(&r["createdAt"]),
        air_date: info.air_date,
        requested_by: by.is_object().then(|| {
            let id = num(&by["id"]) as i64;
            RequestUser {
                id,
                display_name: text(&by["displayName"]),
                avatar: avatar(c, by["avatar"].as_str().unwrap_or("")),
                request_count: 0,
                link: c.external_url(&format!("/users/{id}")),
            }
        }),
    }
}

/// Pending requests first, then the latest others, without listing a pending one twice.
fn combine(pending: Vec<Value>, all: Vec<Value>) -> Vec<Value> {
    if pending.is_empty() {
        return all;
    }
    let mut out = pending;
    out.extend(all.into_iter().filter(|r| num(&r["status"]) as i64 != 1));
    out
}

/// The `results` of `/api/v1/request`. An answer without them is an error, not an empty list,
/// so the widget shows what went wrong instead of "no requests".
fn request_results(v: &Value) -> R<Vec<Value>> {
    v["results"]
        .as_array()
        .cloned()
        .ok_or_else(|| Error::Parse("no request results".into()))
}

async fn requests(c: Ctx) -> R<Vec<MediaRequest>> {
    let (pending, all) = tokio::try_join!(
        get(
            &c,
            "/api/v1/request",
            &[("take", "20"), ("filter", "pending")]
        ),
        get(
            &c,
            "/api/v1/request",
            &[("take", "20"), ("sort", "modified")]
        ),
    )?;
    let requests = combine(request_results(&pending)?, request_results(&all)?);
    if requests.is_empty() {
        return Ok(Vec::new());
    }
    // Several requests can be for the same title; look each title up once.
    let mut titles: Vec<(String, i64)> = Vec::new();
    for r in &requests {
        let key = (text(&r["type"]), num(&r["media"]["tmdbId"]) as i64);
        if !titles.contains(&key) {
            titles.push(key);
        }
    }
    let paths: Vec<String> = titles
        .iter()
        .map(|(k, id)| format!("/api/v1/{k}/{id}"))
        .collect();
    let looked_up = join_all(paths.iter().map(|p| get(&c, p, &[]))).await;
    let infos: Vec<((String, i64), Info)> = titles
        .into_iter()
        .zip(looked_up)
        .filter_map(|(key, v)| Some((key.clone(), info(&key.0, &v.ok()?))))
        .collect();
    let out: Vec<MediaRequest> = requests
        .iter()
        .filter_map(|r| {
            let key = (text(&r["type"]), num(&r["media"]["tmdbId"]) as i64);
            let (_, i) = infos.iter().find(|(k, _)| *k == key)?;
            Some(map_request(&c, r, i))
        })
        .collect();
    if out.is_empty() {
        return Err(Error::Other(
            "Couldn't look up any of the requested titles.".into(),
        ));
    }
    Ok(out)
}

fn map_stats(v: &Value) -> RequestStats {
    let n = |k: &str| num(&v[k]) as u64;
    RequestStats {
        total: n("total"),
        movie: n("movie"),
        tv: n("tv"),
        pending: n("pending"),
        approved: n("approved"),
        declined: n("declined"),
        processing: n("processing"),
        available: n("available"),
    }
}

fn map_users(c: &Ctx, v: &Value) -> Vec<RequestUser> {
    v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|u| {
            let id = num(&u["id"]) as i64;
            RequestUser {
                id,
                display_name: text(&u["displayName"]),
                avatar: avatar(c, u["avatar"].as_str().unwrap_or("")),
                request_count: num(&u["requestCount"]) as u64,
                link: c.external_url(&format!("/users/{id}")),
            }
        })
        .collect()
}

async fn request_stats(c: Ctx) -> R<MediaRequestStats> {
    let (count, users) = tokio::try_join!(
        get(&c, "/api/v1/request/count", &[]),
        get(&c, "/api/v1/user", &[("take", "10"), ("sort", "requests")]),
    )?;
    Ok(MediaRequestStats {
        stats: map_stats(&count),
        users: map_users(&c, &users),
    })
}

/// A new request. A show requested without naming seasons asks for all of them ("all"), as
/// Overseerr won't take a show request with no seasons.
fn request_body(media_type: &str, id: i64, seasons: Option<Vec<u32>>) -> Value {
    let seasons = match seasons {
        Some(s) if !s.is_empty() => json!(s),
        _ if media_type == "tv" => json!("all"),
        _ => Value::Null,
    };
    let mut body = json!({ "mediaType": media_type, "mediaId": id });
    if !seasons.is_null() {
        body["seasons"] = seasons;
    }
    body
}

async fn action(c: Ctx, a: MediaRequestAction) -> R<()> {
    let key = c.secret("apiKey")?.to_string();
    match a {
        MediaRequestAction::Approve { id } => {
            c.ok(c
                .post(&format!("/api/v1/request/{id}/approve"))
                .header("X-Api-Key", key))
                .await
        }
        MediaRequestAction::Decline { id } => {
            c.ok(c
                .post(&format!("/api/v1/request/{id}/decline"))
                .header("X-Api-Key", key))
                .await
        }
        MediaRequestAction::Request {
            media_type,
            id,
            seasons,
        } => {
            let body = request_body(&media_type, id, seasons);
            let res = c
                .post("/api/v1/request")
                .header("X-Api-Key", key)
                .json(&body)
                .send()
                .await?;
            match res.status().as_u16() {
                201 => Ok(()),
                401 | 403 => Err(Error::Unauthorized),
                s => Err(Error::Other(format!(
                    "The request wasn't created (the service answered {s}). It may already be requested."
                ))),
            }
        }
    }
}

fn map_search(c: &Ctx, v: &Value) -> Vec<SearchResult> {
    v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let kind = r["mediaType"].as_str()?;
            let id = r["id"].as_i64()?;
            let (name, image, year) = match kind {
                "movie" => (&r["title"], &r["posterPath"], &r["releaseDate"]),
                "tv" => (&r["name"], &r["posterPath"], &r["firstAirDate"]),
                "person" => (&r["name"], &r["profilePath"], &Value::Null),
                _ => return None,
            };
            Some(SearchResult {
                id,
                name: text(name),
                media_type: kind.into(),
                image: opt_text(image)
                    .map(|p| format!("https://image.tmdb.org/t/p/w600_and_h900_bestv2{p}")),
                overview: opt_text(&r["overview"]),
                year: year.as_str().and_then(|d| d.get(..4)).map(str::to_string),
                href: Some(c.external_url(&format!("/{kind}/{id}"))),
            })
        })
        .collect()
}

async fn search(c: Ctx, query: String) -> R<Vec<SearchResult>> {
    let v = get(&c, "/api/v1/search", &[("query", query.as_str())]).await?;
    Ok(map_search(&c, &v))
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let s = map_stats(&get(&c, "/api/v1/request/count", &[]).await?);
    Ok(vec![
        stat("Pending", thousands(s.pending as f64)),
        stat("Processing", thousands(s.processing as f64)),
        stat("Available", thousands(s.available as f64)),
        stat("Requests", thousands(s.total as f64)),
    ])
}

#[cfg(test)]
mod tests {
    use super::super::jellyfin::tests::ctx;
    use super::*;

    fn request(id: i64, status: i64, media_status: i64) -> Value {
        json!({
            "id": id, "status": status, "createdAt": "2024-05-01T10:00:00.000Z", "type": "movie",
            "media": { "status": media_status, "tmdbId": 603, "downloadStatus": [] },
            "requestedBy": { "id": 7, "displayName": "Alice", "avatar": "/avatarproxy/abc" }
        })
    }

    #[test]
    fn maps_requests() {
        let c = ctx("overseerr", "http://seerr:5055");
        let i = info(
            "movie",
            &json!({ "title": "The Matrix", "posterPath": "/p.jpg", "releaseDate": "1999-03-31" }),
        );
        let r = map_request(&c, &request(3, 1, 3), &i);
        assert_eq!(r.name, "The Matrix");
        assert_eq!(r.status, "pending");
        assert_eq!(r.availability, "requested");
        assert_eq!(
            r.backdrop_image_url,
            "https://image.tmdb.org/t/p/w780/p.jpg"
        );
        assert_eq!(r.href, "http://seerr:5055/movie/603");
        let by = r.requested_by.unwrap();
        assert_eq!(by.avatar, "http://seerr:5055/avatarproxy/abc");
        assert_eq!(by.link, "http://seerr:5055/users/7");
        assert!(r.created_at.is_some() && r.air_date.is_some());
    }

    #[test]
    fn availability_differs_for_jellyseerr() {
        assert_eq!(availability(6, false, false), "deleted");
        assert_eq!(availability(6, false, true), "blacklisted");
        assert_eq!(availability(7, false, true), "deleted");
        assert_eq!(availability(5, true, false), "processing");
        assert_eq!(availability(4, false, false), "partiallyAvailable");
        assert_eq!(availability(1, false, false), "unknown");
        let c = ctx("jellyseerr", "http://j");
        let i = info(
            "tv",
            &json!({ "name": "Show", "firstAirDate": "2020-01-01" }),
        );
        assert_eq!(
            map_request(&c, &request(1, 2, 6), &i).availability,
            "blacklisted"
        );
    }

    #[test]
    fn request_bodies() {
        assert_eq!(
            request_body("movie", 5, None),
            json!({ "mediaType": "movie", "mediaId": 5 })
        );
        assert_eq!(request_body("tv", 5, None)["seasons"], "all");
        assert_eq!(
            request_body("tv", 5, Some(vec![1, 2]))["seasons"],
            json!([1, 2])
        );
    }

    #[test]
    fn pending_first_without_duplicates() {
        let out = combine(
            vec![request(1, 1, 2)],
            vec![request(1, 1, 2), request(2, 5, 5)],
        );
        assert_eq!(
            out.iter()
                .map(|r| r["id"].as_i64().unwrap())
                .collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(combine(vec![], vec![request(4, 2, 3)]).len(), 1);
    }

    #[test]
    fn maps_search_and_stats() {
        let c = ctx("seerr", "http://s");
        let v = json!({ "results": [
            { "id": 1, "mediaType": "movie", "title": "Film", "posterPath": "/a.jpg", "overview": "x", "releaseDate": "2001-02-03" },
            { "id": 2, "mediaType": "tv", "name": "Show", "posterPath": null, "overview": "" },
            { "id": 3, "mediaType": "person", "name": "Actor", "profilePath": "/b.jpg" }
        ]});
        let r = map_search(&c, &v);
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].year.as_deref(), Some("2001"));
        assert_eq!(
            r[0].image.as_deref(),
            Some("https://image.tmdb.org/t/p/w600_and_h900_bestv2/a.jpg")
        );
        assert_eq!(r[1].image, None);
        assert_eq!(r[2].href.as_deref(), Some("http://s/person/3"));

        let s = map_stats(
            &json!({ "total": 10, "movie": 6, "tv": 4, "pending": 1, "approved": 2, "declined": 0, "processing": 3, "available": 4 }),
        );
        assert_eq!((s.total, s.tv, s.available), (10, 4, 4));
        let u = map_users(
            &c,
            &json!({ "results": [{ "id": 1, "displayName": "A", "avatar": "https://gravatar/x", "requestCount": 5 }] }),
        );
        assert_eq!(u[0].request_count, 5);
        assert_eq!(u[0].avatar, "https://gravatar/x");
    }

    #[test]
    fn request_list_needs_results() {
        assert_eq!(request_results(&json!({ "results": [] })).unwrap().len(), 0);
        assert_eq!(
            request_results(&json!({ "results": [{ "id": 1 }] }))
                .unwrap()
                .len(),
            1
        );
        // A refusal body such as `{ "message": "Unauthorized" }` is not "no requests".
        assert!(matches!(
            request_results(&json!({ "message": "Unauthorized" })),
            Err(Error::Parse(_))
        ));
    }
}
