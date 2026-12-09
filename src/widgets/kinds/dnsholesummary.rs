//! The "dnsHoleSummary" widget: queries and blocking from Pi-hole, AdGuard Home, Technitium.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::integrations::REGISTRY;
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("dnsHoleSummary", "DNS blocking summary", "shield")
            .describe("Queries, blocked queries and blocklist size from your ad blocker.")
            .integration_categories(&["dnsHole"])
            .size(2, 2)
            .refresh_interval(10)
            .opt(Opt::switch(
                "usePiHoleColors",
                "Use Pi-hole's colours",
                true,
            ))
            .opt(Opt::select(
                "layout",
                "Layout",
                "grid",
                &[("grid", "Grid"), ("row", "Row"), ("column", "Column")],
            )),
    );
    r.data.insert("dnsHoleSummary", |c| Box::pin(data(c)));
}

pub async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(
        c.each(
            &REGISTRY.dns_summary,
            "dnsSummary",
            Duration::from_secs(15),
            |f, ctx| f(ctx),
        )
        .await,
    )
}
