//! The "wud" widget: how many containers What's Up Docker watches, and which have image
//! updates. Ported from Homarr's widgets/src/wud.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("wud", "What's Up Docker", "server")
            .describe("Show how many watched containers have updates available.")
            .integrations(&["wud"])
            .max_integrations(1)
            .size(1, 1)
            .refresh(300)
            .opt(Opt::switch("showTitle", "Show title", true))
            .opt(Opt::switch("showRing", "Show update ring", true))
            .opt(Opt::select(
                "layout",
                "Layout",
                "horizontal",
                &[("horizontal", "Horizontal"), ("vertical", "Vertical")],
            ))
            .opt(
                Opt::switch("showUpdateList", "Show container update list", false)
                    .help("Lists each watched container that has an image update."),
            ),
    );
    r.data.insert("wud", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(super::coolify::each_extra(&c, "stats", Value::Null, Duration::from_secs(60)).await)
}
