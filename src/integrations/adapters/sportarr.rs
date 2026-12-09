//! Sportarr: sports events through its Sonarr v3 compatible API (leagues are series, events
//! are episodes; standalone events have no series). Ported from Homarr's
//! media-organizer/sportarr/sportarr-integration.ts, which extends the Sonarr integration
//! with Sportarr's link names, web paths and calendar badge.

use serde_json::Value;

use super::radarr::{arr_test, arr_version, imdb_link};
use super::sonarr::{best_image, poster};
use super::util::{bytes, date, expect_array, get_with_key, num, opt_text, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "sportarr",
        AdapterAuth::Static(HttpAuth::Header {
            name: "X-Api-Key",
            prefix: "",
            secret: "apiKey",
        }),
    );
    r.test.insert("sportarr", |c| Box::pin(arr_test(c)));
    r.version.insert("sportarr", |c| {
        Box::pin(arr_version(c, "/api/v3/system/status"))
    });
    r.calendar
        .insert("sportarr", |c, q| Box::pin(calendar(c, q)));
    r.organizer_missing
        .insert("sportarr", |c, n| Box::pin(missing(c, n)));
    r.organizer_queue
        .insert("sportarr", |c, n| Box::pin(queue(c, n)));
    r.stats.insert("sportarr", |c| Box::pin(stats(c)));
}

/// Sportarr shows a league at /leagues/{id}; it has no slug route.
fn league_path(series: &Value) -> String {
    match series["id"].as_i64() {
        Some(id) => format!("/leagues/{id}"),
        None => "/leagues".into(),
    }
}

/// A link to the league, or to `fallback` for events without one.
fn link(c: &Context, series: &Value, fallback: &str) -> String {
    if series["titleSlug"].is_string() {
        c.external_url(&league_path(series))
    } else {
        c.external_url(fallback)
    }
}

fn calendar_events(c: &Context, events: &[Value]) -> Vec<CalendarEvent> {
    events
        .iter()
        .filter_map(|e| {
            let series = &e["series"];
            let mut images: Vec<&Value> = e["images"]
                .as_array()
                .map(|a| a.iter().collect())
                .unwrap_or_default();
            images.extend(series["images"].as_array().into_iter().flatten());
            let mut links = vec![CalendarLink {
                name: "Sportarr".into(),
                href: if series.is_object() {
                    c.external_url(&league_path(series))
                } else {
                    c.external_url("/calendar")
                },
                color: None,
                logo: None,
            }];
            links.extend(imdb_link(&series["imdbId"]));
            Some(CalendarEvent {
                title: text(&e["title"]),
                sub_title: opt_text(&series["title"]),
                description: opt_text(&series["overview"]),
                start_date: date(&e["airDateUtc"])?,
                // Seasons are years ("S2026/E43" overflows the badge), so only the event number.
                image: best_image(&images).map(|src| CalendarImage {
                    src,
                    badge: Some(CalendarImageBadge {
                        content: format!("E{}", num(&e["episodeNumber"])),
                        color: "red".into(),
                    }),
                }),
                indicator_color: "blue".into(),
                links,
                ..Default::default()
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
            ("includeSeries", "true".into()),
            ("includeEpisodeFile", "true".into()),
            ("includeEpisodeImages", "true".into()),
        ],
    )
    .await?;
    Ok(calendar_events(&c, &expect_array(v, "events")?))
}

fn missing_items(c: &Context, v: &Value) -> MediaList<MissingMediaItem> {
    let items = v["records"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| {
            let s = &e["series"];
            MissingMediaItem {
                id: num(&e["id"]) as i64,
                title: text(&e["title"]),
                kind: "episode".into(),
                year: s["year"].as_i64().map(|y| y as i32),
                season_number: e["seasonNumber"].as_i64().map(|n| n as i32),
                episode_number: e["episodeNumber"].as_i64().map(|n| n as i32),
                series_title: opt_text(&s["title"]),
                image_url: poster(s),
                link: link(c, s, "/activity"),
            }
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
            ("sortKey", "airDateUtc".into()),
            ("sortDirection", "ascending".into()),
            ("includeSeries", "true".into()),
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
            let s = &q["series"];
            QueuedMediaItem {
                id: num(&q["id"]) as i64,
                title: opt_text(&q["episode"]["title"]).unwrap_or_else(|| text(&q["title"])),
                kind: "episode".into(),
                status: text(&q["status"]),
                time_left: opt_text(&q["timeleft"]),
                percent_complete: if size > 0.0 {
                    ((size - left) / size * 100.0).round()
                } else {
                    0.0
                },
                season_number: q["episode"]["seasonNumber"].as_i64().map(|n| n as i32),
                episode_number: q["episode"]["episodeNumber"].as_i64().map(|n| n as i32),
                series_title: opt_text(&s["title"]),
                image_url: poster(s),
                link: link(c, s, "/activity"),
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
            ("includeSeries", "true".into()),
            ("includeEpisode", "true".into()),
        ],
    )
    .await?;
    Ok(queue_items(&c, &v))
}

fn library_stats(leagues: &[Value], missing: f64, queued: f64) -> Vec<Stat> {
    let st = |l: &Value, k: &str| num(&l["statistics"][k]);
    let monitored = leagues.iter().filter(|l| l["monitored"] == true).count();
    vec![
        stat("Leagues", thousands(leagues.len() as f64)),
        stat("Monitored", thousands(monitored as f64)),
        stat(
            "Downloaded events",
            thousands(leagues.iter().map(|l| st(l, "episodeFileCount")).sum()),
        ),
        stat(
            "Storage",
            bytes(leagues.iter().map(|l| st(l, "sizeOnDisk")).sum()),
        ),
        stat("Missing", thousands(missing)),
        stat("Queued", thousands(queued)),
        stat(
            "Events",
            thousands(leagues.iter().map(|l| st(l, "totalEpisodeCount")).sum()),
        ),
    ]
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let one = [("page", "1".to_string()), ("pageSize", "1".to_string())];
    let (series, missing, queue) = tokio::try_join!(
        get_with_key(&c, "/api/v3/series", &[]),
        get_with_key(&c, "/api/v3/wanted/missing", &one),
        get_with_key(&c, "/api/v3/queue", &one),
    )?;
    Ok(library_stats(
        &expect_array(series, "leagues")?,
        num(&missing["totalRecords"]),
        num(&queue["totalRecords"]),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ctx() -> Context {
        super::super::radarr::tests::ctx("sportarr")
    }

    #[test]
    fn calendar_with_and_without_league() {
        let events = vec![
            json!({ "title": "Round 1", "airDateUtc": "2026-03-01T12:00:00Z", "seasonNumber": 2026, "episodeNumber": 43,
                    "images": [], "series": { "id": 5, "title": "F1", "titleSlug": "f1",
                    "images": [{ "coverType": "poster", "remoteUrl": "https://img/f1.jpg" }] } }),
            json!({ "title": "Fight night", "airDateUtc": "2026-03-02T20:00:00Z", "seasonNumber": 0, "episodeNumber": 1,
                    "images": [], "series": null }),
        ];
        let e = calendar_events(&ctx(), &events);
        assert_eq!(e.len(), 2);
        assert_eq!(
            e[0].image.as_ref().unwrap().badge.as_ref().unwrap().content,
            "E43"
        );
        assert_eq!(e[0].links[0].name, "Sportarr");
        assert_eq!(e[0].links[0].href, "https://arr.example/leagues/5");
        assert_eq!(e[1].links[0].href, "https://arr.example/calendar");
        assert!(e[1].sub_title.is_none());
    }

    #[test]
    fn missing_and_queue_links() {
        let m = missing_items(
            &ctx(),
            &json!({ "totalRecords": 2, "records": [
                { "id": 1, "title": "A", "seasonNumber": 2026, "episodeNumber": 1, "series": { "id": 9, "title": "NBA", "titleSlug": "nba", "images": [] } },
                { "id": 2, "title": "B", "seasonNumber": 0, "episodeNumber": 2, "series": null }
            ]}),
        );
        assert_eq!(m.items[0].link, "https://arr.example/leagues/9");
        assert_eq!(m.items[1].link, "https://arr.example/activity");
        let q = queue_items(
            &ctx(),
            &json!({ "totalRecords": 1, "records": [{ "id": 1, "title": "x", "status": "queued", "size": 0 }] }),
        );
        assert_eq!(q.items[0].link, "https://arr.example/activity");
        assert_eq!(q.items[0].percent_complete, 0.0);
    }

    #[test]
    fn library() {
        let l = vec![
            json!({ "monitored": true, "statistics": { "totalEpisodeCount": 10, "episodeFileCount": 4, "sizeOnDisk": 2048 } }),
        ];
        let s = library_stats(&l, 6.0, 0.0);
        let v: Vec<_> = s.iter().map(|s| s.value.as_str()).collect();
        assert_eq!(v, ["1", "1", "4", "2.0 KB", "6", "0", "10"]);
    }
}
