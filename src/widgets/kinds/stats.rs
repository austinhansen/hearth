//! The "stats" widget: headline numbers from any integration that offers them. Like Homarr's
//! (packages/widgets/src/stats), people pick the metrics one by one in `entries`, each from
//! one attached integration, in their own order and under their own name. With no entries it
//! shows every metric of every attached integration, as it did before entries existed.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::integrations::{self, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

/// Homarr's limit on entries (statsEntriesSchema).
const MAX_ENTRIES: usize = 100;

/// One chosen metric (Homarr's statsEntrySchema).
#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub integration_id: String,
    pub metric: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub compact: bool,
}

fn clean(options: &mut Value) -> Result<(), String> {
    let raw = match &options["entries"] {
        Value::Null => json!([]),
        Value::String(s) if s.trim().is_empty() => json!([]),
        Value::String(s) => {
            serde_json::from_str(s).map_err(|e| format!("Metrics aren't valid JSON: {e}."))?
        }
        v => v.clone(),
    };
    let entries: Vec<Entry> = serde_json::from_value(raw).map_err(|e| format!("Metrics: {e}."))?;
    check_entries(&entries)?;
    options["entries"] = serde_json::to_value(entries).map_err(|e| e.to_string())?;
    Ok(())
}

fn check_entries(entries: &[Entry]) -> Result<(), String> {
    if entries.len() > MAX_ENTRIES {
        return Err(format!(
            "A stats widget shows at most {MAX_ENTRIES} metrics."
        ));
    }
    let mut ids = HashSet::new();
    for e in entries {
        let fields = [&e.id, &e.integration_id, &e.metric];
        if fields.iter().any(|f| f.is_empty() || f.len() > 128) || e.label.len() > 128 {
            return Err(
                "Each metric needs an id, an integration and a metric key (128 characters at most)."
                    .into(),
            );
        }
        if !ids.insert(e.id.as_str()) {
            return Err("Metric entry identifiers must be unique.".into());
        }
    }
    Ok(())
}

pub fn register(r: &mut Registry) {
    let mut def = WidgetDef::new("stats", "Stats", "stats")
        .describe("Headline numbers from your services: queues, streams, blocked queries…")
        .size(2, 1)
        .refresh(30)
        .opt(
            Opt::json("entries", "Metrics", "statsEntries", json!([]))
                .help("Pick the numbers to show. With none picked, every metric is shown."),
        )
        .opt(Opt::switch("table", "Show as a table", false))
        .opt(Opt::switch("rows", "Show as rows", false))
        .opt(Opt::switch(
            "plain",
            "Plain, without card backgrounds",
            false,
        ))
        .opt(Opt::switch("showIcon", "Show each service's icon", true))
        .opt(Opt::select(
            "spacing",
            "Spacing",
            "xs",
            &[("xs", "Extra small"), ("sm", "Small"), ("md", "Medium")],
        ))
        // Before entries, the layout was one select; still read when table and rows are off.
        .opt(
            Opt::select(
                "layout",
                "Layout",
                "tiles",
                &[("tiles", "Tiles"), ("rows", "Rows"), ("table", "Table")],
            )
            .hidden(),
        );
    // Every kind that registered a stats capability (computed after adapters register).
    def.integrations = integrations::defs::DEFS
        .iter()
        .filter(|d| REGISTRY.stats.contains_key(d.kind))
        .map(|d| d.kind)
        .collect();
    def.integrations_required = true;
    r.add(def);
    r.clean.insert("stats", clean);
    r.data.insert("stats", |c| Box::pin(data(c)));
}

/// Every metric of every attached integration: the browser picks the chosen entries out, and
/// the settings form uses the same answer as each integration's catalogue of metrics.
async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let results = c
        .each(
            &REGISTRY.stats,
            "stats",
            Duration::from_secs(20),
            |f, ctx| f(ctx),
        )
        .await;
    // Feeds the metric graph's history.
    super::metricgraph::record_all(&results);
    to_value(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_entries_into_homarrs_shape() {
        let mut o = json!({ "entries": [{ "id": "a", "integrationId": "i1", "metric": "cpu" }] });
        clean(&mut o).unwrap();
        assert_eq!(
            o["entries"],
            json!([{ "id": "a", "integrationId": "i1", "metric": "cpu", "label": "", "hidden": false, "compact": false }])
        );
        let mut empty = json!({ "entries": "" });
        clean(&mut empty).unwrap();
        assert_eq!(empty["entries"], json!([]));
        let mut missing = json!({});
        clean(&mut missing).unwrap();
        assert_eq!(missing["entries"], json!([]));
    }

    #[test]
    fn rejects_duplicate_or_incomplete_entries() {
        let mut dup = json!({ "entries": [
            { "id": "a", "integrationId": "i", "metric": "m" },
            { "id": "a", "integrationId": "i", "metric": "n" },
        ] });
        assert!(clean(&mut dup).is_err());
        let mut blank = json!({ "entries": [{ "id": "a", "integrationId": "", "metric": "m" }] });
        assert!(clean(&mut blank).is_err());
        let many: Vec<Value> = (0..=MAX_ENTRIES)
            .map(|i| json!({ "id": i.to_string(), "integrationId": "i", "metric": "m" }))
            .collect();
        assert!(clean(&mut json!({ "entries": many })).is_err());
    }
}
