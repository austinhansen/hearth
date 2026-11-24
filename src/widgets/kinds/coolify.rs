//! The "coolify" widget: the health of Coolify instances at a glance: what needs attention,
//! running resources, projects and servers. Ported from Homarr's widgets/src/coolify.

use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use serde_json::Value;

use crate::integrations::{self, REGISTRY};
use crate::widgets::{
    IntegrationRef, Opt, PerIntegration, Registry, WidgetCtx, WidgetDef, to_value,
};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("coolify", "Coolify", "cloud")
            .describe("Coolify projects, resources and servers at a glance.")
            .integrations(&["coolify"])
            .size(1, 1)
            .refresh(30)
            .opt(Opt::switch("showServers", "Show servers", true))
            .opt(Opt::switch("showApplications", "Show applications", true))
            .opt(Opt::switch("showServices", "Show services", true)),
    );
    r.data.insert("coolify", |c| Box::pin(data(c)));
}

/// Run an integration's `extra` capability `name` on every attached integration at once,
/// cached for `ttl`, in the same per-integration shape as `WidgetCtx::each`.
pub async fn each_extra(
    c: &WidgetCtx,
    name: &'static str,
    args: Value,
    ttl: Duration,
) -> Vec<PerIntegration<Value>> {
    let futs = c.integrations.iter().map(|a| {
        let r = IntegrationRef {
            id: a.id.clone(),
            name: a.name.clone(),
            kind: a.kind.clone(),
            interact: a.interact,
        };
        let fut = REGISTRY
            .extra
            .get(&(a.kind.as_str(), name))
            .map(|f| f(a.ctx.clone(), args.clone()));
        let key = format!("{}:extra:{name}:{args}", a.id);
        async move {
            let Some(fut) = fut else {
                return PerIntegration {
                    integration: r,
                    data: None,
                    error: Some("This integration can't show this widget.".into()),
                };
            };
            match integrations::cached(key, ttl, fut).await {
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
        }
    });
    join_all(futs).await
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let mut out = each_extra(&c, "instanceInfo", Value::Null, Duration::from_secs(20)).await;
    // Links into the Coolify dashboard use the external address when one is set.
    for (p, a) in out.iter_mut().zip(&c.integrations) {
        if let Some(d) = &mut p.data {
            d["baseUrl"] = Value::String(a.ctx.external_url(""));
        }
    }
    to_value(out)
}
