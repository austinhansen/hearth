//! The "smartHome-controls" widget: rooms and entities from Home Assistant or Homey, with
//! controls for lights, climate, covers, media, locks, alarms and more. Ported from Homarr's
//! widgets/src/smart-home/controls (options, blocks, selection) and the smartHome router.
//!
//! Blocks are strings as in Homarr: `entity:<entity id>` or `areas:<area id>,<area id>`,
//! optionally prefixed `live:<integration id>:` (Homarr's form). A bare entity ID such as
//! `light.kitchen` also works. The widget's action `{ op: "catalog" }` lists the integration's
//! rooms and entities so people can pick blocks while editing.
//!
//! This module also holds the helpers the other smart home widgets use.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::adapters::homeassistant::smart::{Selection, valid_entity_id};
use crate::integrations::{self, BoxFut, Ctx, R, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

/// Entity types Homarr offers for room blocks (types.ts haDomains).
pub const HA_DOMAINS: &[(&str, &str)] = &[
    ("light", "Lights"),
    ("switch", "Switches"),
    ("fan", "Fans"),
    ("climate", "Climate"),
    ("humidifier", "Humidifiers"),
    ("cover", "Covers"),
    ("valve", "Valves"),
    ("lock", "Locks"),
    ("alarm_control_panel", "Alarm panels"),
    ("media_player", "Media players"),
    ("camera", "Cameras"),
    ("vacuum", "Vacuums"),
    ("scene", "Scenes"),
    ("script", "Scripts"),
    ("automation", "Automations"),
    ("button", "Buttons"),
    ("input_boolean", "Toggle helpers"),
    ("input_select", "Dropdown helpers"),
    ("person", "People"),
    ("binary_sensor", "Binary sensors"),
    ("sensor", "Sensors"),
    ("weather", "Weather"),
    ("sun", "Sun"),
    ("update", "Updates"),
];

const HISTORY_LIMIT: usize = 20;

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("smartHome-controls", "Smart home controls", "home")
            .describe("Monitor and control smart home rooms and entities.")
            .integration_categories(&["smartHomeServer"])
            .max_integrations(1)
            .size(2, 2)
            .refresh(10)
            .opt(Opt::select("presentation", "Style", "entities", &[("entities", "Technical list"), ("controlPanel", "Control center")]))
            .opt(Opt::text("title", "Title", "").help("Leave empty to use the room name."))
            .opt(Opt::multi_text("blocks", "Blocks").help(
                "One per line: an entity ID such as light.kitchen, or areas: followed by room IDs, such as areas:kitchen,hallway. While editing, the widget lists the rooms and entities you can add.",
            ))
            .opt(
                Opt::multi_select("roomDomains", "Entity types in room blocks", &[], HA_DOMAINS)
                    .help("Leave empty to include every type."),
            )
            .opt(Opt::multi_text("excludedEntityIds", "Hidden entities").help("Never shown inside room blocks."))
            .opt(Opt::switch("showSummary", "Show summary", true))
            .opt(Opt::switch("readOnly", "Read-only", false).help("Show states without allowing anyone to control devices from this widget."))
            .opt(Opt::select("controlSize", "Control size", "auto", &[("auto", "Automatic"), ("compact", "Compact"), ("large", "Large")]))
            .opt(Opt::select("palette", "Colors", "boring", &[("boring", "Boring"), ("colorful", "Colorful")])),
    );
    r.data.insert("smartHome-controls", |c| Box::pin(data(c)));
    r.actions
        .insert("smartHome-controls", |c, p| Box::pin(action(c, p)));
}

// --- blocks and selection ------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Entity(String),
    Areas(Vec<String>),
}

/// Parse a block string; `None` for blocks that are malformed or belong to another
/// integration (Homarr's parseBlockId + source filter).
pub fn parse_block(id: &str, integration_id: &str) -> Option<Block> {
    let id = id.trim();
    let body = match id.strip_prefix("live:") {
        Some(rest) => {
            let (source, body) = rest.split_once(':')?;
            if source.is_empty() || source != integration_id {
                return None;
            }
            body
        }
        None => id,
    };
    if let Some(e) = body.strip_prefix("entity:") {
        return (!e.is_empty()).then(|| Block::Entity(e.to_string()));
    }
    if let Some(a) = body.strip_prefix("areas:") {
        let mut seen = HashSet::new();
        let areas: Vec<String> = a
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty() && seen.insert(s.to_string()))
            .map(str::to_string)
            .collect();
        return (!areas.is_empty()).then_some(Block::Areas(areas));
    }
    valid_entity_id(body).then(|| Block::Entity(body.to_string()))
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str())
        .map(str::to_string)
        .collect()
}

/// Homarr's toSelection: the entities and rooms the blocks name, room filters, exclusions.
/// `catalog_sensor_domains` are extra sensor-like domains found in the chosen rooms.
pub fn to_selection(
    blocks: &[Block],
    room_domains: &[String],
    excluded: &[String],
    catalog_sensor_domains: &[String],
) -> Result<Selection, String> {
    let mut entity_ids = BTreeSet::new();
    let mut area_ids = BTreeSet::new();
    for b in blocks {
        match b {
            Block::Entity(e) if valid_entity_id(e) => {
                entity_ids.insert(e.clone());
            }
            Block::Areas(a) => area_ids.extend(a.iter().cloned()),
            _ => {}
        }
    }
    let exclusions: BTreeSet<String> = excluded
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let limit = "This selection is too large. Select at most 200 individual entities, 50 rooms and 400 exclusions per widget.";
    if entity_ids.len() > 200 || area_ids.len() > 50 || exclusions.len() > 400 {
        return Err(limit.into());
    }
    let mut domains: BTreeSet<String> = room_domains.iter().cloned().collect();
    if domains.contains("input_select") {
        domains.insert("select".into());
    }
    if domains.contains("button") {
        domains.insert("input_button".into());
    }
    if domains.contains("sensor") {
        domains.extend(catalog_sensor_domains.iter().cloned());
    }
    if domains.len() > 400 {
        return Err(limit.into());
    }
    Ok(Selection {
        entity_ids: entity_ids.into_iter().collect(),
        area_ids: area_ids.into_iter().collect(),
        domains: domains.into_iter().collect(),
        excluded_entity_ids: exclusions.into_iter().collect(),
    })
}

/// Domains Homarr shows as read-only sensors (anything not in its list, bar the aliases).
pub fn is_sensor_like_domain(domain: &str) -> bool {
    !HA_DOMAINS.iter().any(|(d, _)| *d == domain) && domain != "select" && domain != "input_button"
}

// --- integration helpers shared by the smart home widgets --------------------------------------

/// Run one of an integration's `extra` capabilities by name.
pub async fn extra(ctx: &Ctx, name: &'static str, arg: Value) -> R<Value> {
    let kind = integrations::def(ctx.kind())
        .map(|d| d.kind)
        .ok_or(integrations::Error::Unsupported)?;
    let f = REGISTRY
        .extra
        .get(&(kind, name))
        .ok_or(integrations::Error::Unsupported)?;
    f(ctx.clone(), arg).await
}

/// Snapshots of a selection for each attached integration, cached for a few seconds.
pub async fn snapshots(c: &WidgetCtx, sel: &Selection, ttl: Duration) -> Value {
    let sel_json = serde_json::to_string(sel).unwrap_or_default();
    let key = format!("smarthome:snapshot:{sel_json}");
    json!(
        c.each(&REGISTRY.smart_home_state, &key, ttl, |f, ctx| f(
            ctx,
            sel_json.clone()
        ))
        .await
    )
}

/// Run an action on an entity, if this viewer may control the integration.
pub async fn run_action(
    c: &WidgetCtx,
    integration_id: Option<&str>,
    entity_id: &str,
    action: Value,
) -> Result<Value, String> {
    let id = match integration_id {
        Some(id) => id.to_string(),
        None => c
            .integrations
            .first()
            .map(|a| a.id.clone())
            .ok_or("Choose an integration in this item's settings.")?,
    };
    let a = c.for_action(&id)?;
    let f = REGISTRY
        .smart_home_action
        .get(a.kind.as_str())
        .ok_or("This integration can't control devices.")?;
    let out = f(
        a.ctx.clone(),
        json!({ "entityId": entity_id, "action": action }),
    )
    .await
    .map_err(|e| e.to_string())?;
    integrations::invalidate(&a.id);
    Ok(out)
}

/// Snapshot plus 24 hours of history for measurement sensors and forecasts for weather
/// entities, as Homarr's live provider loads them.
fn live(f: fn(Ctx, String) -> BoxFut<Value>, ctx: Ctx, sel_json: String) -> BoxFut<Value> {
    Box::pin(async move {
        let snapshot = f(ctx.clone(), sel_json).await?;
        let entities = snapshot["entities"].as_array().cloned().unwrap_or_default();
        let mut history_ids: Vec<String> = entities
            .iter()
            .filter(|e| e["domain"] == "sensor" && e["stateClass"] == "measurement")
            .filter_map(|e| e["id"].as_str().map(str::to_string))
            .collect();
        history_ids.sort();
        history_ids.truncate(HISTORY_LIMIT);
        let history = if history_ids.is_empty() {
            json!([])
        } else {
            let key = format!(
                "{}:smarthome:history:{}",
                ctx.integ.id,
                history_ids.join(",")
            );
            let arg = json!({ "entityIds": history_ids, "hours": 24, "samples": 32 });
            integrations::cached(key, Duration::from_secs(300), extra(&ctx, "history", arg))
                .await
                .unwrap_or(json!([]))
        };
        let mut forecasts = serde_json::Map::new();
        for e in entities.iter().filter(|e| e["domain"] == "weather") {
            let id = e["id"].as_str().unwrap_or_default().to_string();
            let features = e["attributes"]["supportedFeatures"].as_f64().unwrap_or(0.0) as i64;
            let kind = if features & 1 != 0 {
                "daily"
            } else if features & 2 != 0 {
                "hourly"
            } else {
                forecasts.insert(id, json!({ "status": "unsupported" }));
                continue;
            };
            let key = format!("{}:smarthome:forecast:{id}:{kind}", ctx.integ.id);
            let res = integrations::cached(
                key,
                Duration::from_secs(300),
                extra(&ctx, "forecast", json!({ "entityId": id, "type": kind })),
            )
            .await;
            forecasts.insert(
                id,
                match res {
                    Ok(days) => json!({ "status": "ready", "type": kind, "days": days }),
                    Err(_) => json!({ "status": "error" }),
                },
            );
        }
        Ok(json!({ "snapshot": snapshot, "history": history, "forecasts": forecasts }))
    })
}

// --- data and actions ------------------------------------------------------------------------

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let Some(a) = c.integrations.first() else {
        return Ok(json!({ "blocks": [], "results": [] }));
    };
    let integration_id = a.id.clone();
    let block_ids = strings(&c.options["blocks"]);
    let blocks: Vec<Block> = block_ids
        .iter()
        .filter_map(|b| parse_block(b, &integration_id))
        .collect();
    let other_source = !block_ids.is_empty()
        && blocks.is_empty()
        && block_ids.iter().any(|b| b.starts_with("live:"));
    let block_json: Vec<Value> = blocks
        .iter()
        .map(|b| match b {
            Block::Entity(e) => json!({ "kind": "entity", "entityId": e }),
            Block::Areas(a) => json!({ "kind": "areas", "areaIds": a }),
        })
        .collect();
    let room_domains = strings(&c.options["roomDomains"]);
    let has_rooms = blocks.iter().any(|b| matches!(b, Block::Areas(_)));
    // Room blocks filtered to sensors also take every sensor-like domain found in those rooms.
    let mut sensor_domains = Vec::new();
    if has_rooms && room_domains.iter().any(|d| d == "sensor") {
        let rooms: HashSet<&str> = blocks
            .iter()
            .flat_map(|b| {
                if let Block::Areas(a) = b {
                    a.iter().map(String::as_str).collect()
                } else {
                    vec![]
                }
            })
            .collect();
        let key = format!("{}:smarthome:catalog", a.id);
        let catalog = integrations::cached(
            key,
            Duration::from_secs(60),
            extra(&a.ctx, "catalog", Value::Null),
        )
        .await
        .map_err(|e| e.to_string())?;
        sensor_domains = catalog["entities"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| e["areaId"].as_str().is_some_and(|a| rooms.contains(a)))
            .filter_map(|e| e["domain"].as_str())
            .filter(|d| is_sensor_like_domain(d))
            .map(str::to_string)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
    }
    let selection = match to_selection(
        &blocks,
        &room_domains,
        &strings(&c.options["excludedEntityIds"]),
        &sensor_domains,
    ) {
        Ok(s) => s,
        Err(e) => return Ok(json!({ "blocks": block_json, "results": [], "error": e })),
    };
    if selection.entity_ids.is_empty() && selection.area_ids.is_empty() {
        return Ok(json!({ "blocks": block_json, "results": [], "otherSource": other_source }));
    }
    let sel_json = serde_json::to_string(&selection).map_err(|e| e.to_string())?;
    let key = format!("smarthome:live:{sel_json}");
    let results = c
        .each(
            &REGISTRY.smart_home_state,
            &key,
            Duration::from_secs(5),
            |f, ctx| live(*f, ctx, sel_json.clone()),
        )
        .await;
    to_value(json!({ "blocks": block_json, "results": results, "otherSource": other_source }))
}

async fn action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    if p["op"] == "catalog" {
        // Reading the catalog needs only view access, like Homarr's catalog query.
        let a = c
            .integrations
            .first()
            .ok_or("Choose an integration in this item's settings.")?;
        return extra(&a.ctx, "catalog", Value::Null)
            .await
            .map_err(|e| e.to_string());
    }
    if c.opt_bool("readOnly") {
        return Err("This widget is read-only.".into());
    }
    let entity_id = p["entityId"]
        .as_str()
        .ok_or("Say which entity to control.")?;
    run_action(
        &c,
        p["integrationId"].as_str(),
        entity_id,
        p["action"].clone(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_blocks() {
        assert_eq!(
            parse_block("entity:light.kitchen", "i1"),
            Some(Block::Entity("light.kitchen".into()))
        );
        assert_eq!(
            parse_block("light.kitchen", "i1"),
            Some(Block::Entity("light.kitchen".into()))
        );
        assert_eq!(
            parse_block("areas:kitchen, hall,kitchen", "i1"),
            Some(Block::Areas(vec!["kitchen".into(), "hall".into()]))
        );
        assert_eq!(
            parse_block("live:i1:areas:kitchen", "i1"),
            Some(Block::Areas(vec!["kitchen".into()]))
        );
        assert_eq!(parse_block("live:other:areas:kitchen", "i1"), None);
        assert_eq!(parse_block("areas:", "i1"), None);
        assert_eq!(parse_block("nonsense", "i1"), None);
    }

    #[test]
    fn builds_selections() {
        let blocks = vec![
            Block::Entity("light.a".into()),
            Block::Areas(vec!["kitchen".into()]),
            Block::Entity("light.a".into()),
        ];
        let sel = to_selection(
            &blocks,
            &["input_select".into(), "sensor".into()],
            &["sensor.x".into()],
            &["sensor".into(), "co2signal".into()],
        )
        .unwrap();
        assert_eq!(sel.entity_ids, vec!["light.a"]);
        assert_eq!(sel.area_ids, vec!["kitchen"]);
        assert_eq!(
            sel.domains,
            vec!["co2signal", "input_select", "select", "sensor"]
        );
        assert_eq!(sel.excluded_entity_ids, vec!["sensor.x"]);
        let many: Vec<Block> = (0..51)
            .map(|i| Block::Areas(vec![format!("a{i}")]))
            .collect();
        assert!(to_selection(&many, &[], &[], &[]).is_err());
        assert!(is_sensor_like_domain("co2signal"));
        assert!(!is_sensor_like_domain("select"));
        assert!(!is_sensor_like_domain("light"));
    }
}
