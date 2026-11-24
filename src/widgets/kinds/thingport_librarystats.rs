//! The "thingport-libraryStats" widget: totals for a Thingport 3D model library, each linking
//! to its page. Ported from Homarr's widgets/src/thingport/library-stats.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::{self, REGISTRY};
use crate::widgets::{
    IntegrationRef, Opt, PerIntegration, Registry, WidgetCtx, WidgetDef, to_value,
};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("thingport-libraryStats", "Thingport library stats", "stats")
            .describe("Totals for your Thingport 3D model library.")
            .integrations(&["thingport"])
            .max_integrations(1)
            .size(2, 2)
            .refresh(300)
            .opt(Opt::switch("showTitle", "Show the title", false))
            .opt(Opt::switch("showModels", "Show models", true))
            .opt(Opt::switch("showCollections", "Show collections", true))
            .opt(Opt::switch("showCategories", "Show categories", true))
            .opt(Opt::switch("showAuthors", "Show authors", true))
            .opt(Opt::switch("openInNewTab", "Open links in a new tab", true)),
    );
    r.data
        .insert("thingport-libraryStats", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(
        extra(
            &c,
            "libraryStats",
            json!({}),
            "thingport:libraryStats",
            Duration::from_secs(300),
        )
        .await,
    )
}

/// Run the integration capability `extra[(kind, name)]` on each attached integration, cached
/// for `ttl`, in the `{ integration, data | error }` shape renderers expect. Shared by the
/// Thingport widgets.
pub async fn extra(
    c: &WidgetCtx,
    name: &'static str,
    args: Value,
    cache_key: &str,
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
        let key = format!("{}:{cache_key}", a.id);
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
    futures::future::join_all(futs).await
}
