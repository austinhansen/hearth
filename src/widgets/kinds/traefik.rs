//! The "traefik" widget: routers, services, middlewares and entry points across Traefik
//! instances, with their health. Ported from Homarr's traefik widget.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("traefik", "Traefik", "server")
            .describe("Routers, services, middlewares and entry points from Traefik, with errors and warnings.")
            .integrations(&["traefik"])
            .size(2, 2)
            .min(1, 1)
            .refresh(60)
            .opt(Opt::switch("showTcp", "Show TCP", true))
            .opt(Opt::switch("showUdp", "Show UDP", true))
            .opt(Opt::switch("showEntryPoints", "Show entry points", true)),
    );
    r.data.insert("traefik", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(super::speedtesttracker::each_extra(&c, "dashboard", Duration::from_secs(30)).await)
}
