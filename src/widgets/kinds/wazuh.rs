//! The "wazuh" widget: a security overview with tabs for alert severity, alerts, timeline,
//! top lists, agents, vulnerabilities, file integrity and failed logins.
//! Ported from Homarr's widgets/src/wazuh and api/src/router/widgets/wazuh.ts.
//!
//! Homarr loads each tab on its own; here one load fetches every visible tab at once (each
//! cached for a minute, slow aggregations for five), and the renderer switches tabs locally.
//! Each tab carries its own error, so agents still show when the indexer isn't set up.

use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use serde_json::{Map, Value, json};

use crate::integrations::{self, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub const VIEWS: [(&str, &str); 8] = [
    ("overview", "Severity"),
    ("alerts", "Alerts"),
    ("timeline", "Timeline"),
    ("top", "Top lists"),
    ("agents", "Agents"),
    ("vulnerabilities", "Vulnerabilities"),
    ("fim", "File integrity"),
    ("authFailures", "Auth failures"),
];

const RANGES: [(&str, &str); 4] = [
    ("1h", "Last hour"),
    ("24h", "Last 24 hours"),
    ("7d", "Last 7 days"),
    ("30d", "Last 30 days"),
];

pub fn register(r: &mut Registry) {
    let all: Vec<&str> = VIEWS.iter().map(|(k, _)| *k).collect();
    r.add(
        WidgetDef::new("wazuh", "Wazuh", "shield")
            .describe("Alerts, agents, vulnerabilities, file integrity and failed logins from Wazuh.")
            .integrations(&["wazuh"])
            .max_integrations(1)
            .size(4, 3)
            .min(2, 2)
            .refresh(60)
            .opt(Opt::multi_select("visibleViews", "Visible tabs", &all, &VIEWS).help(
                "Only these tabs are offered in the tab switcher. With a single tab, the switcher is hidden.",
            ))
            .opt(Opt::select("view", "Tab shown first", "overview", &VIEWS))
            .opt(Opt::select("range", "Time range", "24h", &RANGES))
            .opt(Opt::number("minLevel", "Minimum rule level (timeline and top lists)", 0.0, 0.0, 16.0))
            // Severity tab
            .opt(Opt::switch("showTrend", "Show trend against the previous period", true))
            .opt(Opt::switch("showFooter", "Show footer", true))
            // Alerts tab
            .opt(
                Opt::number("alertsMinLevel", "Alerts: minimum rule level", 7.0, 0.0, 16.0)
                    .help("Wazuh levels: 0–6 low, 7–11 medium, 12–14 high, 15+ critical."),
            )
            .opt(Opt::number("alertsLimit", "Alerts: number of alerts", 25.0, 1.0, 100.0))
            .opt(Opt::switch("showMitre", "Show MITRE ATT&CK techniques", true))
            .opt(Opt::switch("showAgent", "Show agent", true))
            .opt(Opt::switch("showSourceIp", "Show source IP", true))
            .opt(Opt::switch("showRuleId", "Show rule ID", false))
            // Timeline tab
            .opt(Opt::select(
                "interval",
                "Interval",
                "auto",
                &[
                    ("auto", "Automatic"),
                    ("1m", "1 minute"),
                    ("5m", "5 minutes"),
                    ("15m", "15 minutes"),
                    ("30m", "30 minutes"),
                    ("1h", "1 hour"),
                    ("3h", "3 hours"),
                    ("6h", "6 hours"),
                    ("12h", "12 hours"),
                    ("1d", "1 day"),
                ],
            ))
            .opt(Opt::select("chartType", "Chart type", "area", &[("area", "Stacked area"), ("bar", "Stacked bars")]))
            .opt(
                Opt::select("yScale", "Y axis scale", "linear", &[("linear", "Linear"), ("sqrt", "Square root (makes rare severities visible)")])
                    .help("Square root keeps high and critical alerts visible next to thousands of low ones."),
            )
            .opt(Opt::switch("showLegend", "Show legend with totals", true))
            // Top lists tab
            .opt(Opt::select(
                "topKind",
                "Rank",
                "rules",
                &[
                    ("rules", "Top rules"),
                    ("agents", "Top agents by alerts"),
                    ("sourceIps", "Top source IPs"),
                    ("mitreTactics", "Top MITRE ATT&CK tactics"),
                    ("mitreTechniques", "Top MITRE ATT&CK techniques"),
                ],
            ))
            .opt(Opt::number("topLimit", "Top list entries", 8.0, 1.0, 50.0))
            .opt(Opt::switch("showBars", "Show bars", true))
            // Agents tab
            .opt(Opt::select(
                "agentStatusFilter",
                "Show agents",
                "all",
                &[
                    ("all", "All agents"),
                    ("active", "Active"),
                    ("disconnected", "Disconnected"),
                    ("inactive", "Not active (disconnected, never connected, pending)"),
                ],
            ))
            .opt(Opt::select(
                "agentSortBy",
                "Sort by",
                "status",
                &[
                    ("status", "Status"),
                    ("name", "Name"),
                    ("ip", "IP address"),
                    ("os", "Operating system"),
                    ("version", "Wazuh version"),
                    ("lastKeepAlive", "Last keepalive"),
                ],
            ))
            .opt(Opt::switch("showVersion", "Agents: show Wazuh version column", true))
            .opt(Opt::switch("showGroups", "Agents: show groups column", true))
            // Vulnerabilities tab
            .opt(Opt::select("cveOrder", "Rank CVEs by", "score", &[("score", "Highest score"), ("agents", "Most affected agents")]))
            .opt(Opt::select(
                "minSeverity",
                "CVE severity",
                "all",
                &[("all", "All severities"), ("medium", "Medium and above"), ("high", "High and above"), ("critical", "Critical only")],
            ))
            .opt(Opt::number("cveLimit", "Number of CVEs", 8.0, 1.0, 50.0))
            .opt(Opt::number("agentLimit", "Number of agents", 5.0, 1.0, 50.0))
            .opt(Opt::switch("showAgents", "Show most vulnerable agents", true))
            // File integrity tab
            .opt(Opt::select(
                "fimEvent",
                "Events",
                "all",
                &[("all", "All events"), ("added", "Added"), ("modified", "Modified"), ("deleted", "Deleted")],
            ))
            .opt(Opt::number("fimLimit", "File integrity events", 20.0, 1.0, 100.0))
            .opt(Opt::switch("includeRegistry", "Include Windows registry events", true))
            // Authentication failures tab
            .opt(Opt::number("authLimit", "Authentication failure agents", 6.0, 1.0, 25.0))
            .opt(Opt::switch("showSourceIps", "Show top source IPs", true))
            // The agents table's column layout
            .opts(Opt::table_layout()),
    );
    r.data.insert("wazuh", |c| Box::pin(data(c)));
}

/// Visible tabs in their canonical order; an empty or invalid selection means all of them.
pub fn visible_views(selected: &Value) -> Vec<&'static str> {
    let picked: Vec<&str> = selected
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let v: Vec<&'static str> = VIEWS
        .iter()
        .map(|(k, _)| *k)
        .filter(|k| picked.contains(k))
        .collect();
    if v.is_empty() {
        VIEWS.iter().map(|(k, _)| *k).collect()
    } else {
        v
    }
}

fn range_hours(range: &str) -> u64 {
    match range {
        "1h" => 1,
        "7d" => 168,
        "30d" => 720,
        _ => 24,
    }
}

/// The extra capability, its arguments and cache lifetime for one tab.
fn request(view: &str, o: &Value) -> (&'static str, Value, u64) {
    let range = o["range"].as_str().unwrap_or("24h");
    let slow = matches!(range, "7d" | "30d");
    match view {
        "alerts" => (
            "alerts",
            json!({ "minLevel": o["alertsMinLevel"], "limit": o["alertsLimit"], "hours": range_hours(range) }),
            60,
        ),
        "timeline" => (
            "timeline",
            json!({ "range": range, "interval": o["interval"], "minLevel": o["minLevel"] }),
            if slow { 300 } else { 60 },
        ),
        "top" => (
            "topList",
            json!({ "kind": o["topKind"], "range": range, "limit": o["topLimit"], "minLevel": o["minLevel"] }),
            60,
        ),
        "agents" => ("agents", json!({}), 60),
        "vulnerabilities" => (
            "vulnerabilities",
            json!({ "cveLimit": o["cveLimit"], "agentLimit": o["agentLimit"], "cveOrder": o["cveOrder"], "minSeverity": o["minSeverity"] }),
            300,
        ),
        "fim" => (
            "fim",
            json!({ "range": range, "event": o["fimEvent"], "limit": o["fimLimit"], "includeRegistry": o["includeRegistry"] }),
            60,
        ),
        "authFailures" => (
            "authFailures",
            json!({ "hours": range_hours(range), "limit": o["authLimit"] }),
            60,
        ),
        _ => ("summary", json!({ "range": range }), 60),
    }
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let views = visible_views(&c.options["visibleViews"]);
    let mut out = Vec::new();
    for a in &c.integrations {
        let integration =
            json!({ "id": a.id, "name": a.name, "kind": a.kind, "interact": a.interact });
        let futs = views.iter().map(|view| {
            let (name, args, ttl) = request(view, &c.options);
            let f = REGISTRY.extra.get(&(a.kind.as_str(), name)).copied();
            let key = format!("{}:wazuh:{name}:{args}", a.id);
            let ctx = a.ctx.clone();
            async move {
                let res = match f {
                    Some(f) => integrations::cached(key, Duration::from_secs(ttl), f(ctx, args))
                        .await
                        .map_err(|e| e.to_string()),
                    None => Err("This integration can't show this widget.".to_string()),
                };
                let v = match res {
                    Ok(d) => json!({ "data": d }),
                    Err(e) => json!({ "error": e }),
                };
                (view.to_string(), v)
            }
        });
        let results: Map<String, Value> = join_all(futs).await.into_iter().collect();
        let i = &a.ctx.integ;
        let ext = i.external_url.trim_end_matches('/');
        let dashboard =
            (!ext.is_empty() && ext != i.url.trim_end_matches('/') && ext.starts_with("http"))
                .then(|| ext.to_string());
        out.push(json!({ "integration": integration, "data": { "dashboardUrl": dashboard, "views": results } }));
    }
    to_value(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_views_keep_canonical_order_and_fall_back_to_all() {
        assert_eq!(
            visible_views(&json!(["agents", "overview", "bogus"])),
            vec!["overview", "agents"]
        );
        assert_eq!(visible_views(&json!([])).len(), 8);
    }

    #[test]
    fn tabs_map_to_capabilities() {
        let def = crate::widgets::REGISTRY.def("wazuh").unwrap();
        let o = def.resolve_options(&json!({ "range": "7d" }));
        let (name, args, ttl) = request("alerts", &o);
        assert_eq!((name, ttl), ("alerts", 60));
        assert_eq!(
            args,
            json!({ "minLevel": 7.0, "limit": 25.0, "hours": 168 })
        );
        assert_eq!(request("timeline", &o).2, 300);
        assert_eq!(request("overview", &o).0, "summary");
        for (view, _) in VIEWS {
            let (name, _, _) = request(view, &o);
            assert!(
                REGISTRY.extra.contains_key(&("wazuh", name)),
                "{view} has no capability"
            );
        }
    }
}
