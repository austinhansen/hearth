//! The "smartHome-executeAutomation" widget: run an automation with one click. Ported from
//! Homarr's widgets/src/smart-home/execute-automation and the smartHome router
//! (executeAutomation).

use std::sync::Arc;

use serde_json::{Value, json};

use super::smarthome_controls::{extra, run_action};
use crate::integrations::adapters::homeassistant::smart::valid_entity_id;
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("smartHome-executeAutomation", "Execute automation", "play")
            .describe("Trigger an automation with one click.")
            .integration_categories(&["smartHomeServer"])
            .max_integrations(1)
            .size(1, 1)
            .refresh(300)
            .opt(Opt::text("displayName", "Display name", ""))
            .opt(Opt::text("automationId", "Automation ID", "").help("For example automation.morning. While editing, the widget lists the automations you can pick.")),
    );
    r.data
        .insert("smartHome-executeAutomation", |c| Box::pin(data(c)));
    r.actions
        .insert("smartHome-executeAutomation", |c, p| Box::pin(action(c, p)));
}

/// No service call: just whether this viewer may run the automation.
async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let list: Vec<Value> = c
        .integrations
        .iter()
        .map(|a| json!({ "id": a.id, "name": a.name, "interact": a.interact }))
        .collect();
    Ok(json!({ "integrations": list }))
}

/// Automation IDs look like `automation.morning`.
pub fn valid_automation_id(id: &str) -> bool {
    id.starts_with("automation.") && valid_entity_id(id)
}

async fn action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    if p["op"] == "catalog" {
        let a = c
            .integrations
            .first()
            .ok_or("Choose an integration in this item's settings.")?;
        return extra(&a.ctx, "catalog", Value::Null)
            .await
            .map_err(|e| e.to_string());
    }
    let id = c.opt_str("automationId").trim().to_string();
    if !valid_automation_id(&id) {
        return Err("Expected an automation ID such as automation.morning.".into());
    }
    run_action(
        &c,
        p["integrationId"].as_str(),
        &id,
        json!({ "type": "trigger" }),
    )
    .await?;
    Ok(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn checks_automation_ids() {
        assert!(super::valid_automation_id("automation.morning"));
        assert!(!super::valid_automation_id("script.morning"));
        assert!(!super::valid_automation_id("automation."));
    }
}
