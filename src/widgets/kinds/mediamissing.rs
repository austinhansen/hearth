//! The "mediaMissing" widget: wanted episodes, films and books from the *arrs, and what's
//! in their download queue, as Missing and Queued tabs with their totals (Homarr's
//! media-missing widget and widgets/media-organizer.ts).

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::integrations::REGISTRY;
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

const PAGE_SIZES: [u64; 4] = [10, 20, 30, 50];

/// Options saved before the tabs: `view` (missing or queue) and a numeric `pageSize`.
fn migrate(o: &mut Map<String, Value>) {
    if let Some(view) = o.remove("view")
        && view.as_str() == Some("queue")
        && !o.contains_key("showMissing")
    {
        o.insert("showMissing".into(), json!(false));
        o.entry("showQueued").or_insert(json!(true));
    }
    if let Some(n) = o.get("pageSize").and_then(Value::as_f64) {
        o.insert("pageSize".into(), json!(page_size_choice(n).to_string()));
    }
}

/// The smallest page size choice that holds `n` items (the largest for more).
fn page_size_choice(n: f64) -> u64 {
    PAGE_SIZES
        .into_iter()
        .find(|&s| n <= s as f64)
        .unwrap_or(PAGE_SIZES[PAGE_SIZES.len() - 1])
}

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("mediaMissing", "Missing media", "film")
            .describe("Wanted episodes, films and books, and what's downloading for them.")
            .integration_categories(&["mediaOrganizer"])
            .size(2, 2)
            .refresh(120)
            .migrate(migrate)
            .opt(Opt::switch("showMissing", "Show missing items", true))
            .opt(Opt::switch("showQueued", "Show queued items", true))
            .opt(Opt::select(
                "pageSize",
                "Items per page",
                "10",
                &[("10", "10"), ("20", "20"), ("30", "30"), ("50", "50")],
            )),
    );
    r.data.insert("mediaMissing", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let n = c
        .opt_str("pageSize")
        .parse::<f64>()
        .map(page_size_choice)
        .unwrap_or(PAGE_SIZES[0]) as usize;
    let ttl = Duration::from_secs(60);
    let (show_missing, show_queued) = (c.opt_bool("showMissing"), c.opt_bool("showQueued"));
    let missing = async {
        if !show_missing {
            return Ok(Value::Null);
        }
        let r = c
            .each(
                &REGISTRY.organizer_missing,
                &format!("missing:{n}"),
                ttl,
                |f, ctx| f(ctx, n),
            )
            .await;
        serde_json::to_value(r)
    };
    let queued = async {
        if !show_queued {
            return Ok(Value::Null);
        }
        let r = c
            .each(
                &REGISTRY.organizer_queue,
                &format!("queue:{n}"),
                ttl,
                |f, ctx| f(ctx, n),
            )
            .await;
        serde_json::to_value(r)
    };
    let (missing, queued) = futures::join!(missing, queued);
    Ok(json!({
        "missing": missing.map_err(|e| e.to_string())?,
        "queued": queued.map_err(|e| e.to_string())?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::REGISTRY;

    #[test]
    fn old_view_and_page_size_migrate() {
        let def = REGISTRY.def("mediaMissing").unwrap();
        let o = def.resolve_options(&json!({ "view": "queue", "pageSize": 15 }));
        assert_eq!(
            o,
            json!({ "showMissing": false, "showQueued": true, "pageSize": "20" })
        );
        let o = def.resolve_options(&json!({ "view": "missing", "pageSize": 50 }));
        assert_eq!(
            o,
            json!({ "showMissing": true, "showQueued": true, "pageSize": "50" })
        );
        // Homarr's own keys pass through untouched.
        let o = def.resolve_options(
            &json!({ "showMissing": true, "showQueued": false, "pageSize": "30" }),
        );
        assert_eq!(
            o,
            json!({ "showMissing": true, "showQueued": false, "pageSize": "30" })
        );
        assert_eq!(page_size_choice(1.0), 10);
        assert_eq!(page_size_choice(99.0), 50);
    }
}
