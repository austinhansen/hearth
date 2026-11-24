//! The "ups" widget: battery, load and voltage of UPS devices on a NUT server (PeaNUT).
//! Ported from Homarr's ups widget.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::integrations::REGISTRY;
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("ups", "UPS", "plug")
            .describe("Battery, load and voltage of your UPS devices.")
            .integration_categories(&["ups"])
            .size(2, 2)
            .min(1, 1)
            .refresh(30)
            .opt(Opt::switch("showBattery", "Show battery", true))
            .opt(Opt::switch("showLoad", "Show load", true))
            .opt(Opt::switch("showVoltage", "Show voltage", true)),
    );
    r.data.insert("ups", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(
        c.each(&REGISTRY.ups, "ups", Duration::from_secs(20), |f, ctx| {
            f(ctx)
        })
        .await,
    )
}
