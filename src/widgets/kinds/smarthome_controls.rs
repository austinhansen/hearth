//! The "smartHome-controls" widget: rooms and entities from Home Assistant or Homey, with
//! controls for lights, climate, covers, media, locks, alarms and more. Ported from Homarr's
//! widgets/src/smart-home/controls (options, blocks, selection) and the smartHome router.
//!
//! Blocks are strings as in Homarr: `entity:<entity id>` or `areas:<area id>,<area id>`,
//! optionally prefixed `live:<integration id>:` (Homarr's form). A bare entity ID such as
//! `light.kitchen` also works. The widget's action `{ op: "catalog" }` lists the integration's
//! rooms and entities so people can pick blocks while editing.
//!
//! With `layoutMode` set to `custom`, the widget shows the cards of `customLayout` instead
//! (Homarr's custom-layout; see [`layout`]). The automatic-mode options are hidden then, and
//! keep their values.
//!
//! This module also holds the helpers the other smart home widgets use.

pub mod layout;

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

// Each layout mode shows only its own options; switching modes keeps the other mode's values.
const CUSTOM: &str = "layoutMode=custom";
const AUTOMATIC: &str = "layoutMode!=custom";
const GROUPED: &str = "layoutMode!=custom&groupByDevice";
const GROUPED_PANEL: &str = "layoutMode!=custom&groupByDevice&presentation=controlPanel";

const LAYOUT_HELP: &str = "The cards as JSON, in Homarr's format (version 1). Cards sit on a 12 × 12 grid (x, y, w, h) and hold elements; each element has an id, a view (such as tile, value or graph) and an entityId. Leave an element's source empty to use this widget's integration. While editing, the widget lists the entity IDs you can use.";

/// Check the custom layout before the options are saved, and store it normalized.
fn clean(options: &mut Value) -> Result<(), String> {
    let raw = layout::from_option(&options["customLayout"])
        .map_err(|e| format!("The custom layout {e}."))?;
    let checked = layout::validate(&raw).map_err(|e| format!("Custom layout: {e}"))?;
    options["customLayout"] = serde_json::to_value(checked).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("smartHome-controls", "Smart home controls", "home")
            .describe("Monitor and control smart home rooms and entities.")
            .integration_categories(&["smartHomeServer"])
            .max_integrations(1)
            .size(2, 2)
            .refresh(10)
            .opt(Opt::select("layoutMode", "Layout", "automatic", &[("automatic", "Automatic"), ("custom", "Custom layout")]))
            .opt(Opt::json("customLayout", "Custom layout", "smartHomeLayout", layout::empty()).when(CUSTOM).help(LAYOUT_HELP))
            .opt(Opt::select("presentation", "Style", "entities", &[("entities", "Technical list"), ("controlPanel", "Control center")]).when(AUTOMATIC))
            .opt(Opt::text("title", "Title", "").help("Leave empty to use the room name."))
            .opt(Opt::multi_text("blocks", "Blocks").when(AUTOMATIC).help(
                "One per line: an entity ID such as light.kitchen, or areas: followed by room IDs, such as areas:kitchen,hallway. While editing, the widget lists the rooms and entities you can add.",
            ))
            .opt(
                Opt::multi_select("roomDomains", "Entity types in room blocks", &[], HA_DOMAINS)
                    .when(AUTOMATIC)
                    .help("Leave empty to include every type."),
            )
            .opt(Opt::multi_text("excludedEntityIds", "Hidden entities").when(AUTOMATIC).help("Never shown inside room blocks."))
            .opt(Opt::switch("groupByDevice", "Group by device", false).when(AUTOMATIC).help("Show one tile or row per device, with its other entities as readings."))
            .opt(
                Opt::select("readingOrder", "Device value order", "automatic", &[
                    ("automatic", "Automatic (controls and key values first)"),
                    ("manual", "Manual (order of the selected entities)"),
                ])
                .when(GROUPED)
                .help("Which values a device tile shows first, and keeps when space runs out."),
            )
            .opt(Opt::switch("showDeviceGraph", "Show trend graph", true).when(GROUPED_PANEL).help("Draw the last 24 hours of a device's key measurement behind its values."))
            .opt(Opt::switch("showDeviceKeyValue", "Show key value in header", false).when(GROUPED_PANEL).help("Repeat a device's main measurement next to its state, such as the power of a plug."))
            .opt(Opt::switch("showSummary", "Show summary", true).when(AUTOMATIC))
            .opt(Opt::switch("readOnly", "Read-only", false).help("Show states without allowing anyone to control devices from this widget."))
            .opt(Opt::select("controlSize", "Control size", "auto", &[("auto", "Automatic"), ("compact", "Compact"), ("large", "Large")]).when(AUTOMATIC))
            // A custom layout sets colors per card.
            .opt(Opt::select("palette", "Colors", "boring", &[("boring", "Boring"), ("colorful", "Colorful")]).when(AUTOMATIC)),
    );
    r.clean.insert("smartHome-controls", clean);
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
    if c.opt_str("layoutMode") == "custom" {
        return custom_data(&c, &integration_id).await;
    }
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

/// The history a custom layout's graphs need besides what [`live`] loads: the shared day for
/// default graphs, and each graph with its own window or several lines on its own.
#[derive(Clone, serde::Serialize)]
struct GraphPlan {
    shared: Vec<String>,
    /// (element id, its lines, hours)
    own: Vec<(String, Vec<String>, i64)>,
}

/// Samples per graph line (Homarr's GRAPH_SAMPLES).
const GRAPH_SAMPLES: usize = 48;

async fn graph_history(ctx: &Ctx, ids: &[String], hours: i64) -> Value {
    let key = format!(
        "{}:smarthome:history:{}:{hours}:{GRAPH_SAMPLES}",
        ctx.integ.id,
        ids.join(",")
    );
    let arg = json!({ "entityIds": ids, "hours": hours, "samples": GRAPH_SAMPLES });
    integrations::cached(key, Duration::from_secs(300), extra(ctx, "history", arg))
        .await
        .unwrap_or(json!([]))
}

/// [`live`] plus the custom layout's graph histories.
fn custom_live(
    f: fn(Ctx, String) -> BoxFut<Value>,
    ctx: Ctx,
    sel_json: String,
    plan: GraphPlan,
) -> BoxFut<Value> {
    Box::pin(async move {
        let mut out = live(f, ctx.clone(), sel_json).await?;
        let mut shared = Vec::new();
        // The history call takes 20 entities at a time.
        for chunk in plan.shared.chunks(HISTORY_LIMIT) {
            if let Value::Array(series) = graph_history(&ctx, chunk, 24).await {
                shared.extend(series);
            }
        }
        let mut own = serde_json::Map::new();
        for (element_id, ids, hours) in &plan.own {
            own.insert(element_id.clone(), graph_history(&ctx, ids, *hours).await);
        }
        out["graphHistory"] = json!(shared);
        out["ownGraphs"] = Value::Object(own);
        Ok(out)
    })
}

/// Data for a custom layout: the layout as read (broken entries dropped), and the live state
/// of every entity its cards show.
async fn custom_data(c: &WidgetCtx, integration_id: &str) -> Result<Value, String> {
    let mut l = layout::parse(&c.options["customLayout"]);
    l.fill_sources(integration_id);
    let entity_ids = l.entity_ids(integration_id);
    let plan = GraphPlan {
        shared: l.graph_entity_ids(integration_id),
        own: l
            .own_history_graphs(integration_id)
            .into_iter()
            .map(|e| {
                let hours = e.options.range.unwrap_or(layout::DEFAULT_GRAPH_RANGE);
                (e.id.clone(), e.graph_line_ids(), hours)
            })
            .collect(),
    };
    let layout_json = to_value(&l)?;
    if entity_ids.is_empty() {
        return Ok(json!({ "mode": "custom", "layout": layout_json, "results": [] }));
    }
    let selection = Selection {
        entity_ids,
        ..Selection::default()
    };
    let sel_json = serde_json::to_string(&selection).map_err(|e| e.to_string())?;
    let plan_json = serde_json::to_string(&plan).map_err(|e| e.to_string())?;
    let key = format!("smarthome:custom:{sel_json}:{plan_json}");
    let results = c
        .each(
            &REGISTRY.smart_home_state,
            &key,
            Duration::from_secs(5),
            |f, ctx| custom_live(*f, ctx, sel_json.clone(), plan.clone()),
        )
        .await;
    to_value(json!({ "mode": "custom", "layout": layout_json, "results": results }))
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
    fn cleans_the_custom_layout() {
        let mut o = json!({ "layoutMode": "custom", "customLayout": "" });
        clean(&mut o).unwrap();
        assert_eq!(o["customLayout"], layout::empty());

        let text = r#"{"version":1,"cards":[{"id":"a","x":8,"y":0,"w":6,"h":3,"extra":1,"elements":[
            {"id":"e","source":"","entityId":"light.a","view":"control"}]}]}"#;
        let mut o = json!({ "customLayout": text });
        clean(&mut o).unwrap();
        assert_eq!(o["customLayout"]["cards"][0]["w"], json!(4));
        assert!(o["customLayout"]["cards"][0].get("extra").is_none());

        let mut o = json!({ "customLayout": "{nope" });
        assert!(
            clean(&mut o)
                .unwrap_err()
                .starts_with("The custom layout isn't valid JSON")
        );
        let mut o = json!({ "customLayout": { "version": 1, "cards": [{ "id": "a", "x": 0, "y": 0, "w": 2, "h": 2,
            "elements": [{ "id": "e", "source": "", "entityId": "", "view": "poster" }] }] } });
        let e = clean(&mut o).unwrap_err();
        assert!(
            e.starts_with("Custom layout: Card 1, element 1: view must be one of"),
            "{e}"
        );
    }

    #[test]
    fn layout_options_follow_the_mode() {
        let r = &*crate::widgets::REGISTRY;
        let def = r.def("smartHome-controls").unwrap();
        let when = |k: &str| def.options.iter().find(|o| o.key == k).unwrap().when;
        assert_eq!(when("customLayout"), Some(CUSTOM));
        assert_eq!(when("blocks"), Some(AUTOMATIC));
        assert_eq!(when("title"), None);
        assert_eq!(when("readOnly"), None);
        assert_eq!(when("readingOrder"), Some(GROUPED));
        assert_eq!(when("showDeviceGraph"), Some(GROUPED_PANEL));
        assert_eq!(when("showDeviceKeyValue"), Some(GROUPED_PANEL));
        assert!(r.clean.contains_key("smartHome-controls"));
        let resolved = def.resolve_options(&json!({}));
        assert_eq!(resolved["layoutMode"], json!("automatic"));
        assert_eq!(resolved["customLayout"], layout::empty());
        assert_eq!(resolved["groupByDevice"], json!(false));
        assert_eq!(resolved["readingOrder"], json!("automatic"));
        assert_eq!(resolved["showDeviceGraph"], json!(true));
        assert_eq!(resolved["showDeviceKeyValue"], json!(false));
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
