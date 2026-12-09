//! Sonarr: calendar, missing episodes, queue, version and library stats.
//! Ported from Homarr's media-organizer/sonarr/sonarr-integration.ts.

use serde_json::Value;

use super::util::{bytes, expect_array, get_with_key, num, opt_text, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "sonarr",
        AdapterAuth::Static(HttpAuth::Header {
            name: "X-Api-Key",
            prefix: "",
            secret: "apiKey",
        }),
    );
    r.test.insert("sonarr", |c| Box::pin(test(c)));
    r.version.insert("sonarr", |c| Box::pin(version(c)));
    r.calendar.insert("sonarr", |c, q| Box::pin(calendar(c, q)));
    r.organizer_missing
        .insert("sonarr", |c, n| Box::pin(missing(c, n)));
    r.organizer_queue
        .insert("sonarr", |c, n| Box::pin(queue(c, n)));
    r.stats.insert("sonarr", |c| Box::pin(stats(c)));
}

/// Cover types in the order Homarr prefers them for calendar images.
const IMAGE_PRIORITY: &[&str] = &[
    "poster",
    "banner",
    "fanart",
    "screenshot",
    "headshot",
    "clearlogo",
];

pub fn best_image(images: &[&Value]) -> Option<String> {
    images
        .iter()
        .filter_map(|i| {
            let kind = i["coverType"].as_str()?;
            Some((IMAGE_PRIORITY.iter().position(|p| *p == kind)?, i))
        })
        .min_by_key(|(p, _)| *p)
        .and_then(|(_, i)| opt_text(&i["remoteUrl"]))
}

pub fn poster(series: &Value) -> Option<String> {
    series["images"]
        .as_array()?
        .iter()
        .find(|i| i["coverType"] == "poster")
        .and_then(|i| opt_text(&i["remoteUrl"]))
}

async fn test(c: Ctx) -> R<()> {
    get_with_key(&c, "/api/v3/system/status", &[])
        .await
        .map(|_| ())
}

async fn version(c: Ctx) -> R<ServiceVersion> {
    let v = get_with_key(&c, "/api/v3/system/status", &[]).await?;
    Ok(ServiceVersion {
        version: text(&v["version"]),
    })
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
    Ok(expect_array(v, "episodes")?
        .iter()
        .filter_map(|e| {
            let series = &e["series"];
            let mut images: Vec<&Value> = e["images"]
                .as_array()
                .map(|a| a.iter().collect())
                .unwrap_or_default();
            images.extend(series["images"].as_array().into_iter().flatten());
            let mut links = vec![CalendarLink {
                name: "Sonarr".into(),
                href: match series["titleSlug"].as_str() {
                    Some(slug) => c.external_url(&format!("/series/{slug}")),
                    None => c.external_url("/calendar"),
                },
                color: None,
                logo: Some(
                    "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/svg/sonarr.svg".into(),
                ),
            }];
            if let Some(imdb) = series["imdbId"].as_str().filter(|s| !s.is_empty()) {
                links.push(CalendarLink {
                    name: "IMDb".into(),
                    href: format!("https://www.imdb.com/title/{imdb}/"),
                    color: Some("#f5c518".into()),
                    logo: Some(
                        "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/svg/imdb.svg"
                            .into(),
                    ),
                });
            }
            Some(CalendarEvent {
                title: text(&e["title"]),
                sub_title: opt_text(&series["title"]),
                description: opt_text(&series["overview"]),
                start_date: super::util::date(&e["airDateUtc"])?,
                image: best_image(&images).map(|src| CalendarImage {
                    src,
                    badge: Some(CalendarImageBadge {
                        content: format!(
                            "S{}/E{}",
                            num(&e["seasonNumber"]),
                            num(&e["episodeNumber"])
                        ),
                        color: "red".into(),
                    }),
                }),
                indicator_color: "blue".into(),
                links,
                ..Default::default()
            })
        })
        .collect())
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
                link: match s["titleSlug"].as_str() {
                    Some(slug) => c.external_url(&format!("/series/{slug}")),
                    None => c.external_url("/wanted/missing"),
                },
            }
        })
        .collect();
    Ok(MediaList {
        items,
        total_count: num(&v["totalRecords"]) as u64,
    })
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
                link: match s["titleSlug"].as_str() {
                    Some(slug) => c.external_url(&format!("/series/{slug}")),
                    None => c.external_url("/activity/queue"),
                },
                ..Default::default()
            }
        })
        .collect();
    Ok(MediaList {
        items,
        total_count: num(&v["totalRecords"]) as u64,
    })
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let one = [("pageSize", "1".to_string())];
    let (series, missing, queue) = tokio::try_join!(
        get_with_key(&c, "/api/v3/series", &[]),
        get_with_key(&c, "/api/v3/wanted/missing", &one),
        get_with_key(&c, "/api/v3/queue", &one),
    )?;
    let series = expect_array(series, "series")?;
    let size: f64 = series
        .iter()
        .map(|s| num(&s["statistics"]["sizeOnDisk"]))
        .sum();
    Ok(vec![
        stat("Wanted", thousands(num(&missing["totalRecords"]))),
        stat("Queued", thousands(num(&queue["totalRecords"]))),
        stat("Series", thousands(series.len() as f64)),
        stat("On disk", bytes(size)),
    ])
}
