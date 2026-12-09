//! The "firewall" widget: CPU, memory, version and interface traffic from firewalls
//! (OPNsense, pfSense). Ported from Homarr's firewall widget and its router.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::integrations::REGISTRY;
use crate::widgets::{Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("firewall", "Firewall", "shield")
            .describe("CPU, memory and interface traffic from your firewall.")
            .integration_categories(&["firewall"])
            .size(2, 2)
            .min(1, 1)
            .refresh_interval(10),
    );
    r.data.insert("firewall", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    // A short cache: each fresh call adds an interface sample, and rates need two.
    to_value(
        c.each(
            &REGISTRY.firewall,
            "firewall",
            Duration::from_secs(5),
            |f, ctx| f(ctx),
        )
        .await,
    )
}
