//! The "vpn" widget: whether each VPN is up, and the public address it shows the world.
//! Ported from Homarr's vpn widget (Gluetun).

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::integrations::REGISTRY;
use crate::widgets::{Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("vpn", "VPN", "lock")
            .describe("Whether your VPN is running, and the address and location it shows.")
            .integration_categories(&["vpn"])
            .size(2, 1)
            .min(1, 1)
            .refresh(60),
    );
    r.data.insert("vpn", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(
        c.each(&REGISTRY.vpn, "vpn", Duration::from_secs(30), |f, ctx| {
            f(ctx)
        })
        .await,
    )
}
