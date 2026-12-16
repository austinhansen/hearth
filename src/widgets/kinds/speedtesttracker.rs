//! The "speedtestTracker" widget: the latest speed test, averages, and the last 12 hours of
//! results. Ported from Homarr's speedtest-tracker widget. A dashboard that only partly
//! refreshed keeps what it got and carries an error too.

use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use serde_json::{Value, json};

use crate::integrations::{self, REGISTRY};
use crate::widgets::{
    IntegrationRef, Opt, PerIntegration, Registry, WidgetCtx, WidgetDef, to_value,
};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("speedtestTracker", "Speedtest Tracker", "stats")
            .describe("Your latest internet speed test, averages and recent results.")
            .integrations(&["speedtestTracker"])
            .size(2, 2)
            .min(1, 1)
            .refresh(60)
            .opt(Opt::switch("showLatestResult", "Show latest result", true))
            .opt(Opt::switch("showStats", "Show averages", true))
            .opt(Opt::switch(
                "showRecentResults",
                "Show recent results",
                true,
            ))
            .opt(Opt::switch("showPingGraph", "Show ping graph", true).when("showRecentResults")),
    );
    r.data.insert("speedtestTracker", |c| Box::pin(data(c)));
}

/// Shown beside what's left when part of a refresh failed.
const PARTIAL: &str =
    "Part of the speed test data couldn't be refreshed. Check that Speedtest Tracker is running.";

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    // Tests run minutes or hours apart, and Speedtest Tracker shares one API rate limit
    // between all clients.
    let mut results = each_extra(&c, "dashboard", Duration::from_secs(120)).await;
    flag_partial(&mut results);
    to_value(results)
}

/// A dashboard with `isPartial` keeps its data and gains an error, as in Homarr's router.
fn flag_partial(results: &mut [PerIntegration<Value>]) {
    for r in results {
        if r.data.as_ref().is_some_and(|d| d["isPartial"] == true) {
            r.error.get_or_insert_with(|| PARTIAL.into());
        }
    }
}

/// Like `WidgetCtx::each`, for an `extra` capability named `name` (no arguments).
pub(super) async fn each_extra(
    c: &WidgetCtx,
    name: &'static str,
    ttl: Duration,
) -> Vec<PerIntegration<Value>> {
    let futs = c.integrations.iter().map(|a| {
        let r = IntegrationRef {
            id: a.id.clone(),
            name: a.name.clone(),
            kind: a.kind.clone(),
            interact: a.interact,
        };
        let f = integrations::def(&a.kind).and_then(|d| REGISTRY.extra.get(&(d.kind, name)));
        let fut = f.map(|f| f(a.ctx.clone(), json!({})));
        let key = format!("{}:{}:{name}", a.id, a.kind);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_partial_dashboards() {
        let entry = |data: Option<Value>, error: Option<&str>| PerIntegration {
            integration: IntegrationRef {
                id: "a".into(),
                name: "A".into(),
                kind: "speedtestTracker".into(),
                interact: false,
            },
            data,
            error: error.map(str::to_string),
        };
        let mut results = vec![
            entry(Some(json!({ "stats": null, "isPartial": true })), None),
            entry(Some(json!({ "stats": null })), None),
            entry(None, Some("Timed out")),
        ];
        flag_partial(&mut results);
        assert_eq!(results[0].error.as_deref(), Some(PARTIAL));
        assert!(results[0].data.is_some());
        assert_eq!(results[1].error, None);
        assert_eq!(results[2].error.as_deref(), Some("Timed out"));
    }
}
