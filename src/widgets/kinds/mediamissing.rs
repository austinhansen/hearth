//! The "mediaMissing" widget: wanted episodes, films and books from the *arrs, and what's
//! in their download queue.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::REGISTRY;
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("mediaMissing", "Missing media", "film")
            .describe("Wanted episodes, films and books, and what's downloading for them.")
            .integration_categories(&["mediaOrganizer"])
            .size(2, 2)
            .refresh(120)
            .opt(Opt::select(
                "view",
                "Show",
                "missing",
                &[("missing", "Missing"), ("queue", "Queue")],
            ))
            .opt(Opt::number(
                "pageSize",
                "Items per service",
                10.0,
                1.0,
                50.0,
            )),
    );
    r.data.insert("mediaMissing", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let n = c.opt_f64("pageSize").clamp(1.0, 50.0) as usize;
    let ttl = Duration::from_secs(60);
    let out = if c.opt_str("view") == "queue" {
        serde_json::to_value(
            c.each(
                &REGISTRY.organizer_queue,
                &format!("queue:{n}"),
                ttl,
                |f, ctx| f(ctx, n),
            )
            .await,
        )
    } else {
        serde_json::to_value(
            c.each(
                &REGISTRY.organizer_missing,
                &format!("missing:{n}"),
                ttl,
                |f, ctx| f(ctx, n),
            )
            .await,
        )
    };
    Ok(json!({ "view": c.opt_str("view"), "results": out.map_err(|e| e.to_string())? }))
}
