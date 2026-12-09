//! Lidarr: album calendar, version and library stats.
//! Ported from Homarr's media-organizer/lidarr/lidarr-integration.ts.

use chrono::{Duration, Utc};
use serde_json::Value;

use super::radarr::{arr_test, arr_version, best_image, cdn_logo};
use super::util::{date, expect_array, get_with_key, opt_text, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "lidarr",
        AdapterAuth::Static(HttpAuth::Header {
            name: "X-Api-Key",
            prefix: "",
            secret: "apiKey",
        }),
    );
    r.test.insert("lidarr", |c| Box::pin(arr_test(c)));
    r.version.insert("lidarr", |c| {
        Box::pin(arr_version(c, "/api/v1/system/status"))
    });
    r.calendar.insert("lidarr", |c, q| Box::pin(calendar(c, q)));
    r.stats.insert("lidarr", |c| Box::pin(stats(c)));
}

/// Artist links Homarr shows on calendar entries, by Lidarr's link name.
fn external_link(name: &str) -> Option<(&'static str, &'static str, Option<String>)> {
    match name {
        "vgmdb" => Some(("VgmDB", "#f5c518", None)),
        "imdb" => Some(("IMDb", "#f5c518", cdn_logo("imdb"))),
        "last" => Some(("LastFM", "#cf222a", None)),
        _ => None,
    }
}

fn calendar_events(c: &Context, albums: &[Value]) -> Vec<CalendarEvent> {
    albums
        .iter()
        .filter_map(|a| {
            let artist = &a["artist"];
            let mut links = Vec::new();
            // titleSlug isn't always there; without it there's no Lidarr link, but the event stays.
            if let Some(slug) = artist["titleSlug"].as_str() {
                links.push(CalendarLink {
                    name: "Lidarr".into(),
                    href: c.external_url(&format!("/artist/{slug}")),
                    color: None,
                    logo: cdn_logo("lidarr"),
                });
            }
            for l in artist["links"].as_array().into_iter().flatten() {
                if let (Some((name, color, logo)), Some(url)) = (
                    external_link(l["name"].as_str().unwrap_or("")),
                    opt_text(&l["url"]),
                ) {
                    links.push(CalendarLink {
                        name: name.into(),
                        href: url,
                        color: Some(color.into()),
                        logo,
                    });
                }
            }
            Some(CalendarEvent {
                title: text(&a["title"]),
                sub_title: opt_text(&artist["artistName"]),
                description: opt_text(&a["overview"]),
                start_date: date(&a["releaseDate"])?,
                image: best_image(&a["images"])
                    .and_then(|i| opt_text(&i["remoteUrl"]))
                    .map(|src| CalendarImage { src, badge: None }),
                indicator_color: "cyan".into(),
                links,
                ..Default::default()
            })
        })
        .collect()
}

async fn events(c: &Ctx, q: &CalendarQuery) -> R<Vec<CalendarEvent>> {
    let v = get_with_key(
        c,
        "/api/v1/calendar",
        &[
            ("start", q.start.to_rfc3339()),
            ("end", q.end.to_rfc3339()),
            ("unmonitored", q.include_unmonitored.to_string()),
        ],
    )
    .await?;
    Ok(calendar_events(c, &expect_array(v, "albums")?))
}

async fn calendar(c: Ctx, q: CalendarQuery) -> R<Vec<CalendarEvent>> {
    events(&c, &q).await
}

/// Homarr's stats for Lidarr and Readarr: library size, monitored, and the coming week.
pub fn library_stats(label: &str, library: &[Value], upcoming: usize) -> Vec<Stat> {
    let monitored = library.iter().filter(|a| a["monitored"] == true).count();
    vec![
        stat(label, thousands(library.len() as f64)),
        stat("Monitored", thousands(monitored as f64)),
        stat("Events in the next 7 days", thousands(upcoming as f64)),
    ]
}

pub fn next_week() -> CalendarQuery {
    let now = Utc::now();
    CalendarQuery {
        start: now,
        end: now + Duration::days(7),
        include_unmonitored: true,
    }
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let q = next_week();
    let (artists, upcoming) =
        tokio::try_join!(get_with_key(&c, "/api/v1/artist", &[]), events(&c, &q))?;
    Ok(library_stats(
        "Artists",
        &expect_array(artists, "artists")?,
        upcoming.len(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_calendar() {
        let albums = vec![
            json!({
                "title": "Album", "overview": "Songs.", "releaseDate": "2026-05-01T00:00:00Z",
                "images": [{ "coverType": "disc", "remoteUrl": "https://img/disc.jpg" }, { "coverType": "cover", "remoteUrl": "https://img/cover.jpg" }],
                "artist": { "artistName": "Band", "titleSlug": "band",
                    "links": [{ "url": "https://last.fm/band", "name": "last" }, { "url": "https://x", "name": "discogs" }] }
            }),
            json!({ "title": "No slug", "releaseDate": "2026-05-02", "images": [], "artist": { "artistName": "Solo", "links": [] } }),
        ];
        let e = calendar_events(&super::super::radarr::tests::ctx("lidarr"), &albums);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].sub_title.as_deref(), Some("Band"));
        assert_eq!(e[0].image.as_ref().unwrap().src, "https://img/cover.jpg");
        assert_eq!(e[0].indicator_color, "cyan");
        let names: Vec<_> = e[0].links.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Lidarr", "LastFM"]);
        assert_eq!(e[0].links[0].href, "https://arr.example/artist/band");
        assert!(e[1].links.is_empty());
        assert!(e[1].image.is_none());
    }

    #[test]
    fn stats_shape() {
        let s = library_stats(
            "Artists",
            &[json!({ "monitored": true }), json!({ "monitored": false })],
            4,
        );
        let v: Vec<_> = s
            .iter()
            .map(|s| (s.label.as_str(), s.value.as_str()))
            .collect();
        assert_eq!(
            v,
            [
                ("Artists", "2"),
                ("Monitored", "1"),
                ("Events in the next 7 days", "4")
            ]
        );
    }
}
