//! The "stats" widget: headline numbers from any integration that offers them.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::integrations::{self, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    let mut def = WidgetDef::new("stats", "Stats", "stats")
        .describe("Headline numbers from your services: queues, streams, blocked queries…")
        .size(2, 1)
        .refresh(30)
        .opt(Opt::select(
            "layout",
            "Layout",
            "tiles",
            &[("tiles", "Tiles"), ("rows", "Rows"), ("table", "Table")],
        ))
        .opt(Opt::switch("showIcon", "Show each service's icon", true));
    // Every kind that registered a stats capability (computed after adapters register).
    def.integrations = integrations::defs::DEFS
        .iter()
        .filter(|d| REGISTRY.stats.contains_key(d.kind))
        .map(|d| d.kind)
        .collect();
    def.integrations_required = true;
    r.add(def);
    r.data.insert("stats", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(
        c.each(
            &REGISTRY.stats,
            "stats",
            Duration::from_secs(20),
            |f, ctx| f(ctx),
        )
        .await,
    )
}
