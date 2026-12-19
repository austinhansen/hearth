//! The "beszelSystemGrid" widget: a card for each Beszel system with its live metrics.
//! Ported from Homarr's widgets/src/beszel-system-grid. Cards open the system's charts.
//!
//! Also holds the helpers the other Beszel widgets share: running an `extra` capability on
//! every attached integration, and the options both the grid and the table use.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::{self, REGISTRY};
use crate::widgets::{
    IntegrationRef, Opt, PerIntegration, Registry, WidgetCtx, WidgetDef, to_value,
};

pub fn register(r: &mut Registry) {
    let mut def = WidgetDef::new("beszelSystemGrid", "Beszel systems (grid)", "server")
        .describe("A card for each system Beszel monitors, with its live metrics.")
        .integrations(&["beszel"])
        .size(1, 1)
        .refresh(30)
        .opt(status_filter())
        .opt(Opt::switch(
            "fahrenheit",
            "Temperature in Fahrenheit",
            false,
        ));
    for (key, label) in METRIC_OPTIONS {
        def = def.opt(Opt::switch(key, label, true));
    }
    r.add(def);
    r.data
        .insert("beszelSystemGrid", |c| Box::pin(systems_data(c)));
    r.actions.insert("beszelSystemGrid", |c, p| {
        Box::pin(super::beszelsystemstats::chart_action(c, p))
    });
}

/// Homarr's `beszelMetricOptionKeys`, with the labels from en.json.
pub const METRIC_OPTIONS: [(&str, &str); 11] = [
    ("showCpu", "Show CPU"),
    ("showMemory", "Show memory"),
    ("showDisk", "Show disk"),
    ("showGpu", "Show GPU"),
    ("showLoadAvg", "Show load average"),
    ("showNet", "Show network"),
    ("showTemp", "Show temperature"),
    ("showBattery", "Show battery"),
    ("showServices", "Show services"),
    ("showUptime", "Show uptime"),
    ("showAgent", "Show agent version"),
];

pub fn status_filter() -> Opt {
    Opt::select(
        "statusFilter",
        "Status filter",
        "all",
        &[
            ("all", "All systems"),
            ("up", "Up"),
            ("down", "Down"),
            ("paused", "Paused"),
        ],
    )
}

/// Run the Beszel `extra` capability `name` on every attached integration at once, caching
/// each result for `ttl`, in the per-integration shape the renderers expect.
pub async fn each_extra(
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
        let f = REGISTRY
            .extra
            .get(&("beszel", name))
            .filter(|_| a.kind == "beszel")
            .copied();
        let fut = f.map(|f| f(a.ctx.clone(), args.clone()));
        let key = format!("{}:beszel:{cache_key}", a.id);
        async move {
            let Some(fut) = fut else {
                return PerIntegration {
                    integration: r,
                    data: None,
                    error: Some("This integration can't show this widget.".into()),
                };
            };
            match integrations::cached::<Value, _>(key, ttl, fut).await {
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

pub async fn systems(c: &WidgetCtx) -> Vec<PerIntegration<Value>> {
    each_extra(
        c,
        "systems",
        Value::Null,
        "systems",
        Duration::from_secs(20),
    )
    .await
}

/// Systems from every integration, for the grid and the table: `{ systems, results }`, where
/// `systems` is filtered by the status option and sorted by name, and `results` carries each
/// integration's error, if any.
pub async fn systems_data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let results = to_value(systems(&c).await)?;
    let mut systems = filtered_systems(&results, c.opt_str("statusFilter"));
    for s in &mut systems {
        s["gpuApplicable"] = json!(gpu_applicable(s));
    }
    let errors: Vec<Value> = results
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| json!({ "integration": r["integration"], "error": r["error"] }))
        .collect();
    Ok(json!({ "systems": systems, "results": errors }))
}

/// Whether the system reported a GPU (Homarr's `isBeszelGpuMetricApplicable`), so the grid
/// shows its GPU row. Beszel summaries default a missing GPU to 0, so the value alone can't
/// tell "idle at 0%" from "no GPU"; the adapter's `reportedMetrics.gpu` can. Rows without it
/// (cached before it existed) fall back to the value being above zero.
pub fn gpu_applicable(system: &Value) -> bool {
    system["reportedMetrics"]["gpu"]
        .as_bool()
        .unwrap_or_else(|| system["gpu"].as_f64().is_some_and(|g| g > 0.0))
}

/// Systems from all integrations, each tagged with its integration, filtered by status and
/// sorted by name (Homarr's `useBeszelFilteredSystems`).
pub fn filtered_systems(results: &Value, status: &str) -> Vec<Value> {
    let mut out: Vec<Value> = results
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|r| {
            let integration = r["integration"].clone();
            r["data"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(move |mut s| {
                    s["rowKey"] = json!(format!(
                        "{}:{}",
                        integration["id"].as_str().unwrap_or(""),
                        s["id"].as_str().unwrap_or("")
                    ));
                    s["integrationName"] = integration["name"].clone();
                    s
                })
        })
        .filter(|s| status == "all" || s["status"] == status)
        .collect();
    out.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or("")
            .cmp(b["name"].as_str().unwrap_or(""))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_sorts_systems() {
        let results = json!([
            { "integration": { "id": "i1", "name": "Home" }, "data": [
                { "id": "a", "name": "web", "status": "up" },
                { "id": "b", "name": "db", "status": "down" }
            ]},
            { "integration": { "id": "i2", "name": "Lab" }, "error": "boom" }
        ]);
        let all = filtered_systems(&results, "all");
        assert_eq!(
            all.iter()
                .map(|s| s["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["db", "web"]
        );
        assert_eq!(all[0]["rowKey"], "i1:b");
        assert_eq!(all[0]["integrationName"], "Home");
        assert_eq!(filtered_systems(&results, "up").len(), 1);
    }

    /// Homarr's display.spec.ts cases for isBeszelGpuMetricApplicable.
    #[test]
    fn gpu_row_follows_reported_metrics() {
        let row = |gpu: f64, reported: Option<bool>| {
            let mut s = json!({ "gpu": gpu });
            if let Some(r) = reported {
                s["reportedMetrics"] = json!({ "sample": true, "cores": true, "gpu": r, "netBytes": true, "services": true });
            }
            s
        };
        // A GPU that reported exactly 0% stays visible.
        assert!(gpu_applicable(&row(0.0, Some(true))));
        assert!(gpu_applicable(&row(42.0, Some(true))));
        // A system that didn't report a GPU is hidden.
        assert!(!gpu_applicable(&row(0.0, Some(false))));
        // Rows without reportedMetrics fall back to the raw value.
        assert!(!gpu_applicable(&row(0.0, None)));
        assert!(gpu_applicable(&row(12.0, None)));
        let js = include_str!("../../../static/widgets/beszelsystemgrid.js");
        assert!(js.contains("[\"showGpu\", (s) => s.gpuApplicable,"));
    }

    #[test]
    fn registers() {
        let d = crate::widgets::REGISTRY.def("beszelSystemGrid").unwrap();
        assert_eq!(d.options.len(), 13);
    }
}
