//! The "smartHome-entityState" widget: one entity's state, optionally toggled by a click.
//! Ported from Homarr's widgets/src/smart-home/entity-state and the smartHome router
//! (entityDetails and switchEntity).

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::smarthome_controls::{extra, run_action, snapshots};
use crate::integrations::adapters::homeassistant::smart::{Selection, valid_entity_id};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("smartHome-entityState", "Entity state", "home")
            .describe("Display the state of an entity and toggle it optionally.")
            .integration_categories(&["smartHomeServer"])
            .max_integrations(1)
            .size(1, 1)
            .refresh(10)
            .opt(Opt::text("entityId", "Entity ID", "").help("For example light.living_room. While editing, the widget lists the entities you can pick."))
            .opt(Opt::text("displayName", "Display name", ""))
            .opt(Opt::text("entityUnit", "Entity unit", ""))
            .opt(Opt::switch("clickable", "Clickable", false)),
    );
    r.data
        .insert("smartHome-entityState", |c| Box::pin(data(c)));
    r.actions
        .insert("smartHome-entityState", |c, p| Box::pin(action(c, p)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let id = c.opt_str("entityId").trim().to_string();
    if id.is_empty() {
        return Ok(json!({ "results": [] }));
    }
    if !valid_entity_id(&id) {
        return Err("Expected an entity ID such as light.living_room.".into());
    }
    let sel = Selection {
        entity_ids: vec![id],
        ..Default::default()
    };
    Ok(json!({ "results": snapshots(&c, &sel, Duration::from_secs(5)).await }))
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
    if !c.opt_bool("clickable") {
        return Err("This widget isn't clickable. Turn on Clickable in its settings.".into());
    }
    let id = c.opt_str("entityId").trim().to_string();
    // As in Homarr's switchEntity: locks need an explicit lock or unlock.
    if id.starts_with("lock.") {
        return Err("Locks can't be toggled from this widget.".into());
    }
    run_action(
        &c,
        p["integrationId"].as_str(),
        &id,
        json!({ "type": "toggle" }),
    )
    .await?;
    Ok(json!({ "ok": true }))
}
