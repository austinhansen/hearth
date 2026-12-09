//! The "mediaTranscoding" widget: Tdarr's workers, queue and library statistics.
//! Ported from Homarr's widgets/src/media-transcoding and api/router/widgets/media-transcoding.ts.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::REGISTRY;
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

/// How much of the queue to load; the widget pages through it in `queuePageSize` steps.
const QUEUE_WINDOW: u64 = 100;

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("mediaTranscoding", "Media transcoding", "film")
            .describe("Statistics, current queue and worker status of your media transcoding.")
            .integration_categories(&["mediaTranscoding"])
            .max_integrations(1)
            .size(1, 1)
            .refresh_interval(10)
            .opt(Opt::select(
                "defaultView",
                "Default view",
                "statistics",
                &[
                    ("workers", "Workers"),
                    ("queue", "Queue"),
                    ("statistics", "Statistics"),
                ],
            ))
            .opt(Opt::number(
                "queuePageSize",
                "Queue page size",
                10.0,
                1.0,
                30.0,
            )),
    );
    r.data.insert("mediaTranscoding", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let input = json!({ "pageOffset": 0, "pageSize": QUEUE_WINDOW });
    to_value(
        c.each(
            &REGISTRY.transcoding,
            "transcoding",
            Duration::from_secs(8),
            |f, ctx| f(ctx, input.clone()),
        )
        .await,
    )
}
