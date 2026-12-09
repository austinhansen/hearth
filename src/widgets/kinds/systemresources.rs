//! The "systemResources" widget: CPU, memory and network of the machine Hearth runs on.

use std::sync::Arc;

use serde_json::Value;

use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("systemResources", "System resources", "cpu")
            .describe("CPU, memory and network of the machine Hearth runs on.")
            .size(2, 2)
            .refresh_interval(10)
            .opt(Opt::multi_select(
                "visibleCharts",
                "Show",
                &["cpu", "memory", "network"],
                &[
                    ("cpu", "CPU"),
                    ("memory", "Memory"),
                    ("network", "Network"),
                    ("swap", "Swap"),
                    ("load", "Load average"),
                ],
            ))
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
            )),
    );
    r.data.insert("systemResources", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    c.st.machine
        .resources()
        .map(to_value)
        .ok_or_else(|| "Hearth can't read this machine's resources.".to_string())?
}
