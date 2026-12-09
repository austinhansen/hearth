//! The "metricGraph" widget: up to four values from your integrations, graphed over time.
//! Ported from Homarr's metric-graph widget (packages/widgets/src/metric-graph and the
//! widgets/metric-graph.ts router).
//!
//! Stats metrics have no history at their source, so Hearth keeps one: every time stats are
//! fetched (by this widget or the Stats widget), their numeric values go into an in-memory
//! ring per integration and metric, kept for 24 hours. Smart home entities use Home
//! Assistant's own history, as the smart home controls' graphs do.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::integrations::{self, REGISTRY, Stat};
use crate::widgets::kinds::smarthome_controls::extra;
use crate::widgets::{Opt, PerIntegration, Registry, WidgetCtx, WidgetDef, to_value};

/// How long values are kept (Homarr's longest time range).
const KEEP_MS: i64 = 24 * 60 * 60 * 1000;
/// Values closer together than this are not recorded twice (several widgets may load the
/// same cached stats at once).
const MIN_GAP_MS: i64 = 10_000;
/// Points per graph (Homarr asks for 48).
const SAMPLES: usize = 48;
const MAX_ENTRIES: usize = 4;
const COLORS: &[&str] = &[
    "blue", "red", "yellow", "green", "violet", "orange", "cyan", "pink",
];

type Series = VecDeque<(i64, f64)>;
static HISTORY: LazyLock<Mutex<HashMap<(String, String), Series>>> =
    LazyLock::new(Default::default);

/// Remember the numeric values of an integration's stats, as of `now` (ms).
pub fn record(integration_id: &str, stats: &[Stat], now: i64) {
    let mut h = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
    for s in stats {
        let Some(v) = s
            .raw
            .as_ref()
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
        else {
            continue;
        };
        let series = h
            .entry((integration_id.to_string(), s.key.clone()))
            .or_default();
        if series.back().is_some_and(|(t, _)| now - t < MIN_GAP_MS) {
            continue;
        }
        series.push_back((now, v));
        while series.front().is_some_and(|(t, _)| now - t > KEEP_MS) {
            series.pop_front();
        }
    }
    // Drop series nothing has fed for a day (integrations removed, metrics renamed…).
    h.retain(|_, s| s.back().is_some_and(|(t, _)| now - t <= KEEP_MS));
}

/// Record every successful result of a stats load.
pub fn record_all(results: &[PerIntegration<Vec<Stat>>]) {
    let now = chrono::Utc::now().timestamp_millis();
    for r in results {
        if let Some(stats) = &r.data {
            record(&r.integration.id, stats, now);
        }
    }
}

/// `samples` evenly spaced points over the last `minutes` before `now`: the mean of the
/// values recorded in each step, or the last known value when none were (as Homarr's
/// bucketed history does), or null before the first value.
fn points(series: &[(i64, f64)], now: i64, minutes: i64, samples: usize) -> Vec<Value> {
    let start = now - minutes * 60_000;
    let step = (now - start) as f64 / (samples - 1) as f64;
    let mut cursor = 0;
    let mut current: Option<f64> = None;
    // Values before the window carry in as the starting value.
    while cursor < series.len() && series[cursor].0 < start {
        current = Some(series[cursor].1);
        cursor += 1;
    }
    (0..samples)
        .map(|i| {
            let time = (start as f64 + step * i as f64).round() as i64;
            let (mut sum, mut count) = (0.0, 0);
            while cursor < series.len() && series[cursor].0 <= time {
                sum += series[cursor].1;
                count += 1;
                cursor += 1;
            }
            if count > 0 {
                current = Some((sum / count as f64 * 100.0).round() / 100.0);
            }
            json!({ "time": time, "value": current })
        })
        .collect()
}

/// One graphed value (Homarr's metric graph entry).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub integration_id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default = "blue")]
    pub color: String,
    /// "stats" or "smartHome"
    pub source: String,
    /// The stats metric key, for `source: stats`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metric: Option<String>,
    /// The Home Assistant entity, for `source: smartHome`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
}

fn blue() -> String {
    "blue".into()
}

fn parse_entries(v: &Value) -> Result<Vec<Entry>, String> {
    let raw = match v {
        Value::Null => json!([]),
        Value::String(s) if s.trim().is_empty() => json!([]),
        Value::String(s) => {
            serde_json::from_str(s).map_err(|e| format!("Values aren't valid JSON: {e}."))?
        }
        v => v.clone(),
    };
    serde_json::from_value(raw).map_err(|e| format!("Values: {e}."))
}

fn clean(options: &mut Value) -> Result<(), String> {
    let entries = parse_entries(&options["entries"])?;
    if entries.len() > MAX_ENTRIES {
        return Err(format!(
            "A metric graph shows at most {MAX_ENTRIES} values."
        ));
    }
    let mut ids = HashSet::new();
    for e in &entries {
        if e.id.is_empty() || e.integration_id.is_empty() || e.label.len() > 128 {
            return Err("Each value needs an id and an integration.".into());
        }
        if !ids.insert(e.id.as_str()) {
            return Err("Value identifiers must be unique.".into());
        }
        if !COLORS.contains(&e.color.as_str()) {
            return Err(format!("Colour is one of: {}.", COLORS.join(", ")));
        }
        let ok = match e.source.as_str() {
            "stats" => e.metric.as_deref().is_some_and(|m| !m.is_empty()),
            "smartHome" => e.entity_id.as_deref().is_some_and(|m| m.contains('.')),
            _ => false,
        };
        if !ok {
            return Err(
                "Each value is a stats metric or a smart home entity (entity ID like sensor.kitchen)."
                    .into(),
            );
        }
    }
    options["entries"] = serde_json::to_value(entries).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn register(r: &mut Registry) {
    let mut def = WidgetDef::new("metricGraph", "Metric graph", "stats")
        .describe("Graph up to four values from your integrations, such as sensors or statistics, over time.")
        .size(3, 2)
        .refresh(30)
        .opt(
            Opt::json("entries", "Values", "metricGraphEntries", json!([]))
                .help("Up to four stats metrics or smart home entities."),
        )
        .opt(Opt::select("layout", "Layout", "cards", &[("cards", "Cards"), ("combined", "Combined")]))
        .opt(
            Opt::select(
                "cardLayout",
                "Card layout",
                "vertical",
                &[("vertical", "Vertical"), ("horizontal", "Horizontal"), ("grid", "Grid")],
            )
            .when("layout=cards"),
        )
        .opt(Opt::select(
            "timeRange",
            "Time range",
            "1h",
            &[("15m", "15 minutes"), ("1h", "1 hour"), ("6h", "6 hours"), ("24h", "24 hours")],
        ))
        .opt(Opt::switch("hasShadow", "Shadow", true))
        .opt(Opt::select(
            "labelDisplayMode",
            "Labels",
            "textWithIcon",
            &[
                ("textWithIcon", "Text and icon"),
                ("text", "Text"),
                ("icon", "Icon"),
                ("hidden", "Hidden"),
            ],
        ))
        .opt(Opt::number("refreshInterval", "Refresh every (seconds)", 30.0, 10.0, 3600.0));
    def.integrations = integrations::defs::DEFS
        .iter()
        .filter(|d| REGISTRY.stats.contains_key(d.kind))
        .map(|d| d.kind)
        .collect();
    def.integrations_required = true;
    r.add(def);
    r.clean.insert("metricGraph", clean);
    r.data.insert("metricGraph", |c| Box::pin(data(c)));
}

fn minutes(range: &str) -> i64 {
    match range {
        "15m" => 15,
        "6h" => 360,
        "24h" => 1440,
        _ => 60,
    }
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let entries = parse_entries(&c.options["entries"])?;
    let mins = minutes(c.opt_str("timeRange"));
    let now = chrono::Utc::now().timestamp_millis();

    // Stats: load them (the same cache the Stats widget uses), record, then read the history.
    let stats = if entries.iter().any(|e| e.source == "stats") {
        let r = c
            .each(
                &REGISTRY.stats,
                "stats",
                Duration::from_secs(20),
                |f, ctx| f(ctx),
            )
            .await;
        record_all(&r);
        r
    } else {
        Vec::new()
    };
    let history = HISTORY.lock().unwrap_or_else(|e| e.into_inner()).clone();

    let mut series = Vec::new();
    for e in &entries {
        let mut out = json!({ "id": e.id, "label": e.label, "color": e.color, "source": e.source,
            "integrationId": e.integration_id, "unit": "", "current": null, "points": [] });
        if e.source == "stats" {
            let key = e.metric.clone().unwrap_or_default();
            match stats.iter().find(|r| r.integration.id == e.integration_id) {
                None => out["error"] = json!("That integration isn't attached to this widget."),
                Some(r) => {
                    if let Some(err) = &r.error {
                        out["error"] = json!(err);
                    }
                    if let Some(s) = r.data.iter().flatten().find(|s| s.key == key) {
                        out["name"] = json!(s.label);
                        out["unit"] = json!(s.unit);
                        out["current"] = s.raw.clone().unwrap_or(Value::Null);
                    } else if r.error.is_none() {
                        out["error"] = json!("This integration doesn't offer that metric.");
                    }
                }
            }
            let recorded: Vec<(i64, f64)> = history
                .get(&(e.integration_id.clone(), key))
                .map(|s| s.iter().copied().collect())
                .unwrap_or_default();
            out["points"] = json!(points(&recorded, now, mins, SAMPLES));
        } else {
            smart_home(&c, e, mins, &mut out).await;
        }
        series.push(out);
    }
    to_value(json!({ "series": series, "updatedAt": now }))
}

/// A Home Assistant entity's history over the window; its newest point is its current value.
async fn smart_home(c: &WidgetCtx, e: &Entry, mins: i64, out: &mut Value) {
    let Some(a) = c.integrations.iter().find(|a| a.id == e.integration_id) else {
        out["error"] = json!("That integration isn't attached to this widget.");
        return;
    };
    let id = e.entity_id.clone().unwrap_or_default();
    out["name"] = json!(id);
    // Home Assistant's history call works in whole hours: ask for enough samples over the
    // hour(s) to keep SAMPLES of them in a shorter window.
    let hours = (mins + 59) / 60;
    let samples = ((SAMPLES as i64 * hours * 60) / mins).clamp(2, 200);
    let key = format!("{}:metricgraph:history:{id}:{hours}:{samples}", a.id);
    let arg = json!({ "entityIds": [id], "hours": hours, "samples": samples });
    match integrations::cached(key, Duration::from_secs(60), extra(&a.ctx, "history", arg)).await {
        Ok(v) => {
            let start = chrono::Utc::now().timestamp_millis() - mins * 60_000;
            let pts: Vec<Value> = v[0]["points"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| p["time"].as_i64().unwrap_or(0) >= start)
                .cloned()
                .collect();
            out["current"] = pts
                .iter()
                .rev()
                .find(|p| !p["value"].is_null())
                .map_or(Value::Null, |p| p["value"].clone());
            out["points"] = json!(pts);
        }
        Err(err) => out["error"] = json!(err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrations::metric;

    #[test]
    fn records_and_buckets_values() {
        let id = "test-metricgraph-record";
        let t0 = 1_000_000_000;
        record(id, &[metric("cpu", "CPU", "percent", Some(10.0))], t0);
        // Too soon after the last value: skipped.
        record(
            id,
            &[metric("cpu", "CPU", "percent", Some(99.0))],
            t0 + 1_000,
        );
        record(
            id,
            &[metric("cpu", "CPU", "percent", Some(30.0))],
            t0 + 60_000,
        );
        // Text and unknown values aren't recorded.
        record(id, &[crate::integrations::stat("Name", "x")], t0 + 60_000);
        let h = HISTORY.lock().unwrap();
        let s: Vec<_> = h[&(id.to_string(), "cpu".to_string())]
            .iter()
            .copied()
            .collect();
        assert_eq!(s, [(t0, 10.0), (t0 + 60_000, 30.0)]);
        assert!(!h.contains_key(&(id.to_string(), "name".to_string())));
        drop(h);

        let p = points(&s, t0 + 120_000, 2, 3);
        let values: Vec<Value> = p.iter().map(|p| p["value"].clone()).collect();
        // Window t0..t0+120s in three steps: 10 at t0, 30 at t0+60s, carried to the end.
        assert_eq!(values, [json!(10.0), json!(30.0), json!(30.0)]);
        // Before any value: null.
        let early = points(&s, t0 - 1, 1, 2);
        assert!(early.iter().all(|p| p["value"].is_null()));
    }

    #[test]
    fn old_values_are_dropped() {
        let id = "test-metricgraph-old";
        record(id, &[metric("m", "M", "count", Some(1.0))], 0);
        record(
            id,
            &[metric("m", "M", "count", Some(2.0))],
            KEEP_MS + 20_000,
        );
        let h = HISTORY.lock().unwrap();
        assert_eq!(h[&(id.to_string(), "m".to_string())].len(), 1);
    }

    #[test]
    fn cleans_entries() {
        let mut o = json!({ "entries": [
            { "id": "a", "integrationId": "i", "source": "stats", "metric": "cpu" },
            { "id": "b", "integrationId": "h", "source": "smartHome", "entityId": "sensor.t", "color": "red" },
        ] });
        clean(&mut o).unwrap();
        assert_eq!(o["entries"][0]["color"], "blue");
        assert_eq!(o["entries"][1]["entityId"], "sensor.t");
        let five: Vec<Value> = (0..5)
            .map(|i| json!({ "id": i.to_string(), "integrationId": "i", "source": "stats", "metric": "m" }))
            .collect();
        assert!(clean(&mut json!({ "entries": five })).is_err());
        let bad_color = json!({ "entries": [{ "id": "a", "integrationId": "i", "source": "stats", "metric": "m", "color": "teal" }] });
        assert!(clean(&mut bad_color.clone()).is_err());
        let no_metric =
            json!({ "entries": [{ "id": "a", "integrationId": "i", "source": "stats" }] });
        assert!(clean(&mut no_metric.clone()).is_err());
    }
}
