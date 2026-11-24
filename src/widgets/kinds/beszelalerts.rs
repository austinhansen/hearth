//! The "beszelAlerts" widget: Beszel's alert rules, triggered first, and recent history.
//! Ported from Homarr's widgets/src/beszel-alerts and the getAlerts router.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

use super::beszelsystemgrid::each_extra;

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("beszelAlerts", "Beszel alerts", "bell")
            .describe("Beszel's alert rules, triggered ones first, and the latest alert history.")
            .integrations(&["beszel"])
            .size(1, 1)
            .refresh(30)
            .opt(Opt::switch("showHistory", "Show alert history", true))
            .opt(
                Opt::number("maxHistoryItems", "Max history items", 10.0, 1.0, 100.0)
                    .when("showHistory"),
            ),
    );
    r.data.insert("beszelAlerts", |c| Box::pin(data(c)));
}

fn args(c: &WidgetCtx) -> (bool, u64) {
    (
        c.opt_bool("showHistory"),
        c.opt_f64("maxHistoryItems").clamp(1.0, 100.0) as u64,
    )
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let (include_history, max) = args(&c);
    let args = json!({ "includeHistory": include_history, "maxHistoryItems": max });
    let key = format!("alerts:{include_history}:{max}");
    to_value(each_extra(&c, "alerts", args, &key, Duration::from_secs(20)).await)
}
