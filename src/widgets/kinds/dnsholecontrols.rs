//! The "dnsHoleControls" widget: switch ad blocking off for a while, and back on.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::integrations::{DnsToggle, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("dnsHoleControls", "DNS blocking controls", "shield-off")
            .describe("Turn ad blocking off for a few minutes, or back on.")
            .integration_categories(&["dnsHole"])
            .size(2, 1)
            .refresh_interval(10)
            .opt(Opt::switch(
                "showToggleAllButtons",
                "Show buttons for all at once",
                true,
            ))
            .opt(
                Opt::switch("fillAvailableSpace", "Fill available space", false)
                    .help("Stretch the controls and their buttons to fill the widget."),
            ),
    );
    r.data.insert("dnsHoleControls", |c| {
        Box::pin(super::dnsholesummary::data(c))
    });
    r.actions
        .insert("dnsHoleControls", |c, p| Box::pin(action(c, p)));
}

async fn action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    let ids: Vec<String> = match p["integrationId"].as_str() {
        Some(id) => vec![id.to_string()],
        None => c.integrations.iter().map(|a| a.id.clone()).collect(),
    };
    let toggle = if p["enable"].as_bool().unwrap_or(true) {
        DnsToggle::Enable
    } else {
        DnsToggle::Disable {
            duration: p["duration"].as_u64().filter(|d| *d > 0),
        }
    };
    let mut errors = Vec::new();
    for id in ids {
        let a = c.for_action(&id)?;
        let Some(f) = REGISTRY.dns_toggle.get(a.kind.as_str()) else {
            continue;
        };
        if let Err(e) = f(a.ctx.clone(), toggle.clone()).await {
            errors.push(format!("{}: {e}", a.name));
        }
    }
    if errors.is_empty() {
        Ok(json!({ "ok": true }))
    } else {
        Err(errors.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::widgets::REGISTRY;

    #[test]
    fn fill_available_space_is_off_by_default() {
        let def = REGISTRY.def("dnsHoleControls").unwrap();
        let o = def.resolve_options(&json!({}));
        assert_eq!(o["fillAvailableSpace"], false);
        assert_eq!(o["showToggleAllButtons"], true);
        let o = def.resolve_options(&json!({ "fillAvailableSpace": true }));
        assert_eq!(o["fillAvailableSpace"], true);
    }
}
