//! Readarr: book calendar, version and library stats.
//! Ported from Homarr's media-organizer/readarr/readarr-integration.ts.

use serde_json::Value;

use super::lidarr::{library_stats, next_week};
use super::radarr::{arr_test, arr_version, best_image, cdn_logo};
use super::util::{date, expect_array, get_with_key, opt_text, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "readarr",
        AdapterAuth::Static(HttpAuth::Header {
            name: "X-Api-Key",
            prefix: "",
            secret: "apiKey",
        }),
    );
    r.test.insert("readarr", |c| Box::pin(arr_test(c)));
    r.version.insert("readarr", |c| {
        Box::pin(arr_version(c, "/api/v1/system/status"))
    });
    r.calendar
        .insert("readarr", |c, q| Box::pin(calendar(c, q)));
    r.stats.insert("readarr", |c| Box::pin(stats(c)));
}

/// Readarr's image URLs are paths on Readarr itself, with a `?lastWrite=` that changes.
fn image_url(c: &Context, url: &str) -> String {
    let path = match url.find("?lastWrite=") {
        Some(i) => {
            let rest = &url[i + "?lastWrite=".len()..];
            let digits = rest.chars().take_while(char::is_ascii_digit).count();
            format!("{}{}", &url[..i], &rest[digits..])
        }
        None => url.to_string(),
    };
    c.external_url(&path)
}

fn calendar_events(c: &Context, books: &[Value]) -> Vec<CalendarEvent> {
    books
        .iter()
        .filter_map(|b| {
            let author = &b["author"];
            Some(CalendarEvent {
                title: text(&b["title"]),
                sub_title: opt_text(&author["authorName"]),
                description: opt_text(&b["overview"]),
                start_date: date(&b["releaseDate"])?,
                image: best_image(&b["images"])
                    .and_then(|i| i["url"].as_str())
                    .map(|u| CalendarImage {
                        src: image_url(c, u),
                        badge: None,
                    }),
                indicator_color: "#f5c518".into(),
                links: vec![CalendarLink {
                    name: "Readarr".into(),
                    href: c.external_url(&format!("/author/{}", text(&author["foreignAuthorId"]))),
                    color: Some("#f5c518".into()),
                    logo: cdn_logo("readarr"),
                }],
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
            ("includeAuthor", "true".into()),
        ],
    )
    .await?;
    Ok(calendar_events(c, &expect_array(v, "books")?))
}

async fn calendar(c: Ctx, q: CalendarQuery) -> R<Vec<CalendarEvent>> {
    events(&c, &q).await
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let q = next_week();
    let (books, upcoming) =
        tokio::try_join!(get_with_key(&c, "/api/v1/book", &[]), events(&c, &q))?;
    Ok(library_stats(
        "Books",
        &expect_array(books, "books")?,
        upcoming.len(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_calendar() {
        let books = vec![json!({
            "title": "Dune", "overview": "Spice.", "releaseDate": "2026-06-01T00:00:00Z",
            "images": [{ "coverType": "cover", "url": "/MediaCover/Books/1/cover.jpg?lastWrite=638000000000000000" }],
            "links": [], "author": { "authorName": "Frank Herbert", "foreignAuthorId": "58" }
        })];
        let e = calendar_events(&super::super::radarr::tests::ctx("readarr"), &books);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].sub_title.as_deref(), Some("Frank Herbert"));
        assert_eq!(
            e[0].image.as_ref().unwrap().src,
            "https://arr.example/MediaCover/Books/1/cover.jpg"
        );
        assert_eq!(e[0].links[0].href, "https://arr.example/author/58");
        assert_eq!(e[0].indicator_color, "#f5c518");
    }
}
