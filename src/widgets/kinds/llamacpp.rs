//! The "llamacpp" widget: health, loaded model and generation speed of a llama.cpp server.
//! Ported from Homarr's widgets/src/llama-cpp.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("llamacpp", "llama.cpp", "cpu")
            .describe("Show the health, loaded model and generation speed of your local llama.cpp server.")
            .integrations(&["llamacpp"])
            .max_integrations(1)
            .size(1, 1)
            .refresh(5)
            .opt(Opt::switch("showModelInfo", "Show model info", true))
            .opt(Opt::switch("showContextUsage", "Show context usage", true))
            .opt(Opt::switch("showCacheHitRate", "Show cache hit rate", true))
            .opt(Opt::switch("showSpeedStats", "Show speed stats", true))
            .opt(Opt::switch("showRequests", "Show request load", true))
            .opt(Opt::switch("showTokenStats", "Show token totals", true))
            .opt(Opt::switch("showSpeculative", "Show speculative decoding", true)),
    );
    r.data.insert("llamacpp", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    // Short cache: the renderer derives the current request's speed between polls.
    to_value(super::coolify::each_extra(&c, "stats", Value::Null, Duration::from_secs(2)).await)
}
