//! The "immich-albumCarousel" widget: a slideshow of an Immich album, or of random photos
//! from the whole library. Ported from Homarr's widgets/src/immich/album-carousel.
//!
//! Immich wants its API key for every image, so the browser can't load them directly.
//! Homarr registers image-proxy links; Hearth has no proxy route, so the renderer asks this
//! widget's action handler for each photo (`{ op: "thumbnail", assetId }`) and gets it back
//! as a data: URL. Viewing a photo only needs view access to the board, as in Homarr.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::immich_serverstats::each_extra;
use crate::integrations::REGISTRY;
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

/// The album option's value for "All photos".
const ALL_PHOTOS_ALBUM_ID: &str = "all";

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("immich-albumCarousel", "Immich album", "image")
            .describe("Slideshow of pictures from an Immich album or your full library.")
            .integrations(&["immich"])
            .max_integrations(1)
            .size(2, 2)
            .min(1, 1)
            .refresh(900)
            .opt(Opt::text("albumId", "Album", ALL_PHOTOS_ALBUM_ID).help(
                "The album's ID (the last part of its address in Immich), or \"all\" for random photos from your full library. Leave it empty for the same.",
            ))
            .opt(
                Opt::number("rotationIntervalSeconds", "Interval in seconds", 5.0, 1.0, 3600.0)
                    .help("Show the next picture every this many seconds, from 1 to 3600."),
            )
            .opt(Opt::switch("showPhotoInfo", "Show photo info", false).help("Show the picture's date and its position in the slideshow."))
            .opt(Opt::switch("randomizePhotos", "Randomize photos", false).help("Show photos in a random order instead of the album's order.")),
    );
    r.data.insert("immich-albumCarousel", |c| Box::pin(data(c)));
    r.actions
        .insert("immich-albumCarousel", |c, p| Box::pin(action(c, p)));
}

/// The chosen album, or none for "All photos".
pub fn album_id(option: &str) -> Option<&str> {
    let id = option.trim();
    (!id.is_empty() && id != ALL_PHOTOS_ALBUM_ID).then_some(id)
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let args = match album_id(c.opt_str("albumId")) {
        Some(id) => json!({ "albumId": id }),
        None => json!({}),
    };
    to_value(each_extra(&c, "album", args, Duration::from_secs(900)).await)
}

async fn action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    if p["op"] != "thumbnail" {
        return Err("Unknown action.".into());
    }
    let a = match p["integrationId"].as_str() {
        Some(id) => c.integrations.iter().find(|a| a.id == id),
        None => c.integrations.first(),
    }
    .ok_or("That integration isn't part of this widget.")?;
    let f = REGISTRY
        .extra
        .iter()
        .find(|((k, n), _)| *k == a.kind && *n == "thumbnail")
        .map(|(_, f)| *f)
        .ok_or("This integration can't show photos.")?;
    f(a.ctx.clone(), json!({ "assetId": p["assetId"] }))
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_photos_means_no_album() {
        assert_eq!(album_id("all"), None);
        assert_eq!(album_id("  "), None);
        assert_eq!(
            album_id("b2a1c6e0-0000-4000-8000-000000000000"),
            Some("b2a1c6e0-0000-4000-8000-000000000000")
        );
    }
}
