//! The "mediaReleases" widget: what was added lately to Jellyfin, Emby and Plex. Ported from
//! Homarr's widgets/src/media-releases and api/router/widgets/media-release.ts.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::integrations::REGISTRY;
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    let def = WidgetDef::new("mediaReleases", "Media releases", "film")
        .describe("Display newly added media from your media servers.")
        .integrations(&["emby", "jellyfin", "plex"])
        // Homarr gives this widget no default size, so it starts at one cell.
        .size(1, 1)
        .refresh(300)
        .opt(Opt::select(
            "layout",
            "Layout",
            "backdrop",
            &[("backdrop", "Backdrop"), ("poster", "Poster")],
        ))
        .opt(Opt::switch(
            "showDescriptionTooltip",
            "Show description tooltip",
            true,
        ))
        .opt(Opt::switch("showType", "Show media type badge", true))
        .opt(Opt::switch("showSource", "Show source integration", true));
    r.add(def);
    r.data.insert("mediaReleases", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(
        c.each(
            &REGISTRY.media_releases,
            "mediaReleases",
            Duration::from_secs(300),
            |f, ctx| f(ctx),
        )
        .await,
    )
}
