//! Radarr: calendar (one event per release type), missing movies, queue, version and
//! library stats. Ported from Homarr's media-organizer/radarr/radarr-integration.ts.
//!
//! Also holds helpers the other *arr ports share (Lidarr, Readarr, Sportarr, Bindery).

use serde_json::Value;

use super::util::{bytes, date, expect_array, get_with_key, num, opt_text, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "radarr",
        AdapterAuth::Static(HttpAuth::Header {
            name: "X-Api-Key",
            prefix: "",
            secret: "apiKey",
        }),
    );
    r.test.insert("radarr", |c| Box::pin(arr_test(c)));
    r.version.insert("radarr", |c| {
        Box::pin(arr_version(c, "/api/v3/system/status"))
    });
    r.calendar.insert("radarr", |c, q| Box::pin(calendar(c, q)));
    r.organizer_missing
        .insert("radarr", |c, n| Box::pin(missing(c, n)));
    r.organizer_queue
        .insert("radarr", |c, n| Box::pin(queue(c, n)));
    r.stats.insert("radarr", |c| Box::pin(stats(c)));
}

// --- shared by the *arr ports ----------------------------------------------------------------

/// Homarr's `mediaOrganizerPriorities`: best cover types first.
const PRIORITIES: &[&str] = &[
    "cover",
    "poster",
    "banner",
    "disc",
    "logo",
    "fanart",
    "screenshot",
    "clearlogo",
    "headshot",
    "unknown",
];

/// The best image by cover type, in Homarr's order (types it doesn't know come last).
pub fn best_image(images: &Value) -> Option<&Value> {
    images.as_array()?.iter().min_by_key(|i| {
        let kind = i["coverType"].as_str().unwrap_or("");
        PRIORITIES
            .iter()
            .position(|p| *p == kind)
            .unwrap_or(PRIORITIES.len())
    })
}

/// The test Homarr runs for the *arrs: an authenticated GET of `/api` that answers JSON.
pub async fn arr_test(c: Ctx) -> R<()> {
    get_with_key(&c, "/api", &[]).await.map(|_| ())
}

/// The version from a Servarr-style `/api/vN/system/status`.
pub async fn arr_version(c: Ctx, path: &'static str) -> R<ServiceVersion> {
    let v = get_with_key(&c, path, &[]).await?;
    opt_text(&v["version"])
        .map(|version| ServiceVersion { version })
        .ok_or_else(|| Error::Parse("no version".into()))
}

pub fn cdn_logo(name: &str) -> Option<String> {
    Some(format!(
        "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/svg/{name}.svg"
    ))
}

pub fn imdb_link(imdb: &Value) -> Option<CalendarLink> {
    let id = imdb.as_str().filter(|s| !s.is_empty())?;
    Some(CalendarLink {
        name: "IMDb".into(),
        href: format!("https://www.imdb.com/title/{id}/"),
        color: Some("#f5c518".into()),
        logo: cdn_logo("imdb"),
    })
}

fn poster(v: &Value) -> Option<String> {
    super::sonarr::poster(v)
}

// --- Radarr ----------------------------------------------------------------------------------

const RELEASE_TYPES: &[&str] = &["inCinemas", "digitalRelease", "physicalRelease"];

fn calendar_events(c: &Context, movies: &[Value]) -> Vec<CalendarEvent> {
    movies
        .iter()
        .flat_map(|m| {
            let image = best_image(&m["images"]).and_then(|i| opt_text(&i["remoteUrl"]));
            let mut links = vec![CalendarLink {
                name: "Radarr".into(),
                href: c.external_url(&format!("/movie/{}", text(&m["titleSlug"]))),
                color: None,
                logo: cdn_logo("radarr"),
            }];
            links.extend(imdb_link(&m["imdbId"]));
            RELEASE_TYPES.iter().filter_map(move |t| {
                Some(CalendarEvent {
                    title: text(&m["title"]),
                    sub_title: opt_text(&m["originalTitle"]),
                    description: opt_text(&m["overview"]),
                    start_date: date(&m[*t])?,
                    image: image.clone().map(|src| CalendarImage { src, badge: None }),
                    release_type: Some((*t).into()),
                    indicator_color: "yellow".into(),
                    links: links.clone(),
                    ..Default::default()
                })
            })
        })
        .collect()
}

async fn calendar(c: Ctx, q: CalendarQuery) -> R<Vec<CalendarEvent>> {
    let v = get_with_key(
        &c,
        "/api/v3/calendar",
        &[
            ("start", q.start.to_rfc3339()),
            ("end", q.end.to_rfc3339()),
            ("unmonitored", q.include_unmonitored.to_string()),
        ],
    )
    .await?;
    Ok(calendar_events(&c, &expect_array(v, "movies")?))
}

fn missing_items(c: &Context, v: &Value) -> MediaList<MissingMediaItem> {
    let items = v["records"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| MissingMediaItem {
            id: num(&m["id"]) as i64,
            title: text(&m["title"]),
            kind: "movie".into(),
            year: m["year"].as_i64().map(|y| y as i32),
            image_url: poster(m),
            link: c.external_url(&format!("/movie/{}", text(&m["titleSlug"]))),
            ..Default::default()
        })
        .collect();
    MediaList {
        items,
        total_count: num(&v["totalRecords"]) as u64,
    }
}

async fn missing(c: Ctx, page_size: usize) -> R<MediaList<MissingMediaItem>> {
    let v = get_with_key(
        &c,
        "/api/v3/wanted/missing",
        &[
            ("page", "1".into()),
            ("pageSize", page_size.to_string()),
            ("sortKey", "title".into()),
            ("sortDirection", "ascending".into()),
        ],
    )
    .await?;
    Ok(missing_items(&c, &v))
}

fn queue_items(c: &Context, v: &Value) -> MediaList<QueuedMediaItem> {
    let items = v["records"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|q| {
            let (size, left) = (num(&q["size"]), num(&q["sizeleft"]));
            let movie = &q["movie"];
            QueuedMediaItem {
                id: num(&q["id"]) as i64,
                title: opt_text(&movie["title"]).unwrap_or_else(|| text(&q["title"])),
                kind: "movie".into(),
                status: text(&q["status"]),
                time_left: opt_text(&q["timeleft"]),
                percent_complete: if size > 0.0 {
                    ((size - left) / size * 100.0).round()
                } else {
                    0.0
                },
                year: movie["year"].as_i64().map(|y| y as i32),
                image_url: poster(movie),
                link: match movie["titleSlug"].as_str() {
                    Some(slug) => c.external_url(&format!("/movie/{slug}")),
                    None => c.external_url("/activity/queue"),
                },
                ..Default::default()
            }
        })
        .collect();
    MediaList {
        items,
        total_count: num(&v["totalRecords"]) as u64,
    }
}

async fn queue(c: Ctx, page_size: usize) -> R<MediaList<QueuedMediaItem>> {
    let v = get_with_key(
        &c,
        "/api/v3/queue",
        &[
            ("page", "1".into()),
            ("pageSize", page_size.to_string()),
            ("includeMovie", "true".into()),
        ],
    )
    .await?;
    Ok(queue_items(&c, &v))
}

fn library_stats(movies: &[Value], missing: f64, queued: f64) -> Vec<Stat> {
    let monitored = movies.iter().filter(|m| m["monitored"] == true).count();
    let downloaded = movies.iter().filter(|m| m["hasFile"] == true).count();
    let size: f64 = movies.iter().map(|m| num(&m["sizeOnDisk"])).sum();
    vec![
        stat("Movies", thousands(movies.len() as f64)),
        stat("Monitored", thousands(monitored as f64)),
        stat("Downloaded movies", thousands(downloaded as f64)),
        stat("Storage", bytes(size)),
        stat("Missing", thousands(missing)),
        stat("Queued", thousands(queued)),
    ]
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let one = [("page", "1".to_string()), ("pageSize", "1".to_string())];
    let (movies, missing, queue) = tokio::try_join!(
        get_with_key(&c, "/api/v3/movie", &[]),
        get_with_key(&c, "/api/v3/wanted/missing", &one),
        get_with_key(&c, "/api/v3/queue", &one),
    )?;
    Ok(library_stats(
        &expect_array(movies, "movies")?,
        num(&missing["totalRecords"]),
        num(&queue["totalRecords"]),
    ))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    pub fn ctx(kind: &str) -> Context {
        Context {
            integ: Integration {
                id: "i".into(),
                name: "n".into(),
                kind: kind.into(),
                url: "http://arr:7878".into(),
                external_url: "https://arr.example".into(),
                secrets: HashMap::new(),
            },
            client: reqwest::Client::new(),
        }
    }

    #[test]
    fn calendar_has_one_event_per_release_type() {
        let movies = vec![json!({
            "title": "Dune", "originalTitle": "Dune: Part Two", "overview": "Sand.",
            "inCinemas": "2026-03-01T00:00:00Z", "digitalRelease": "2026-04-15T00:00:00Z",
            "titleSlug": "dune-693134", "imdbId": "tt15239678",
            "images": [
                { "coverType": "fanart", "remoteUrl": "https://img/fanart.jpg" },
                { "coverType": "poster", "remoteUrl": "https://img/poster.jpg" }
            ]
        })];
        let events = calendar_events(&ctx("radarr"), &movies);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].release_type.as_deref(), Some("inCinemas"));
        assert_eq!(events[1].release_type.as_deref(), Some("digitalRelease"));
        assert_eq!(events[0].sub_title.as_deref(), Some("Dune: Part Two"));
        assert_eq!(
            events[0].image.as_ref().unwrap().src,
            "https://img/poster.jpg"
        );
        assert_eq!(events[0].indicator_color, "yellow");
        assert_eq!(
            events[0].links[0].href,
            "https://arr.example/movie/dune-693134"
        );
        assert_eq!(
            events[0].links[1].href,
            "https://www.imdb.com/title/tt15239678/"
        );
    }

    #[test]
    fn maps_missing_and_queue() {
        let c = ctx("radarr");
        let m = missing_items(
            &c,
            &json!({ "totalRecords": 7, "records": [
                { "id": 3, "title": "Alien", "year": 1979, "titleSlug": "alien-348",
                  "images": [{ "coverType": "poster", "remoteUrl": "https://img/a.jpg" }] }
            ]}),
        );
        assert_eq!(m.total_count, 7);
        assert_eq!(m.items[0].kind, "movie");
        assert_eq!(m.items[0].year, Some(1979));
        assert_eq!(m.items[0].image_url.as_deref(), Some("https://img/a.jpg"));
        assert_eq!(m.items[0].link, "https://arr.example/movie/alien-348");

        let q = queue_items(
            &c,
            &json!({ "totalRecords": 2, "records": [
                { "id": 1, "title": "Alien.1979.mkv", "status": "downloading", "timeleft": "00:10:00", "size": 200, "sizeleft": 50,
                  "movie": { "title": "Alien", "year": 1979, "titleSlug": "alien-348", "images": [] } },
                { "id": 2, "title": "Unknown.mkv", "status": "queued" }
            ]}),
        );
        assert_eq!(q.items[0].title, "Alien");
        assert_eq!(q.items[0].percent_complete, 75.0);
        assert_eq!(q.items[1].title, "Unknown.mkv");
        assert_eq!(q.items[1].link, "https://arr.example/activity/queue");
    }

    #[test]
    fn library() {
        let movies = vec![
            json!({ "monitored": true, "hasFile": true, "sizeOnDisk": 1024 }),
            json!({ "monitored": false, "hasFile": false, "sizeOnDisk": 0 }),
        ];
        let s = library_stats(&movies, 3.0, 1.0);
        let v: Vec<_> = s.iter().map(|s| s.value.as_str()).collect();
        assert_eq!(v, ["2", "1", "1", "1.0 KB", "3", "1"]);
    }

    #[test]
    fn image_priority() {
        let imgs = json!([{ "coverType": "screenshot" }, { "coverType": "weird" }, { "coverType": "cover" }]);
        assert_eq!(best_image(&imgs).unwrap()["coverType"], "cover");
    }
}
