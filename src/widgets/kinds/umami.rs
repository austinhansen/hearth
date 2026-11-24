//! The "umami" widget: visitors, page views and events from Umami analytics, as a chart or a
//! list of top pages or referrers. Ported from Homarr's widgets/src/umami.
//!
//! Homarr picks the website and events from lists it loads from Umami. Hearth's options are
//! plain inputs, so the website is typed (its ID, name or domain) and the widget lists the
//! websites when none matches.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("umami", "Umami analytics", "stats")
            .describe("Visitor stats from your Umami analytics instance.")
            .integrations(&["umami"])
            .max_integrations(1)
            .size(4, 2)
            .refresh(60)
            .opt(
                Opt::text("websiteId", "Website", "").help(
                    "The website's ID, name or domain in Umami. Leave it empty to see the list.",
                ),
            )
            .opt(
                Opt::select(
                    "timeFrame",
                    "Time frame",
                    "24h",
                    &[
                        ("today", "Today"),
                        ("24h", "Last 24 hours"),
                        ("7d", "Last 7 days"),
                        ("30d", "Last 30 days"),
                        ("month", "This month"),
                        ("lastMonth", "Last month"),
                    ],
                )
                .help("The time period to show visitor data for."),
            )
            .opt(
                Opt::select(
                    "viewMode",
                    "View",
                    "chart",
                    &[
                        ("chart", "Chart"),
                        ("events", "Events chart"),
                        ("topPages", "Top pages"),
                        ("topReferrers", "Top referrers"),
                    ],
                )
                .help("What to show in the widget body."),
            )
            .opt(
                Opt::select(
                    "chartType",
                    "Chart type",
                    "bar",
                    &[("bar", "Bar chart"), ("sparkline", "Sparkline")],
                )
                .help("How the chart is drawn."),
            )
            .opt(
                Opt::select(
                    "chartStyle",
                    "Chart style",
                    "grouped",
                    &[("grouped", "Side by side"), ("overlay", "Overlay (subset)")],
                )
                .help("How an event sits beside visitors in the bar chart."),
            )
            .opt(
                Opt::text("eventName", "Event", "")
                    .help("In the chart view: also count this event."),
            )
            .opt(
                Opt::multi_text("eventNames", "Events")
                    .help("In the events chart view: the events to chart."),
            )
            .opt(
                Opt::number("topCount", "Items to show", 5.0, 1.0, 500.0)
                    .help("How many top pages or referrers to list (at most 500)."),
            ),
    );
    r.data.insert("umami", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let args = json!({
        "websiteId": c.opt_str("websiteId"),
        "timeFrame": c.opt_str("timeFrame"),
        "viewMode": c.opt_str("viewMode"),
        "eventName": c.opt_str("eventName"),
        "eventNames": c.options["eventNames"],
        "topCount": c.opt_f64("topCount"),
    });
    let key = format!("umami:{args}");
    to_value(
        super::thingport_librarystats::extra(&c, "widget", args, &key, Duration::from_secs(60))
            .await,
    )
}
