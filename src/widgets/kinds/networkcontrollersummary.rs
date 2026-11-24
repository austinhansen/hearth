//! The "networkControllerSummary" widget: WAN, web, Wi-Fi and VPN health from a network
//! controller (UniFi). Ported from Homarr's network-controller/summary.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::integrations::REGISTRY;
use crate::widgets::{Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new(
            "networkControllerSummary",
            "Network controller summary",
            "globe",
        )
        .describe("WAN, web, Wi-Fi and VPN health from your network controller.")
        .integration_categories(&["networkController"])
        .size(2, 2)
        .min(1, 1)
        .refresh(60),
    );
    r.data
        .insert("networkControllerSummary", |c| Box::pin(data(c)));
}

/// Shared with "networkControllerStatus": one summary per controller.
pub async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(
        c.each(
            &REGISTRY.network_controller,
            "networkController",
            Duration::from_secs(30),
            |f, ctx| f(ctx),
        )
        .await,
    )
}
