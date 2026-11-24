//! The "uptimeKuma" widget: live status, heartbeats and uptime of the monitors on an Uptime
//! Kuma status page. Ported from Homarr's widgets/src/uptime-kuma and its widget router.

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
        WidgetDef::new("uptimeKuma", "Uptime Kuma", "stats")
            .describe("Live status, heartbeats and uptime of the monitors on an Uptime Kuma status page.")
            .integrations(&["uptimeKuma"])
            .size(2, 3)
            .min(1, 1)
            .refresh(30)
            .opt(Opt::text("statusPageSlug", "Status page slug", "").help(
                "The part after /status/ in the page address, such as homelab. Leave blank to use each integration's page.",
            ))
            .opt(Opt::switch("summaryOnly", "General status only", false)
                .help("Hide monitor rows and chips. Overrides Show summary."))
            .opt(Opt::switch("showSummary", "Show summary", true).help("Overall status, counts and averages."))
            .opt(Opt::switch("showIncidents", "Show incidents", true).help("Incidents and active maintenance."))
            .opt(Opt::switch("groupByStatusPageGroup", "Group monitors", false)
                .help("Use the groups defined on the status page."))
            .opt(Opt::switch("showOnlyProblems", "Only show issues", false).help("Hide monitors that are up."))
            .opt(Opt::select(
                "sortBy",
                "Sort monitors by",
                "status",
                &[
                    ("status", "Status, issues first"),
                    ("statusPage", "Status page order"),
                    ("name", "Name"),
                    ("uptime", "Uptime, lowest first"),
                ],
            ))
            .opt(Opt::switch("showHeartbeatBar", "Show heartbeat bar", true)
                .help("Recent checks as coloured bars, newest on the right."))
            .opt(Opt::switch("showUptime", "Show 24-hour uptime", true))
            .opt(Opt::switch("showResponseTime", "Show response time", true))
            .opt(Opt::switch("showCertificateExpiry", "Certificate warnings", true)
                .help("Flag certificates expiring within 14 days.")),
    );
    r.data.insert("uptimeKuma", |c| Box::pin(data(c)));
}

/// Homarr's slug rule: lowercase letters, digits and dashes (blank means the integration's own).
fn valid_slug(s: &str) -> bool {
    s.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let slug = c.opt_str("statusPageSlug").trim().to_lowercase();
    if !slug.is_empty() && !valid_slug(&slug) {
        return Err(
            "The status page slug can only have lowercase letters, digits, dashes and underscores."
                .into(),
        );
    }
    let args = if slug.is_empty() {
        json!({})
    } else {
        json!({ "statusPageSlug": slug })
    };
    let futs = c.integrations.iter().map(|a| {
        let r = IntegrationRef {
            id: a.id.clone(),
            name: a.name.clone(),
            kind: a.kind.clone(),
            interact: a.interact,
        };
        let f =
            integrations::def(&a.kind).and_then(|d| REGISTRY.extra.get(&(d.kind, "statusPage")));
        let fut = f.map(|f| f(a.ctx.clone(), args.clone()));
        let key = format!("{}:uptimeKuma:statusPage:{slug}", a.id);
        async move {
            let Some(fut) = fut else {
                return PerIntegration::<Value> {
                    integration: r,
                    data: None,
                    error: Some("This integration can't show this widget.".into()),
                };
            };
            match integrations::cached(key, Duration::from_secs(30), fut).await {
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
    to_value(join_all(futs).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert!(valid_slug("homelab-2"));
        assert!(!valid_slug("home lab"));
    }
}
