//! The "calendar" widget: upcoming releases and events from the *arrs, Home Assistant,
//! Nextcloud and iCal feeds.

use std::sync::Arc;
use std::time::Duration;

use chrono::{Datelike, Months, TimeZone, Utc};
use serde_json::Value;

use crate::integrations::{CalendarQuery, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("calendar", "Calendar", "calendar")
            .describe("Release dates and events in a month view.")
            .integration_categories(&["calendar"])
            .optional_integrations()
            .size(2, 2)
            .refresh(300)
            .opt(Opt::select(
                "viewMode",
                "View",
                "month",
                &[("month", "Month"), ("list", "Upcoming list")],
            ))
            .opt(Opt::switch("hideHeader", "Hide the month name", false))
            .opt(Opt::multi_select(
                "releaseType",
                "Radarr release types",
                &["inCinemas", "digitalRelease"],
                &[
                    ("inCinemas", "In cinemas"),
                    ("digitalRelease", "Digital"),
                    ("physicalRelease", "Physical"),
                ],
            ))
            .opt(Opt::number(
                "filterPastMonths",
                "Months back",
                2.0,
                0.0,
                12.0,
            ))
            .opt(Opt::number(
                "filterFutureMonths",
                "Months ahead",
                2.0,
                0.0,
                12.0,
            ))
            .opt(Opt::switch("showUnmonitored", "Include unmonitored", false)),
    );
    r.data.insert("calendar", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let now = Utc::now();
    let first = Utc
        .with_ymd_and_hms(now.year(), now.month(), 1, 0, 0, 0)
        .single()
        .unwrap_or(now);
    let start = first - Months::new(c.opt_f64("filterPastMonths").clamp(0.0, 12.0) as u32);
    let end = first + Months::new(c.opt_f64("filterFutureMonths").clamp(0.0, 12.0) as u32 + 1);
    let q = CalendarQuery {
        start,
        end,
        include_unmonitored: c.opt_bool("showUnmonitored"),
    };
    let key = format!(
        "calendar:{}:{}:{}",
        start.timestamp(),
        end.timestamp(),
        q.include_unmonitored
    );
    let mut out = c
        .each(
            &REGISTRY.calendar,
            &key,
            Duration::from_secs(300),
            |f, ctx| f(ctx, q.clone()),
        )
        .await;
    // Radarr events carry a release type; keep only the kinds chosen.
    let types: Vec<String> = c.options["releaseType"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    for p in &mut out {
        if let Some(events) = &mut p.data {
            events.retain(|e| e.release_type.as_ref().is_none_or(|t| types.contains(t)));
        }
    }
    to_value(out)
}
