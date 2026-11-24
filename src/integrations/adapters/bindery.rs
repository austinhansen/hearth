//! Bindery: missing books, queue and version.
//! Ported from Homarr's media-organizer/bindery/bindery-integration.ts. Bindery's missing and
//! queue endpoints don't paginate, so both fetch everything and page here.

use chrono::Datelike;
use serde_json::Value;

use super::radarr::arr_version;
use super::util::{date, get_with_key, num, opt_text, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("bindery", |c| Box::pin(test(c)));
    r.version.insert("bindery", |c| {
        Box::pin(arr_version(c, "/api/v1/system/status"))
    });
    r.organizer_missing
        .insert("bindery", |c, n| Box::pin(missing(c, n)));
    r.organizer_queue
        .insert("bindery", |c, n| Box::pin(queue(c, n)));
}

async fn test(c: Ctx) -> R<()> {
    get_with_key(&c, "/api/v1/system/status", &[])
        .await
        .map(|_| ())
}

fn missing_items(c: &Context, v: &Value, page_size: usize) -> R<MediaList<MissingMediaItem>> {
    // A bare array, unlike the paginated /api/v1/book.
    let books = v
        .as_array()
        .ok_or_else(|| Error::Parse("expected a list of books".into()))?;
    let items = books
        .iter()
        .take(page_size)
        .map(|b| {
            let id = num(&b["id"]) as i64;
            MissingMediaItem {
                id,
                title: text(&b["title"]),
                kind: "book".into(),
                year: date(&b["releaseDate"]).map(|d| d.year()),
                series_title: opt_text(&b["author"]["authorName"]),
                // Only direct provider images; Bindery's own image paths need auth the browser lacks.
                image_url: opt_text(&b["imageUrl"]).filter(|u| u.starts_with("http")),
                link: c.external_url(&format!("/book/{id}")),
                ..Default::default()
            }
        })
        .collect();
    Ok(MediaList {
        items,
        total_count: books.len() as u64,
    })
}

async fn missing(c: Ctx, page_size: usize) -> R<MediaList<MissingMediaItem>> {
    let v = get_with_key(&c, "/api/v1/wanted/missing", &[]).await?;
    missing_items(&c, &v, page_size)
}

fn queue_items(c: &Context, v: &Value, page_size: usize) -> R<MediaList<QueuedMediaItem>> {
    let all = v
        .as_array()
        .or_else(|| v["items"].as_array())
        .ok_or_else(|| Error::Parse("expected a list of queue items".into()))?;
    // The queue holds Bindery's whole history; only what isn't imported yet is in flight.
    let active: Vec<&Value> = all.iter().filter(|i| i["status"] != "imported").collect();
    let items = active
        .iter()
        .take(page_size)
        .map(|i| {
            let percent = num(&i["percentage"]).round();
            let book = &i["book"];
            QueuedMediaItem {
                id: num(&i["id"]) as i64,
                title: opt_text(&book["title"]).unwrap_or_else(|| text(&i["title"])),
                kind: "book".into(),
                status: text(&i["status"]),
                // A finished item can carry a stale time left; drop it.
                time_left: if percent >= 100.0 {
                    None
                } else {
                    opt_text(&i["timeLeft"])
                },
                percent_complete: percent,
                series_title: opt_text(&book["authorName"]),
                image_url: None,
                link: match book["id"].as_i64() {
                    Some(id) if id != 0 => c.external_url(&format!("/book/{id}")),
                    _ => c.external_url("/queue"),
                },
                ..Default::default()
            }
        })
        .collect();
    Ok(MediaList {
        items,
        total_count: active.len() as u64,
    })
}

async fn queue(c: Ctx, page_size: usize) -> R<MediaList<QueuedMediaItem>> {
    let v = get_with_key(&c, "/api/v1/queue", &[]).await?;
    queue_items(&c, &v, page_size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ctx() -> Context {
        super::super::radarr::tests::ctx("bindery")
    }

    #[test]
    fn maps_missing() {
        let v = json!([
            { "id": 1, "title": "Dune", "releaseDate": "1965-08-01T00:00:00Z", "imageUrl": "https://assets.hardcover.app/x.jpg",
              "author": { "authorName": "Frank Herbert" } },
            { "id": 2, "title": "New", "releaseDate": null, "imageUrl": "/api/v1/book/2/image" },
            { "id": 3, "title": "Third" }
        ]);
        let m = missing_items(&ctx(), &v, 2).unwrap();
        assert_eq!(m.total_count, 3);
        assert_eq!(m.items.len(), 2);
        assert_eq!(m.items[0].year, Some(1965));
        assert_eq!(m.items[0].series_title.as_deref(), Some("Frank Herbert"));
        assert_eq!(m.items[0].link, "https://arr.example/book/1");
        assert_eq!(m.items[1].image_url, None);
        assert_eq!(m.items[1].year, None);
    }

    #[test]
    fn maps_queue_and_skips_imported() {
        let v = json!({ "items": [
            { "id": 1, "title": "dl", "status": "downloading", "percentage": "41.6", "timeLeft": "2h",
              "book": { "id": 7, "title": "Dune", "authorName": "Frank Herbert" } },
            { "id": 2, "title": "done", "status": "imported", "percentage": "100.0" },
            { "id": 3, "title": "blocked", "status": "blocked", "percentage": "100.0", "timeLeft": "721h 20m" }
        ]});
        let q = queue_items(&ctx(), &v, 10).unwrap();
        assert_eq!(q.total_count, 2);
        assert_eq!(q.items[0].percent_complete, 42.0);
        assert_eq!(q.items[0].link, "https://arr.example/book/7");
        assert_eq!(q.items[1].time_left, None);
        assert_eq!(q.items[1].link, "https://arr.example/queue");
        assert!(
            queue_items(&ctx(), &json!([]), 10)
                .unwrap()
                .items
                .is_empty()
        );
    }
}
