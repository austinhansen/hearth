//! The "thingport-models" widget: recently added, most viewed and most printed models, in tabs.
//! Ported from Homarr's widgets/src/thingport/models.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("thingport-models", "Thingport models", "image")
            .describe("Recently added, most viewed and most printed models from Thingport.")
            .integrations(&["thingport"])
            .max_integrations(1)
            .size(3, 3)
            .refresh(300)
            .opt(Opt::switch("showTitle", "Show the title", false))
            .opt(Opt::select(
                "defaultTab",
                "Default tab",
                "recentlyAdded",
                &[
                    ("recentlyAdded", "Recent"),
                    ("topViewed", "Top viewed"),
                    ("topPrinted", "Top printed"),
                ],
            ))
            .opt(Opt::number(
                "itemCount",
                "Number of models",
                10.0,
                1.0,
                50.0,
            ))
            .opt(Opt::switch("showThumbnails", "Show thumbnails", true))
            .opt(Opt::switch("openInNewTab", "Open links in a new tab", true)),
    );
    r.data.insert("thingport-models", |c| Box::pin(data(c)));
}

/// All three lists at once, so switching tabs needs no round trip.
async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let limit = c.opt_f64("itemCount").clamp(1.0, 50.0) as usize;
    let thumbs = c.opt_bool("showThumbnails");
    let args = json!({ "limit": limit, "thumbnails": thumbs });
    let key = format!("thingport:models:{limit}:{thumbs}");
    to_value(
        super::thingport_librarystats::extra(&c, "models", args, &key, Duration::from_secs(300))
            .await,
    )
}
