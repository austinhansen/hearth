//! Small shared endpoints: status lights, search, media uploads and place lookup.

use axum::Json;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{ApiError, ApiResult, Shared, bad, forbidden};
use crate::auth::{self, Viewer};
use crate::integrations::{self, store};
use crate::{boards, catalog, db, scenes};

#[derive(Deserialize)]
pub struct ScenePick {
    #[serde(default)]
    group: String,
    #[serde(default = "default_minutes")]
    minutes: u32,
    /// Unix milliseconds; now when left out. A board asks for the slot it is about to show,
    /// so a clock that runs a little ahead or behind the server's still gets the next scene.
    at: Option<u64>,
}

fn default_minutes() -> u32 {
    60
}

/// The scene a random background shows now (or `at`), and when it next changes. It holds
/// only built-in artwork, so anyone may ask, signed in or not.
pub async fn scene_pick(Query(q): Query<ScenePick>) -> Response {
    if !scenes::is_group(&q.group) || !scenes::SHUFFLE_MINUTES.contains(&q.minutes) {
        return bad("Unknown group or interval.").into_response();
    }
    let at = q.at.unwrap_or_else(scenes::now_ms);
    let s = scenes::pick(&q.group, q.minutes, at);
    Json(serde_json::json!({
        "id": s.id, "label": s.label, "group": s.group, "tint": s.tint, "shadow": s.shadow, "accent": s.accent,
        "ink": s.ink, "base": s.base, "glass": super::pages::glass_json(s.glass), "markup": scenes::markup(s.id), "nextChange": scenes::next_change(q.minutes, at),
    }))
    .into_response()
}

pub async fn status(State(st): Shared) -> Response {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(st.status.snapshot()),
    )
        .into_response()
}

// --- search --------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct SearchQuery {
    q: String,
    /// Search through this integration (an "integration" search engine).
    engine: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    group: &'static str,
    title: String,
    subtitle: String,
    href: String,
    icon: String,
}

/// Apps and boards matching the text, or media found through an integration search engine.
pub async fn search(
    State(st): Shared,
    viewer: Viewer,
    Query(q): Query<SearchQuery>,
) -> ApiResult<Vec<SearchHit>> {
    let term = q.q.trim().to_lowercase();
    if term.is_empty() {
        return Ok(Json(Vec::new()));
    }
    if let Some(engine_id) = q.engine {
        let engine = catalog::search_engine(&st.pool, &engine_id)
            .await?
            .ok_or_else(|| bad("Unknown search engine."))?;
        let integ_id = engine
            .integration_id
            .ok_or_else(|| bad("That search engine doesn't use an integration."))?;
        if auth::integration_access(&st.pool, &viewer, &integ_id)
            .await?
            .is_none()
        {
            return Err(forbidden());
        }
        let integ = store::load(&st.pool, &st.secrets, &integ_id)
            .await?
            .ok_or_else(|| bad("Unknown integration."))?;
        let search = integrations::REGISTRY
            .media_search
            .get(integ.kind.as_str())
            .ok_or_else(|| bad("This integration can't search."))?;
        let ctx = std::sync::Arc::new(integrations::Context {
            integ,
            client: st.client.clone(),
        });
        let hits = search(ctx, q.q.trim().to_string())
            .await
            .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e.to_string()))?;
        return Ok(Json(
            hits.into_iter()
                .map(|h| SearchHit {
                    group: "media",
                    title: h.name,
                    subtitle: [h.year.unwrap_or_default(), h.media_type]
                        .iter()
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", "),
                    href: h.href.unwrap_or_default(),
                    icon: h.image.unwrap_or_default(),
                })
                .collect(),
        ));
    }
    let mut hits = Vec::new();
    // Apps are visible to anyone signed in, or on a public board; keep search to signed-in people.
    if viewer.signed_in() {
        for a in catalog::apps(&st.pool).await? {
            if a.name.to_lowercase().contains(&term) || a.description.to_lowercase().contains(&term)
            {
                hits.push(SearchHit {
                    group: "apps",
                    title: a.name,
                    subtitle: a.description,
                    href: a.href,
                    icon: a.icon_url,
                });
            }
        }
    }
    for b in boards::list(&st.pool).await? {
        if !b.name.to_lowercase().contains(&term) {
            continue;
        }
        if auth::board_access(
            &st.pool,
            &viewer,
            &b.id,
            b.is_public,
            b.creator_id.as_deref(),
        )
        .await?
        .is_some()
        {
            hits.push(SearchHit {
                group: "boards",
                href: format!("/boards/{}", b.name),
                subtitle: b.appearance().page_title,
                icon: b.appearance().logo_image_url,
                title: b.name,
            });
        }
    }
    hits.truncate(30);
    Ok(Json(hits))
}

// --- media uploads -------------------------------------------------------------------------

const IMAGE_TYPES: &[(&str, &str)] = &[
    ("image/jpeg", "jpg"),
    ("image/png", "png"),
    ("image/webp", "webp"),
    ("image/avif", "avif"),
    ("image/gif", "gif"),
    ("image/svg+xml", "svg"),
];

#[derive(Serialize)]
pub struct Uploaded {
    url: String,
}

/// Store an image (background, logo, favicon) in the data folder.
pub async fn upload(State(st): Shared, viewer: Viewer, mut form: Multipart) -> ApiResult<Uploaded> {
    super::need(&viewer, "media-upload")?;
    let field = form
        .next_field()
        .await
        .map_err(|_| bad("The upload was cut short. Try again."))?
        .ok_or_else(|| bad("Choose an image to upload."))?;
    let ext = field
        .content_type()
        .and_then(|ct| IMAGE_TYPES.iter().find(|(t, _)| *t == ct))
        .map(|(_, e)| *e)
        .ok_or_else(|| bad("Use a JPEG, PNG, WebP, AVIF, GIF or SVG image."))?;
    let bytes = field
        .bytes()
        .await
        .map_err(|_| bad("The image is larger than 20 MB."))?;
    let dir = st.cfg.data_dir.join("uploads");
    tokio::fs::create_dir_all(&dir).await.map_err(io_err)?;
    let name = format!("{}.{ext}", db::new_id());
    tokio::fs::write(dir.join(&name), &bytes)
        .await
        .map_err(io_err)?;
    Ok(Json(Uploaded {
        url: format!("/uploads/{name}"),
    }))
}

fn io_err(e: std::io::Error) -> ApiError {
    eprintln!("hearth: upload failed: {e}");
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Hearth couldn't save the image to its data folder.".into(),
    )
}

pub async fn uploaded(State(st): Shared, Path(name): Path<String>) -> Response {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some((ct, _)) = IMAGE_TYPES.iter().find(|(_, e)| *e == ext) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if stem.is_empty() || !stem.chars().all(|c| c.is_ascii_alphanumeric()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    match tokio::fs::read(st.cfg.data_dir.join("uploads").join(&name)).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, *ct),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
                // SVGs could carry script; never let them run as a page.
                (
                    header::CONTENT_SECURITY_POLICY,
                    "default-src 'none'; style-src 'unsafe-inline'; sandbox",
                ),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

// --- places (Open-Meteo geocoding) -----------------------------------------------------------

#[derive(Deserialize)]
pub struct GeoQuery {
    q: String,
}

#[derive(Serialize)]
pub struct Place {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

pub async fn geocode(
    State(st): Shared,
    viewer: Viewer,
    Query(q): Query<GeoQuery>,
) -> ApiResult<Vec<Place>> {
    if !viewer.signed_in() {
        return Err(forbidden());
    }
    Ok(Json(find_places(&st.client, &q.q).await?))
}

/// Places matching a name, best first (Open-Meteo's geocoding).
pub async fn find_places(client: &reqwest::Client, q: &str) -> Result<Vec<Place>, ApiError> {
    let q = q.trim();
    if q.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let v: Value = client
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query(&[("name", q), ("count", "8"), ("format", "json")])
        .send()
        .await
        .map_err(|_| {
            ApiError(
                StatusCode::BAD_GATEWAY,
                "Can't reach the place search.".into(),
            )
        })?
        .json()
        .await
        .map_err(|_| {
            ApiError(
                StatusCode::BAD_GATEWAY,
                "The place search sent something unexpected.".into(),
            )
        })?;
    Ok(v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let parts: Vec<&str> = [&r["name"], &r["admin1"], &r["country"]]
                .iter()
                .filter_map(|p| p.as_str())
                .collect();
            Some(Place {
                name: parts.join(", "),
                latitude: r["latitude"].as_f64()?,
                longitude: r["longitude"].as_f64()?,
            })
        })
        .collect())
}
