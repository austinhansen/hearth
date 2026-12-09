//! Immich: server statistics, albums and photos for the Immich widgets.
//! Ported from Homarr's immich/immich-integration.ts (which uses @immich/sdk; the endpoints
//! below are the ones those SDK calls hit).
//!
//! Extras, keyed ("immich", name):
//! - "serverStats": `{ userCount, photoCount, videoCount, totalLibraryUsageInBytes }`
//! - "albums" `{ limit? }`: `[{ id, albumName, assetCount }]`, largest first when limited
//! - "album" `{ albumId? }`: `{ id, albumName, assets: [ImmichAsset] }`; random library
//!   photos when no album is given
//! - "albumPreview" `{ albumId, randomizePhotos }`: the same shape with one asset
//! - "thumbnail" `{ assetId }`: `{ src }`, the preview image as a data: URL. Homarr hands
//!   the browser image-proxy links because Immich wants the API key; Hearth inlines them.

use serde_json::{Value, json};

use super::util::{bytes, expect_array, num, opt_text, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "immich",
        AdapterAuth::Static(HttpAuth::Header {
            name: "x-api-key",
            prefix: "",
            secret: "apiKey",
        }),
    );
    r.test.insert("immich", |c| Box::pin(test(c)));
    r.stats.insert("immich", |c| Box::pin(stats(c)));
    r.extra
        .insert(("immich", "serverStats"), |c, _| Box::pin(server_stats(c)));
    r.extra
        .insert(("immich", "albums"), |c, v| Box::pin(albums(c, v)));
    r.extra
        .insert(("immich", "album"), |c, v| Box::pin(album(c, v)));
    r.extra.insert(("immich", "albumPreview"), |c, v| {
        Box::pin(album_preview(c, v))
    });
    r.extra
        .insert(("immich", "thumbnail"), |c, v| Box::pin(thumbnail(c, v)));
}

/// How many random photos the carousel shows when no album is chosen.
const CAROUSEL_PHOTO_COUNT: u32 = 50;
const ALBUM_PAGE_SIZE: u32 = 1000;
/// Largest preview image inlined as a data: URL.
const MAX_THUMBNAIL_BYTES: usize = 8 * 1024 * 1024;

fn get(c: &Ctx, path: &str) -> R<reqwest::RequestBuilder> {
    Ok(c.get(&format!("/api{path}"))
        .header("x-api-key", c.secret("apiKey")?))
}

fn post(c: &Ctx, path: &str, body: &Value) -> R<reqwest::RequestBuilder> {
    Ok(c.post(&format!("/api{path}"))
        .header("x-api-key", c.secret("apiKey")?)
        .json(body))
}

async fn test(c: Ctx) -> R<()> {
    let user: Value = c.json(get(&c, "/users/me")?).await?;
    if user["id"].is_null() {
        return Err(Error::Parse("no user in the answer".into()));
    }
    Ok(())
}

pub fn map_server_stats(statistics: &Value, users: &Value) -> Value {
    json!({
        "userCount": users.as_array().map_or(0, Vec::len),
        "photoCount": num(&statistics["photos"]),
        "videoCount": num(&statistics["videos"]),
        "totalLibraryUsageInBytes": num(&statistics["usage"]),
    })
}

async fn server_stats(c: Ctx) -> R<Value> {
    let (statistics, users): (Value, Value) = tokio::try_join!(
        c.json(get(&c, "/server/statistics")?),
        c.json(get(&c, "/users")?)
    )?;
    Ok(map_server_stats(&statistics, &users))
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let s = server_stats(c).await?;
    Ok(vec![
        stat("Users", thousands(num(&s["userCount"]))),
        stat("Photos", thousands(num(&s["photoCount"]))),
        stat("Videos", thousands(num(&s["videoCount"]))),
        stat("Storage", bytes(num(&s["totalLibraryUsageInBytes"]))),
    ])
}

/// Albums as `{ id, albumName, assetCount }`; with a limit, the largest first (ties by name,
/// then id), as Homarr's albums request handler does.
pub fn map_albums(albums: Vec<Value>, limit: Option<usize>) -> Value {
    let mut out: Vec<Value> = albums
        .iter()
        .map(|a| json!({ "id": text(&a["id"]), "albumName": text(&a["albumName"]), "assetCount": num(&a["assetCount"]) }))
        .collect();
    if let Some(limit) = limit {
        out.sort_by(|l, r| {
            num(&r["assetCount"])
                .total_cmp(&num(&l["assetCount"]))
                .then_with(|| text(&l["albumName"]).cmp(&text(&r["albumName"])))
                .then_with(|| text(&l["id"]).cmp(&text(&r["id"])))
        });
        out.truncate(limit);
    }
    Value::Array(out)
}

async fn albums(c: Ctx, args: Value) -> R<Value> {
    let list = expect_array(c.json(get(&c, "/albums")?).await?, "albums")?;
    let limit = args["limit"].as_u64().map(|n| n.clamp(1, 500) as usize);
    Ok(map_albums(list, limit))
}

/// The fields the carousel needs from an Immich AssetResponseDto.
pub fn map_asset(a: &Value) -> Value {
    json!({
        "id": text(&a["id"]),
        "type": text(&a["type"]),
        "thumbhash": opt_text(&a["thumbhash"]),
        "fileCreatedAt": text(&a["fileCreatedAt"]),
        "fileModifiedAt": text(&a["fileModifiedAt"]),
        "updatedAt": text(&a["updatedAt"]),
    })
}

/// One page of POST /search/metadata: its assets and the next page number, if any.
pub fn metadata_page(v: &Value, page: u32) -> R<(Vec<Value>, Option<u32>)> {
    let items = v["assets"]["items"].as_array().cloned().unwrap_or_default();
    let next = match &v["assets"]["nextPage"] {
        Value::Null => None,
        n => {
            let next = num(n);
            if next.fract() != 0.0 || next <= f64::from(page) {
                return Err(Error::Parse(
                    "Immich returned invalid album pagination".into(),
                ));
            }
            Some(next as u32)
        }
    };
    Ok((items, next))
}

async fn search_album_assets(c: &Ctx, album_id: &str) -> R<Vec<Value>> {
    let mut assets = Vec::new();
    let mut page = 1;
    loop {
        let body = json!({ "albumIds": [album_id], "type": "IMAGE", "size": ALBUM_PAGE_SIZE, "withExif": false, "page": page });
        let v: Value = c.json(post(c, "/search/metadata", &body)?).await?;
        let (items, next) = metadata_page(&v, page)?;
        assets.extend(items);
        match next {
            Some(n) => page = n,
            None => return Ok(assets),
        }
    }
}

async fn album(c: Ctx, args: Value) -> R<Value> {
    let album_id = args["albumId"]
        .as_str()
        .filter(|s| !s.is_empty() && *s != "all");
    let Some(album_id) = album_id else {
        let body =
            json!({ "size": CAROUSEL_PHOTO_COUNT, "type": "IMAGE", "visibility": "timeline" });
        let assets = expect_array(c.json(post(&c, "/search/random", &body)?).await?, "assets")?;
        return Ok(
            json!({ "id": "", "albumName": "", "assets": assets.iter().map(map_asset).collect::<Vec<_>>() }),
        );
    };
    let path = format!("/albums/{}", urlencode(album_id));
    let (info, assets): (Value, Vec<Value>) =
        tokio::try_join!(c.json(get(&c, &path)?), search_album_assets(&c, album_id))?;
    Ok(json!({
        "id": text(&info["id"]),
        "albumName": text(&info["albumName"]),
        "assets": assets.iter().map(map_asset).collect::<Vec<_>>(),
    }))
}

async fn album_preview(c: Ctx, args: Value) -> R<Value> {
    let album_id = args["albumId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Other("Choose an album.".into()))?;
    let mut assets = Vec::new();
    if args["randomizePhotos"].as_bool().unwrap_or(false) {
        // Older Immich instances may reject album-scoped random search; the first metadata
        // page is still a valid preview.
        let body = json!({ "albumIds": [album_id], "size": 1, "type": "IMAGE" });
        if let Ok(Value::Array(a)) = c.json::<Value>(post(&c, "/search/random", &body)?).await {
            assets = a;
        }
    }
    if assets.is_empty() {
        let body = json!({ "albumIds": [album_id], "type": "IMAGE", "size": 1, "withExif": false });
        let v: Value = c.json(post(&c, "/search/metadata", &body)?).await?;
        assets = v["assets"]["items"].as_array().cloned().unwrap_or_default();
    }
    assets.truncate(1);
    Ok(
        json!({ "id": album_id, "albumName": "", "assets": assets.iter().map(map_asset).collect::<Vec<_>>() }),
    )
}

/// Immich asset ids are UUIDs; anything else is refused before it reaches a URL.
pub fn is_asset_id(s: &str) -> bool {
    s.len() == 36
        && s.chars().enumerate().all(|(i, ch)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                ch == '-'
            } else {
                ch.is_ascii_hexdigit()
            }
        })
}

async fn thumbnail(c: Ctx, args: Value) -> R<Value> {
    let id = args["assetId"]
        .as_str()
        .filter(|s| is_asset_id(s))
        .ok_or(Error::Other("That isn't an Immich photo.".into()))?;
    let res =
        send(get(&c, &format!("/assets/{id}/thumbnail"))?.query(&[("size", "preview")])).await?;
    let mime = res
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .filter(|t| t.starts_with("image/"))
        .unwrap_or("image/jpeg")
        .to_string();
    let body = res.bytes().await?;
    if body.len() > MAX_THUMBNAIL_BYTES {
        return Err(Error::Other(
            "That photo's preview is too large to show.".into(),
        ));
    }
    Ok(json!({ "src": format!("data:{mime};base64,{}", base64(&body)) }))
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(i: u32) -> Value {
        json!({
            "id": format!("asset-{i}"), "type": "IMAGE", "thumbhash": null,
            "fileCreatedAt": "2026-01-01T00:00:00.000Z", "fileModifiedAt": "2026-01-01T00:00:00.000Z",
            "updatedAt": "2026-01-01T00:00:00.000Z", "originalFileName": "x.jpg",
        })
    }

    #[test]
    fn maps_server_stats() {
        let s = map_server_stats(
            &json!({ "photos": 1200, "videos": 34, "usage": 5_000_000_000u64, "usageByUser": [] }),
            &json!([{ "id": "a" }, { "id": "b" }]),
        );
        assert_eq!(
            s,
            json!({ "userCount": 2, "photoCount": 1200.0, "videoCount": 34.0, "totalLibraryUsageInBytes": 5e9 })
        );
    }

    #[test]
    fn limited_albums_are_largest_first() {
        let list = vec![
            json!({ "id": "1", "albumName": "B", "assetCount": 5 }),
            json!({ "id": "2", "albumName": "A", "assetCount": 5 }),
            json!({ "id": "3", "albumName": "C", "assetCount": 9 }),
        ];
        let ids = |v: Value| {
            v.as_array()
                .unwrap()
                .iter()
                .map(|a| text(&a["id"]))
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(map_albums(list.clone(), Some(2))), ["3", "2"]);
        assert_eq!(ids(map_albums(list, None)), ["1", "2", "3"]);
    }

    #[test]
    fn follows_metadata_pages() {
        let first = json!({ "assets": { "items": (0..6).map(asset).collect::<Vec<_>>(), "nextPage": "2" } });
        let (items, next) = metadata_page(&first, 1).unwrap();
        assert_eq!((items.len(), next), (6, Some(2)));
        let last = json!({ "assets": { "items": [asset(6)], "nextPage": null } });
        assert_eq!(metadata_page(&last, 2).unwrap().1, None);
        let bad = json!({ "assets": { "items": [], "nextPage": "1" } });
        assert!(metadata_page(&bad, 1).is_err());
    }

    #[test]
    fn maps_assets() {
        let a = map_asset(&asset(7));
        assert_eq!(a["id"], "asset-7");
        assert_eq!(a["type"], "IMAGE");
        assert!(a["thumbhash"].is_null());
        assert!(a.get("originalFileName").is_none());
    }

    #[test]
    fn checks_asset_ids_and_encodes() {
        assert!(is_asset_id("3fa85f64-5717-4562-b3fc-2c963f66afa6"));
        assert!(!is_asset_id("../../users/me"));
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(urlencode("a b/c"), "a%20b%2Fc");
    }
}
