//! Thingport (a 3D model library): library totals, model lists, the model of the day and the
//! activity heatmap. Ported from Homarr's thingport/thingport-integration.ts.
//!
//! Thumbnails and meshes need the API token, which must never reach the browser. Homarr sends
//! them through its image proxy; Hearth has none, so thumbnails are fetched here and handed to
//! the widget as `data:` URLs.

use futures::future::join_all;
use reqwest::Method;
use serde_json::{Value, json};

use super::util::{num, opt_text, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("thingport", |c| Box::pin(test(c)));
    r.stats.insert("thingport", |c| Box::pin(stats(c)));
    r.extra.insert(("thingport", "libraryStats"), |c, _| {
        Box::pin(library_stats(c))
    });
    r.extra
        .insert(("thingport", "models"), |c, a| Box::pin(models(c, a)));
    r.extra.insert(("thingport", "featuredModel"), |c, a| {
        Box::pin(featured_model(c, a))
    });
    r.extra
        .insert(("thingport", "activity"), |c, a| Box::pin(activity(c, a)));
}

/// The lists the models widget can show.
pub const MODEL_LISTS: &[&str] = &["recentlyAdded", "topViewed", "topPrinted"];
/// Activity kinds Thingport reports; others are dropped, as in Homarr.
pub const ACTIVITY_KINDS: &[&str] = &["import", "upload", "download", "slicer", "delete"];
/// Thumbnails larger than this are left out rather than inlined.
const MAX_THUMBNAIL_BYTES: usize = 512 * 1024;

async fn get(c: &Ctx, path: &str, query: &[(&str, String)]) -> R<Value> {
    let req = c.authed(Method::GET, path)?.query(query);
    c.json(req).await
}

async fn test(c: Ctx) -> R<()> {
    // The health route is public, so only an authenticated route proves the token works.
    let req = c.authed(Method::GET, "/api/dashboard/summary")?;
    c.ok(req).await
}

fn model_href(c: &Ctx, id: &str) -> String {
    c.external_url(&format!("/models/{}", encode(id)))
}

/// Percent-encode a path segment.
pub fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Media paths Thingport hands out are relative to `/api`; refuse anything that would leave it.
pub fn api_path(relative: &str) -> R<String> {
    if !relative.starts_with('/')
        || relative.starts_with("//")
        || relative.contains('\\')
        || relative.contains('#')
        || relative.split(['/', '?']).any(|s| s == "..")
    {
        return Err(Error::Other(
            "Thingport media must stay within the integration's API path.".into(),
        ));
    }
    Ok(format!("/api{relative}"))
}

/// Fetch an authenticated image and return it as a `data:` URL, or none if it fails or is too big.
async fn inline_image(c: &Ctx, relative: &str) -> Option<String> {
    let path = api_path(relative).ok()?;
    let res = send(c.authed(Method::GET, &path).ok()?).await.ok()?;
    let mime = res
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or("").trim().to_string())
        .filter(|m| m.starts_with("image/"))
        .unwrap_or_else(|| "image/png".into());
    let bytes = res.bytes().await.ok()?;
    if bytes.is_empty() || bytes.len() > MAX_THUMBNAIL_BYTES {
        return None;
    }
    Some(format!("data:{mime};base64,{}", base64(&bytes)))
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

// --- library stats -------------------------------------------------------------------------

pub fn map_summary(c: &Ctx, v: &Value) -> R<Value> {
    if !v.is_object() || v.get("model_count").is_none() {
        return Err(Error::Parse("expected the dashboard summary".into()));
    }
    // Thingport has no category or author index page, so those open the dashboard.
    let dashboard = c.external_url("/");
    Ok(json!({
        "modelCount": num(&v["model_count"]),
        "collectionCount": num(&v["collection_count"]),
        "categoryCount": num(&v["category_count"]),
        "authorCount": num(&v["author_count"]),
        "links": {
            "models": c.external_url("/models"),
            "collections": c.external_url("/models/collections"),
            "categories": dashboard,
            "authors": dashboard,
        },
    }))
}

async fn library_stats(c: Ctx) -> R<Value> {
    let v = get(&c, "/api/dashboard/summary", &[]).await?;
    map_summary(&c, &v)
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let s = library_stats(c).await?;
    Ok(vec![
        stat("Models", thousands(num(&s["modelCount"]))),
        stat("Collections", thousands(num(&s["collectionCount"]))),
        stat("Categories", thousands(num(&s["categoryCount"]))),
        stat("Authors", thousands(num(&s["authorCount"]))),
    ])
}

// --- models --------------------------------------------------------------------------------

fn list_request(list: &str, limit: usize) -> (&'static str, Vec<(&'static str, String)>) {
    match list {
        "topViewed" => ("/api/dashboard/top-viewed", vec![]),
        "topPrinted" => ("/api/dashboard/top-printed", vec![]),
        // Thingport has no "recently added" list beyond its summary, so this is the library, newest first.
        _ => (
            "/api/prints",
            vec![("orderBy", "newest".into()), ("limit", limit.to_string())],
        ),
    }
}

/// Map a model list; `thumbnailUrl` holds the API-relative thumbnail path until it is inlined.
pub fn map_models(c: &Ctx, v: &Value, limit: usize) -> R<Vec<Value>> {
    let list = v
        .as_array()
        .ok_or_else(|| Error::Parse("expected a list of models".into()))?;
    Ok(list
        .iter()
        .take(limit)
        .map(|m| {
            let id = text(&m["id"]);
            json!({
                "id": id,
                "name": text(&m["name"]),
                "href": model_href(c, &id),
                "thumbnailUrl": opt_text(&m["thumb_url"]),
                "viewCount": num(&m["view_count"]),
                "printCount": num(&m["print_count"]),
                "createdAt": text(&m["created_at"]),
            })
        })
        .collect())
}

/// Args: `{ lists: [..], limit, thumbnails }`. Returns `{ <list>: [model, ..], .. }`.
async fn models(c: Ctx, args: Value) -> R<Value> {
    let limit = (num(&args["limit"]) as usize).clamp(1, 50);
    let thumbnails = args["thumbnails"].as_bool().unwrap_or(true);
    let lists: Vec<&str> = args["lists"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .filter(|l| MODEL_LISTS.contains(l))
                .collect()
        })
        .unwrap_or_else(|| MODEL_LISTS.to_vec());
    let fetched = join_all(lists.iter().map(|l| {
        let (path, q) = list_request(l, limit);
        let c = c.clone();
        async move { get(&c, path, &q).await }
    }))
    .await;
    let mut out = serde_json::Map::new();
    let mut all = Vec::new();
    for (l, v) in lists.iter().zip(fetched) {
        let models = map_models(&c, &v?, limit)?;
        all.push((l.to_string(), models));
    }
    // Inline each distinct thumbnail once; the lists overlap.
    let mut paths: Vec<String> = Vec::new();
    if thumbnails {
        for (_, ms) in &all {
            for m in ms {
                if let Some(p) = m["thumbnailUrl"].as_str() {
                    if !paths.iter().any(|x| x == p) {
                        paths.push(p.to_string());
                    }
                }
            }
        }
    }
    let images = join_all(paths.iter().map(|p| inline_image(&c, p))).await;
    for (l, mut ms) in all {
        for m in &mut ms {
            let src = m["thumbnailUrl"]
                .as_str()
                .and_then(|p| paths.iter().position(|x| x == p))
                .and_then(|i| images[i].clone());
            m["thumbnailUrl"] = json!(src);
        }
        out.insert(l, Value::Array(ms));
    }
    Ok(Value::Object(out))
}

// --- featured model ------------------------------------------------------------------------

/// The model of the day, or null. `thumbnail` is the API-relative path to inline; `mesh` says
/// what 3D preview Thingport offers (the browser can't fetch it without the token).
pub fn map_featured(c: &Ctx, v: &Value) -> R<Value> {
    if !v.is_object() || v.get("print").is_none() {
        return Err(Error::Parse("expected the featured model".into()));
    }
    let p = &v["print"];
    let Some(plate) = p["plates"].as_array().and_then(|a| a.first()) else {
        return Ok(Value::Null);
    };
    if p.is_null() {
        return Ok(Value::Null);
    }
    let mesh = if opt_text(&plate["preview_glb_url"]).is_some() {
        Some("glb")
    } else if text(&plate["filename"]).to_lowercase().ends_with(".stl") {
        Some("stl")
    } else {
        None
    };
    let author = opt_text(&p["author"]["name"]).or_else(|| opt_text(&p["author"]["handle"]));
    let id = text(&p["id"]);
    Ok(json!({
        "id": id,
        "name": text(&p["name"]),
        "href": model_href(c, &id),
        "thumbnail": opt_text(&plate["thumb_url"]).or_else(|| opt_text(&p["thumb_url"])),
        "author": author,
        "category": opt_text(&p["category_name"]),
        "viewCount": num(&p["view_count"]),
        "printCount": num(&p["print_count"]),
        "meshFormat": mesh,
    }))
}

/// Args: `{ date: "YYYY-MM-DD" }` (the viewer's day; Thingport picks one model a day).
async fn featured_model(c: Ctx, args: Value) -> R<Value> {
    let date = args["date"]
        .as_str()
        .filter(|d| is_iso_date(d))
        .ok_or_else(|| Error::Other("Give a date as YYYY-MM-DD.".into()))?;
    let v = get(&c, "/api/dashboard/featured", &[("date", date.to_string())]).await?;
    let mut m = map_featured(&c, &v)?;
    if m.is_null() {
        return Ok(m);
    }
    let thumb = match m["thumbnail"].as_str() {
        Some(p) => inline_image(&c, p).await,
        None => None,
    };
    m["thumbnailUrl"] = json!(thumb);
    if let Some(o) = m.as_object_mut() {
        o.remove("thumbnail");
    }
    Ok(m)
}

pub fn is_iso_date(s: &str) -> bool {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok() && s.len() == 10
}

// --- activity ------------------------------------------------------------------------------

pub fn map_activity(c: &Ctx, v: &Value) -> R<Value> {
    let days = v["days"]
        .as_array()
        .ok_or_else(|| Error::Parse("expected activity days".into()))?;
    let days: Vec<Value> = days
        .iter()
        .map(|d| {
            let mut counts = serde_json::Map::new();
            for k in ACTIVITY_KINDS {
                let n = num(&d["counts"][*k]);
                if n > 0.0 {
                    counts.insert((*k).to_string(), json!(n));
                }
            }
            json!({ "date": text(&d["date"]), "counts": counts })
        })
        .collect();
    Ok(json!({
        "days": days,
        "total": num(&v["total"]),
        "years": v["years"].as_array().cloned().unwrap_or_default(),
        "profileUrl": c.external_url("/profile"),
    }))
}

/// Args: `{ from, to, timeZone }`, inclusive days, at most 366 of them.
async fn activity(c: Ctx, args: Value) -> R<Value> {
    let from = args["from"].as_str().filter(|d| is_iso_date(d));
    let to = args["to"].as_str().filter(|d| is_iso_date(d));
    let (Some(from), Some(to)) = (from, to) else {
        return Err(Error::Other("Give the range as YYYY-MM-DD dates.".into()));
    };
    let days = (chrono::NaiveDate::parse_from_str(to, "%Y-%m-%d").unwrap()
        - chrono::NaiveDate::parse_from_str(from, "%Y-%m-%d").unwrap())
    .num_days()
        + 1;
    if !(1..=366).contains(&days) {
        return Err(Error::Other(
            "The range must run forwards and cover at most 366 days.".into(),
        ));
    }
    let tz = args["timeZone"]
        .as_str()
        .unwrap_or("UTC")
        .chars()
        .take(64)
        .collect::<String>();
    let v = get(
        &c,
        "/api/activity",
        &[("from", from.into()), ("to", to.into()), ("tz", tz)],
    )
    .await?;
    map_activity(&c, &v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Arc;

    fn ctx() -> Ctx {
        Arc::new(Context {
            integ: Integration {
                id: "t".into(),
                name: "Thingport".into(),
                kind: "thingport".into(),
                url: "http://thingport.local:8080".into(),
                external_url: "https://models.example.com".into(),
                secrets: HashMap::from([("apiKey".into(), "k".into())]),
            },
            client: reqwest::Client::new(),
        })
    }

    #[test]
    fn summary() {
        let v = json!({ "model_count": 1234, "collection_count": 12, "category_count": 7, "author_count": 40 });
        let s = map_summary(&ctx(), &v).unwrap();
        assert_eq!(s["modelCount"], 1234.0);
        assert_eq!(
            s["links"]["collections"],
            "https://models.example.com/models/collections"
        );
        assert_eq!(s["links"]["authors"], "https://models.example.com/");
        assert!(map_summary(&ctx(), &json!([])).is_err());
    }

    #[test]
    fn model_list() {
        let v = json!([
            { "id": "a b", "name": "Benchy", "thumb_url": "/prints/a/thumb.png", "view_count": 3, "print_count": 1, "created_at": "2026-01-02T00:00:00Z" },
            { "id": "c", "name": "Cube", "thumb_url": null, "view_count": 0, "print_count": 0, "created_at": "2026-01-01T00:00:00Z" }
        ]);
        let m = map_models(&ctx(), &v, 1).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(m[0]["href"], "https://models.example.com/models/a%20b");
        assert_eq!(m[0]["thumbnailUrl"], "/prints/a/thumb.png");
        assert_eq!(list_request("recentlyAdded", 5).1[1].1, "5");
    }

    #[test]
    fn featured() {
        let v = json!({ "print": {
            "id": "p1", "name": "Vase", "thumb_url": "/prints/p1/thumb.png", "view_count": 9, "print_count": 2,
            "category_name": "Home", "author": { "name": null, "handle": "maker" },
            "plates": [{ "id": "pl", "filename": "vase.STL", "url": "/files/vase.stl", "thumb_url": null, "preview_glb_url": null }]
        }});
        let m = map_featured(&ctx(), &v).unwrap();
        assert_eq!(m["author"], "maker");
        assert_eq!(m["meshFormat"], "stl");
        assert_eq!(m["thumbnail"], "/prints/p1/thumb.png");
        assert!(
            map_featured(&ctx(), &json!({ "print": null }))
                .unwrap()
                .is_null()
        );
    }

    #[test]
    fn activity_drops_unknown_kinds() {
        let v = json!({ "days": [{ "date": "2026-03-01", "counts": { "import": 2, "teleport": 5, "download": 0 } }], "total": 2, "years": [2026, 2025] });
        let a = map_activity(&ctx(), &v).unwrap();
        assert_eq!(a["days"][0]["counts"], json!({ "import": 2.0 }));
        assert_eq!(a["profileUrl"], "https://models.example.com/profile");
        assert_eq!(a["years"], json!([2026, 2025]));
    }

    #[test]
    fn media_paths_stay_in_api() {
        assert_eq!(api_path("/prints/x.png").unwrap(), "/api/prints/x.png");
        assert!(api_path("//evil.com/x").is_err());
        assert!(api_path("/../secret").is_err());
        assert!(api_path("prints").is_err());
        assert_eq!(base64(b"hello"), "aGVsbG8=");
        assert_eq!(base64(b"hi!"), "aGkh");
        assert!(is_iso_date("2026-02-28") && !is_iso_date("2026-2-28"));
    }
}
