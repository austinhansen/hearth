//! Static assets compiled into the binary. Every URL carries `?v=<hash>`, so browsers
//! cache them forever and still pick up a new release at once.

use std::sync::LazyLock;

use axum::extract::Path;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

struct Asset {
    path: &'static str,
    content_type: &'static str,
    body: &'static [u8],
}

const ASSETS: &[Asset] = &[
    Asset { path: "app.css", content_type: "text/css; charset=utf-8", body: include_bytes!("../static/app.css") },
    Asset { path: "app.js", content_type: "text/javascript; charset=utf-8", body: include_bytes!("../static/app.js") },
    Asset { path: "edit.js", content_type: "text/javascript; charset=utf-8", body: include_bytes!("../static/edit.js") },
    // Inter and Fraunces (latin subset, SIL OFL).
    Asset {
        path: "vendor/inter.woff2",
        content_type: "font/woff2",
        body: include_bytes!("../static/vendor/inter-5.3.0-latin.woff2"),
    },
    Asset {
        path: "vendor/fraunces.woff2",
        content_type: "font/woff2",
        body: include_bytes!("../static/vendor/fraunces-5.3.0-latin.woff2"),
    },
];

pub static VERSION: LazyLock<String> = LazyLock::new(|| {
    // FNV-1a over every asset: cheap, stable, and enough to notice a change.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for a in ASSETS {
        for b in a.path.bytes().chain(a.body.iter().copied()) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{:08x}", h as u32)
});

pub async fn serve(Path(path): Path<String>) -> Response {
    match ASSETS.iter().find(|a| a.path == path) {
        Some(a) => (
            [(header::CONTENT_TYPE, a.content_type), (header::CACHE_CONTROL, "public, max-age=31536000, immutable")],
            a.body,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn favicon() -> Response {
    // A hearth: an arch with a flame inside.
    const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 32 32\">\
<path d=\"M5 28V14a11 11 0 0 1 22 0v14\" fill=\"none\" stroke=\"#ffb48c\" stroke-width=\"3\" stroke-linecap=\"round\"/>\
<path d=\"M16 27c-3.6 0-5.5-2.4-5.5-5 0-3.4 3.3-4.6 3.6-8.4 2.7 1.6 3.4 4 3.1 5.6 1-.6 1.6-1.6 1.8-2.8 1.6 1.4 2.5 3.4 2.5 5.4 0 2.8-2 5.2-5.5 5.2z\" fill=\"#ff8f6b\"/></svg>";
    ([(header::CONTENT_TYPE, "image/svg+xml"), (header::CACHE_CONTROL, "public, max-age=86400")], SVG).into_response()
}

// --- development live reload -----------------------------------------------------------

/// Set by `dev/run.sh`: pages reload themselves when the server restarts after a rebuild.
pub static DEV_RELOAD: LazyLock<bool> =
    LazyLock::new(|| std::env::var("HEARTH_DEV_RELOAD").is_ok_and(|v| !v.is_empty() && v != "0"));

static BOOT_ID: LazyLock<String> = LazyLock::new(|| {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("{nanos:x}")
});

pub async fn dev_boot() -> Response {
    ([(header::CACHE_CONTROL, "no-store")], BOOT_ID.as_str()).into_response()
}
