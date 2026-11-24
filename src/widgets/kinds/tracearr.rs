//! The "tracearr" widget: streams, stats, rule violations and recent activity from Tracearr.
//! Ported from Homarr's widgets/src/tracearr and api/router/widgets/tracearr.ts.

use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use serde_json::Value;

use crate::integrations::{self, REGISTRY};
use crate::widgets::{
    IntegrationRef, Opt, PerIntegration, Registry, WidgetCtx, WidgetDef, to_value,
};

pub fn register(r: &mut Registry) {
    let def = WidgetDef::new("tracearr", "Tracearr", "tv")
        .describe("Media server monitoring with detailed stream and transcoding data.")
        .integrations(&["tracearr"])
        // Homarr gives this widget no default size, so it starts at one cell.
        .size(1, 1)
        .refresh(10)
        .opt(Opt::switch("showStreams", "Show active streams", true))
        .opt(Opt::switch("showStats", "Show stats summary", true))
        .opt(Opt::switch(
            "showRecentActivity",
            "Show recent activity",
            true,
        ))
        .opt(Opt::switch("showViolations", "Show violations", true));
    r.add(def);
    r.data.insert("tracearr", |c| Box::pin(data(c)));
}

/// Each attached integration's `extra` `name`, cached like `WidgetCtx::each`.
pub async fn each_extra(
    c: &WidgetCtx,
    name: &'static str,
    ttl: Duration,
) -> Vec<PerIntegration<Value>> {
    join_all(c.integrations.iter().map(|a| async move {
        let r = IntegrationRef {
            id: a.id.clone(),
            name: a.name.clone(),
            kind: a.kind.clone(),
            interact: a.interact,
        };
        let Some(f) = REGISTRY.extra.get(&(a.kind.as_str(), name)) else {
            return PerIntegration {
                integration: r,
                data: None,
                error: Some("This integration can't show this widget.".into()),
            };
        };
        match integrations::cached(
            format!("{}:extra:{name}", a.id),
            ttl,
            f(a.ctx.clone(), Value::Null),
        )
        .await
        {
            Ok(d) => PerIntegration {
                integration: r,
                data: Some(d),
                error: None,
            },
            Err(e) => PerIntegration {
                integration: r,
                data: None,
                error: Some(e.to_string()),
            },
        }
    }))
    .await
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(each_extra(&c, "dashboard", Duration::from_secs(8)).await)
}
