//! The "speedtestTracker" widget: the latest speed test, averages, and the last day or week of
//! results. Ported from Homarr's speedtest-tracker widget. A dashboard that only partly
//! refreshed keeps what it got and carries an error too. When Speedtest Tracker restarts or is
//! busy, the last good dashboard stands in for up to 30 minutes, marked `isStale`, and a
//! partial refresh borrows the part it lacks from it.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures::future::join_all;
use serde_json::{Value, json};

use crate::integrations::{self, REGISTRY, Stale};
use crate::widgets::{
    IntegrationRef, Opt, PerIntegration, Registry, WidgetCtx, WidgetDef, to_value,
};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("speedtestTracker", "Speedtest Tracker", "stats")
            .describe(
                "Your latest internet speed test, averages and recent results. Open its details for the last day or week.",
            )
            .integrations(&["speedtestTracker"])
            .size(2, 2)
            .min(1, 1)
            .refresh(60)
            .opt(
                Opt::switch("showLatestResult", "Show latest result", true)
                    .help("Download, upload and ping of the latest completed test."),
            )
            .opt(Opt::switch("showStats", "Show averages", true))
            .opt(
                Opt::switch("showRecentResults", "Show recent results", true).help(
                    "Download and upload speeds of the last 24 hours, or of the latest 12 tests when fewer than two ran in that time.",
                ),
            )
            .opt(
                Opt::switch("showPingGraph", "Show ping graph", true)
                    .when("showRecentResults")
                    .help("A ping chart for the same tests, when there's room."),
            ),
    );
    r.data.insert("speedtestTracker", |c| Box::pin(data(c)));
}

/// Shown beside what's left when part of a refresh failed.
const PARTIAL: &str =
    "Part of the speed test data couldn't be refreshed. Check that Speedtest Tracker is running.";

/// Tests run minutes or hours apart, and Speedtest Tracker shares one API rate limit between
/// all clients. Older dashboards are flagged `isStale`.
const TTL: Duration = Duration::from_secs(120);
/// How long the last good dashboard stands in when a refresh fails (Homarr's
/// `staleIfErrorTtlMs`).
const KEEP_STALE: Duration = Duration::from_secs(30 * 60);

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let mut results = dashboards(&c).await;
    flag_partial(&mut results);
    to_value(results)
}

/// Each integration's dashboard, with `isStale` and `updatedAt` (milliseconds since the
/// epoch, of its oldest part) added. A stand-in for a failed refresh carries that error too.
async fn dashboards(c: &WidgetCtx) -> Vec<PerIntegration<Value>> {
    let futs = c.integrations.iter().map(|a| {
        let integration = IntegrationRef {
            id: a.id.clone(),
            name: a.name.clone(),
            kind: a.kind.clone(),
            interact: a.interact,
        };
        let f = integrations::def(&a.kind)
            .and_then(|d| REGISTRY.extra.get(&(d.kind, "dashboard")))
            .map(|f| f(a.ctx.clone(), json!({})));
        let key = format!("{}:{}:dashboard", a.id, a.kind);
        async move {
            let Some(fut) = f else {
                return PerIntegration {
                    integration,
                    data: None,
                    error: Some("This integration can't show this widget.".into()),
                };
            };
            let stale = Stale {
                keep: KEEP_STALE,
                merge: Some(merge_with_stale),
            };
            match integrations::cached_or_stale(key, TTL, stale, fut).await {
                Ok(f) => {
                    let mut data = f.value;
                    if let Some(o) = data.as_object_mut() {
                        let updated = SystemTime::now()
                            .checked_sub(f.age)
                            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                            .map_or(0, |d| d.as_millis() as u64);
                        o.insert("isStale".into(), json!(f.is_stale));
                        o.insert("updatedAt".into(), json!(updated));
                    }
                    PerIntegration {
                        integration,
                        data: Some(data),
                        error: f.refresh_error.map(|e| e.to_string()),
                    }
                }
                Err(e) => PerIntegration {
                    integration,
                    data: None,
                    error: Some(e.to_string()),
                },
            }
        }
    });
    join_all(futs).await
}

/// Homarr's `mergeWithStale`: a partial dashboard takes the part that failed (the stats, or
/// the latest and recent results) from the last good one. It stays `isPartial`, so the
/// widget still says part of the refresh failed.
fn merge_with_stale(fresh: &Value, last: &Value) -> Option<Value> {
    if fresh["isPartial"] != true {
        return None;
    }
    let has_results = |d: &Value| d["recentResults"].as_array().is_some_and(|r| !r.is_empty());
    let mut out = fresh.clone();
    if fresh["stats"].is_null() && !last["stats"].is_null() {
        out["stats"] = last["stats"].clone();
    } else if !has_results(fresh) && has_results(last) {
        out["latestResult"] = last["latestResult"].clone();
        out["recentResults"] = last["recentResults"].clone();
    } else {
        return None;
    }
    Some(out)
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

    #[test]
    fn partial_dashboards_borrow_the_missing_part() {
        let result = json!({ "id": 1, "status": "completed" });
        let last = json!({ "latestResult": result, "stats": { "total_results": 3 },
                           "recentResults": [result] });
        // Complete dashboards are used as they are.
        let full = json!({ "latestResult": null, "stats": null, "recentResults": [] });
        assert_eq!(merge_with_stale(&full, &last), None);
        // Stats failed: they come from the last dashboard, the fresh results stay.
        let newer = json!({ "id": 2, "status": "failed" });
        let no_stats = json!({ "latestResult": null, "stats": null, "recentResults": [newer],
                               "isPartial": true });
        let m = merge_with_stale(&no_stats, &last).unwrap();
        assert_eq!(m["stats"], last["stats"]);
        assert_eq!(m["recentResults"], json!([newer]));
        assert_eq!(m["isPartial"], true);
        // Results failed: the latest and recent results come from the last dashboard.
        let no_results = json!({ "latestResult": null, "stats": { "total_results": 4 },
                                 "recentResults": [], "isPartial": true });
        let m = merge_with_stale(&no_results, &last).unwrap();
        assert_eq!(m["stats"]["total_results"], 4);
        assert_eq!(m["latestResult"], result);
        assert_eq!(m["recentResults"], json!([result]));
        // Nothing to borrow.
        let empty = json!({ "latestResult": null, "stats": null, "recentResults": [] });
        assert_eq!(merge_with_stale(&no_results, &empty), None);
    }

    /// Instances combine in static/widgets/speedtesttracker.js. When only one reports bit
    /// averages (`avg_bits`), the other's byte average (`avg`) counts as `avg * 8` instead of
    /// being dropped (Homarr's mergeBandwidth), and the shown speed uses the same rule.
    #[test]
    fn renderer_merges_mixed_bit_and_byte_averages() {
        let js = include_str!("../../../static/widgets/speedtesttracker.js");
        assert!(js.contains("const averageBits = (b) => b.avg_bits ?? b.avg * 8;"));
        assert!(js.contains("avg_bits: avg(averageBits(x), averageBits(y)),"));
        assert!(js.contains("bitRate(averageBits(b))"));
        assert!(!js.contains("(x.avg_bits ?? y.avg_bits)"));
    }
}
