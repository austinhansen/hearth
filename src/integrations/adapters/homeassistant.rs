//! Home Assistant: smart home entities and actions, calendars, persistent notifications and
//! entity stats. Ported from Homarr's homeassistant/homeassistant-integration.ts (with
//! -normalize, -actions and -connection) and interfaces/smart-home.
//!
//! Homarr keeps a pooled WebSocket open; Hearth opens a short session per request
//! (`ws::session`) and sends the same commands: `get_states`, the area/floor/device/entity
//! registries, `call_service`, `history/history_during_period`, `persistent_notification/get`.
//! Calendars and the connection test use the REST API, as in Homarr.
//!
//! The model shared with Homey (`smart`): `smart_home_state` takes a JSON-encoded
//! `SmartHomeEntitySelection` and returns a `SmartHomeSnapshot`; `smart_home_action` takes
//! `{ entityId, action: SmartHomeAction }`. Extras: `catalog`, `history`
//! (`{ entityIds, hours, samples }`), `forecast` (`{ entityId, type }`),
//! `dismissNotification` (`{ id }`) and `dismissNotifications` (`{ ids }`).

use std::collections::{HashMap, HashSet};

use reqwest::Method;
use serde_json::{Value, json};

use self::smart::{Action, Area, Entity, Selection};
use super::util::{opt_text, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "homeAssistant",
        AdapterAuth::Static(HttpAuth::Bearer("apiKey")),
    );
    r.test.insert("homeAssistant", |c| Box::pin(test(c)));
    r.calendar
        .insert("homeAssistant", |c, q| Box::pin(calendar(c, q)));
    r.notifications
        .insert("homeAssistant", |c| Box::pin(notifications(c)));
    r.smart_home_state
        .insert("homeAssistant", |c, s| Box::pin(snapshot_value(c, s)));
    r.smart_home_action
        .insert("homeAssistant", |c, v| Box::pin(action_value(c, v)));
    r.stats.insert("homeAssistant", |c| Box::pin(stats(c)));
    r.extra.insert(("homeAssistant", "catalog"), |c, _| {
        Box::pin(catalog_value(c))
    });
    r.extra.insert(("homeAssistant", "history"), |c, v| {
        Box::pin(history_value(c, v))
    });
    r.extra.insert(("homeAssistant", "forecast"), |c, v| {
        Box::pin(forecast_value(c, v))
    });
    r.extra
        .insert(("homeAssistant", "dismissNotification"), |c, v| {
            Box::pin(dismiss_notification(c, v))
        });
    r.extra
        .insert(("homeAssistant", "dismissNotifications"), |c, v| {
            Box::pin(dismiss_notifications(c, v))
        });
}

fn bearer(c: &Ctx, method: Method, path: &str) -> R<reqwest::RequestBuilder> {
    Ok(c.request(method, path).bearer_auth(c.secret("apiKey")?))
}

async fn test(c: Ctx) -> R<()> {
    c.ok(bearer(&c, Method::GET, "/api/config")?).await?;
    ws::session(&c, &[]).await.map(|_| ())
}

// --- REST: calendars ---------------------------------------------------------------------

async fn calendar(c: Ctx, q: CalendarQuery) -> R<Vec<CalendarEvent>> {
    let calendars: Value = c.json(bearer(&c, Method::GET, "/api/calendars")?).await?;
    let ids: Vec<String> = calendars
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|cal| opt_text(&cal["entity_id"]))
        .collect();
    let futs = ids.iter().map(|id| {
        let req = bearer(&c, Method::GET, &format!("/api/calendars/{id}"))
            .map(|r| r.query(&[("start", q.start.to_rfc3339()), ("end", q.end.to_rfc3339())]));
        let c = c.clone();
        async move { c.json::<Value>(req?).await }
    });
    let mut out = Vec::new();
    for events in futures::future::try_join_all(futs).await? {
        out.extend(
            events
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(map_calendar_event),
        );
    }
    Ok(out)
}

/// A moment is `{ date: "2026-01-02" }` (all day) or `{ dateTime: "…" }`.
fn calendar_moment(v: &Value) -> Option<(chrono::DateTime<chrono::Utc>, bool)> {
    if let Some(d) = v.get("date") {
        return super::util::date(d).map(|d| (d, true));
    }
    super::util::date(&v["dateTime"]).map(|d| (d, false))
}

fn map_calendar_event(e: &Value) -> Option<CalendarEvent> {
    let (start, all_day) = calendar_moment(&e["start"])?;
    let end = calendar_moment(&e["end"]).map(|(d, _)| d);
    Some(CalendarEvent {
        title: text(&e["summary"]),
        description: opt_text(&e["description"]),
        start_date: start,
        end_date: end,
        is_all_day: all_day,
        location: opt_text(&e["location"]),
        indicator_color: "#18bcf2".into(),
        ..Default::default()
    })
}

// --- notifications -------------------------------------------------------------------------

async fn notifications(c: Ctx) -> R<Vec<Notification>> {
    let res = ws::session(&c, &[json!({ "type": "persistent_notification/get" })]).await?;
    let list = res.into_iter().next().unwrap_or(Ok(Value::Null))?;
    Ok(map_notifications(&list, &c.external_url("/")))
}

fn map_notifications(list: &Value, href: &str) -> Vec<Notification> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| {
            let id = opt_text(&n["notification_id"])?;
            Some(Notification {
                id,
                revision: Some(revision(n)),
                time: super::util::date(&n["created_at"]),
                title: n["title"]
                    .as_str()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .unwrap_or("Home Assistant")
                    .to_string(),
                body: text(&n["message"]),
                href: Some(href.to_string()),
            })
        })
        .collect()
}

/// A fingerprint of the notification as Home Assistant sent it. Home Assistant reuses an ID
/// for a newer message, so the bulk deletion dismisses only notifications that haven't
/// changed since they were listed (Homarr's revision).
fn revision(n: &Value) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(n.to_string().as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn dismiss_command(id: &str) -> Value {
    json!({ "type": "call_service", "domain": "persistent_notification", "service": "dismiss", "service_data": { "notification_id": id } })
}

async fn dismiss_notification(c: Ctx, v: Value) -> R<Value> {
    let id = v["id"]
        .as_str()
        .ok_or_else(|| Error::Other("Say which notification to dismiss.".into()))?;
    let res = ws::session(&c, &[dismiss_command(id)]).await?;
    res.into_iter().next().unwrap_or(Ok(Value::Null))?;
    Ok(json!({ "ok": true }))
}

/// Dismiss several notifications over one session (`{ ids }` → `{ results }`, one outcome per
/// ID: "deleted", "refused" or "unconfirmed").
async fn dismiss_notifications(c: Ctx, v: Value) -> R<Value> {
    let ids: Vec<&str> = v["ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if ids.is_empty() {
        return Err(Error::Other("Say which notifications to dismiss.".into()));
    }
    let commands: Vec<Value> = ids.iter().map(|id| dismiss_command(id)).collect();
    let res = ws::session(&c, &commands).await;
    Ok(json!({ "results": dismissal_outcomes(ids.len(), &res) }))
}

/// Home Assistant refused a command it answered with `success: false`; anything else that
/// went wrong (a lost connection, a timeout, an odd answer) may still have dismissed it.
fn dismissal_outcomes(count: usize, res: &R<Vec<R<Value>>>) -> Vec<&'static str> {
    match res {
        Ok(results) => results
            .iter()
            .map(|r| match r {
                Ok(_) => "deleted",
                Err(Error::Other(_)) => "refused",
                Err(_) => "unconfirmed",
            })
            .collect(),
        Err(_) => vec!["unconfirmed"; count],
    }
}

// --- states and registry -------------------------------------------------------------------

/// What `get_states` and the registries give us, fetched over one session.
struct World {
    states: Vec<RawState>,
    registry: Option<Registry_>,
}

/// One row of `get_states` (or `/api/states`).
#[derive(Clone, Debug)]
pub struct RawState {
    pub entity_id: String,
    pub state: String,
    pub attributes: serde_json::Map<String, Value>,
    pub last_changed: i64,
    pub last_updated: i64,
    pub context_id: Option<String>,
}

fn ms(v: &Value) -> i64 {
    super::util::date(v)
        .map(|d| d.timestamp_millis())
        .unwrap_or(0)
}

pub fn parse_states(v: &Value) -> Vec<RawState> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            Some(RawState {
                entity_id: opt_text(&s["entity_id"])?,
                state: text(&s["state"]),
                attributes: s["attributes"].as_object().cloned().unwrap_or_default(),
                last_changed: ms(&s["last_changed"]),
                last_updated: ms(&s["last_updated"]),
                context_id: opt_text(&s["context"]["id"]),
            })
        })
        .collect()
}

#[derive(Default)]
struct Registry_ {
    areas: Vec<Area>,
    floors: Vec<Value>,
    device_areas: HashMap<String, Option<String>>,
    /// Device names by device ID (`name_by_user` before `name`).
    device_names: HashMap<String, String>,
    entries: HashMap<String, Lookup>,
}

#[derive(Clone, Debug, Default)]
pub struct Lookup {
    pub area_id: Option<String>,
    pub registry_name: Option<String>,
    pub registry_icon: Option<String>,
    pub hidden: bool,
    /// The device the entity belongs to, when the registry names one.
    pub device: Option<DeviceRef>,
}

/// An entity's device as the registry knows it (Homarr's EntityDeviceContext).
#[derive(Clone, Debug, Default)]
pub struct DeviceRef {
    pub id: String,
    pub name: String,
    /// Home Assistant's `has_entity_name`: the registry name is relative to the device.
    pub has_entity_name: bool,
}

/// The entity's own name within its device, as Home Assistant composes friendly names
/// ("<device> <entity>"); `None` when the entity is the device itself (Homarr's toEntityName).
pub fn entity_name_in_device(
    full_name: &str,
    device: &DeviceRef,
    registry_name: Option<&str>,
) -> Option<String> {
    if let Some(r) = registry_name.filter(|_| device.has_entity_name) {
        return Some(r.to_string());
    }
    if full_name == device.name {
        return None;
    }
    match full_name.strip_prefix(&format!("{} ", device.name)) {
        Some(rest) => Some(rest.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => Some(full_name.to_string()),
    }
}

impl Registry_ {
    fn lookup(&self, id: &str) -> Lookup {
        self.entries.get(id).cloned().unwrap_or_default()
    }
}

fn parse_registry(areas: &Value, floors: &Value, devices: &Value, entities: &Value) -> Registry_ {
    let mut r = Registry_ {
        areas: areas
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| {
                Some(Area {
                    id: opt_text(&a["area_id"])?,
                    name: text(&a["name"]),
                    floor_id: opt_text(&a["floor_id"]),
                    icon: opt_text(&a["icon"]),
                    temperature_entity_id: opt_text(&a["temperature_entity_id"]),
                    humidity_entity_id: opt_text(&a["humidity_entity_id"]),
                })
            })
            .collect(),
        floors: floors
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| {
                Some(json!({ "id": opt_text(&f["floor_id"])?, "name": text(&f["name"]), "level": f["level"].as_f64(), "icon": opt_text(&f["icon"]) }))
            })
            .collect(),
        ..Default::default()
    };
    for d in devices.as_array().into_iter().flatten() {
        if let Some(id) = opt_text(&d["id"]) {
            r.device_areas.insert(id.clone(), opt_text(&d["area_id"]));
            if let Some(name) = opt_text(&d["name_by_user"]).or_else(|| opt_text(&d["name"])) {
                r.device_names.insert(id, name);
            }
        }
    }
    for e in entities["entities"].as_array().into_iter().flatten() {
        let Some(id) = opt_text(&e["ei"]) else {
            continue;
        };
        let area_id = opt_text(&e["ai"]).or_else(|| {
            e["di"]
                .as_str()
                .and_then(|d| r.device_areas.get(d).cloned().flatten())
        });
        let device = e["di"].as_str().and_then(|d| {
            Some(DeviceRef {
                id: d.to_string(),
                name: r.device_names.get(d)?.clone(),
                has_entity_name: e["hn"] == true,
            })
        });
        r.entries.insert(
            id,
            Lookup {
                area_id,
                registry_name: opt_text(&e["en"]),
                registry_icon: opt_text(&e["ic"]),
                hidden: e["hb"] == true || !e["ec"].is_null(),
                device,
            },
        );
    }
    r
}

const REGISTRY_UNSUPPORTED: &[&str] = &["unknown_command", "unauthorized"];

async fn world(c: &Ctx, with_registry: bool) -> R<World> {
    let mut cmds = vec![json!({ "type": "get_states" })];
    if with_registry {
        cmds.extend([
            json!({ "type": "config/area_registry/list" }),
            json!({ "type": "config/floor_registry/list" }),
            json!({ "type": "config/device_registry/list" }),
            json!({ "type": "config/entity_registry/list_for_display" }),
        ]);
    }
    let mut res = ws::session(c, &cmds).await?.into_iter();
    let states = parse_states(&res.next().unwrap_or(Ok(Value::Null))?);
    if !with_registry {
        return Ok(World {
            states,
            registry: None,
        });
    }
    let areas = res.next().unwrap_or(Ok(Value::Null));
    // Older Home Assistant versions have no floors.
    let floors = res.next().unwrap_or(Ok(Value::Null)).or_else(|e| match &e {
        Error::Other(m) if m.starts_with("unknown_command") => Ok(json!([])),
        _ => Err(e),
    });
    let devices = res.next().unwrap_or(Ok(Value::Null));
    let entities = res.next().unwrap_or(Ok(Value::Null));
    let registry = match (areas, floors, devices, entities) {
        (Ok(a), Ok(f), Ok(d), Ok(e)) => Some(parse_registry(&a, &f, &d, &e)),
        // Tokens without admin rights can't read the registry: rooms are off, as in Homarr.
        (Err(Error::Other(m)), ..)
        | (_, _, Err(Error::Other(m)), _)
        | (.., Err(Error::Other(m)))
            if REGISTRY_UNSUPPORTED.iter().any(|code| m.starts_with(code)) =>
        {
            None
        }
        (a, f, d, e) => {
            a?;
            f?;
            d?;
            e?;
            None
        }
    };
    Ok(World { states, registry })
}

// --- normalization -------------------------------------------------------------------------

pub fn domain_of(id: &str) -> &str {
    id.split('.').next().unwrap_or(id)
}

/// Attributes builder: keeps only values that are present and of the right type.
#[derive(Default)]
pub struct Attrs(pub serde_json::Map<String, Value>);

impl Attrs {
    pub fn set(&mut self, key: &str, v: Option<Value>) {
        if let Some(v) = v {
            self.0.insert(key.to_string(), v);
        }
    }
}

fn a_num(v: &Value) -> Option<Value> {
    v.as_f64().filter(|n| n.is_finite()).map(|n| json!(n))
}
fn a_text(v: &Value) -> Option<Value> {
    v.as_str().filter(|s| !s.is_empty()).map(|s| json!(s))
}
fn a_bool(v: &Value) -> Option<Value> {
    v.as_bool().map(Value::Bool)
}
fn a_texts(v: &Value) -> Option<Value> {
    let a = v.as_array()?;
    a.iter().all(Value::is_string).then(|| v.clone())
}
fn a_time(v: &Value) -> Option<Value> {
    super::util::date(v).map(|d| json!(d.timestamp_millis()))
}
fn a_rgb(v: &Value) -> Option<Value> {
    let a = v.as_array()?;
    (a.len() == 3 && a.iter().all(|c| c.as_f64().is_some())).then(|| v.clone())
}
fn a_pct255(v: &Value) -> Option<Value> {
    v.as_f64()
        .filter(|n| n.is_finite())
        .map(|n| json!((n / 255.0 * 100.0).round()))
}

fn domain_attributes(domain: &str, a: &serde_json::Map<String, Value>, out: &mut Attrs) {
    let g = |k: &str| a.get(k).unwrap_or(&Value::Null);
    let features = g("supported_features").as_f64().unwrap_or(0.0) as i64;
    match domain {
        "light" => {
            let modes = a_texts(g("supported_color_modes"));
            let mode_list: Vec<String> = modes
                .as_ref()
                .and_then(|m| serde_json::from_value(m.clone()).ok())
                .unwrap_or_default();
            let caps = smart::light_capabilities(&mode_list);
            out.set(
                "brightness",
                if caps.brightness {
                    a_pct255(g("brightness"))
                } else {
                    None
                },
            );
            out.set(
                "colorTempKelvin",
                if caps.color_temperature {
                    a_num(g("color_temp_kelvin"))
                } else {
                    None
                },
            );
            out.set("minColorTempKelvin", a_num(g("min_color_temp_kelvin")));
            out.set("maxColorTempKelvin", a_num(g("max_color_temp_kelvin")));
            out.set(
                "rgbColor",
                if caps.color {
                    a_rgb(g("rgb_color"))
                } else {
                    None
                },
            );
            out.set("colorMode", a_text(g("color_mode")));
            out.set("colorModes", modes);
            out.set("effect", a_text(g("effect")));
            out.set("effects", a_texts(g("effect_list")));
        }
        "climate" => {
            out.set("currentTemperature", a_num(g("current_temperature")));
            out.set(
                "targetTemperature",
                if features & 1 != 0 {
                    a_num(g("temperature"))
                } else {
                    None
                },
            );
            out.set(
                "targetTemperatureLow",
                if features & 2 != 0 {
                    a_num(g("target_temp_low"))
                } else {
                    None
                },
            );
            out.set(
                "targetTemperatureHigh",
                if features & 2 != 0 {
                    a_num(g("target_temp_high"))
                } else {
                    None
                },
            );
            out.set("minTemperature", a_num(g("min_temp")));
            out.set("maxTemperature", a_num(g("max_temp")));
            out.set("temperatureStep", a_num(g("target_temp_step")));
            out.set("temperatureUnit", a_text(g("temperature_unit")));
            out.set("hvacModes", a_texts(g("hvac_modes")));
            out.set("hvacAction", a_text(g("hvac_action")));
            out.set("presetMode", a_text(g("preset_mode")));
            out.set("presetModes", a_texts(g("preset_modes")));
            out.set("fanMode", a_text(g("fan_mode")));
            out.set("fanModes", a_texts(g("fan_modes")));
            out.set("currentHumidity", a_num(g("current_humidity")));
            out.set("targetHumidity", a_num(g("humidity")));
            out.set("minHumidity", a_num(g("min_humidity")));
            out.set("maxHumidity", a_num(g("max_humidity")));
        }
        "water_heater" => {
            out.set("currentTemperature", a_num(g("current_temperature")));
            out.set("targetTemperature", a_num(g("temperature")));
            out.set("minTemperature", a_num(g("min_temp")));
            out.set("maxTemperature", a_num(g("max_temp")));
            out.set("mode", a_text(g("operation_mode")));
            out.set("modes", a_texts(g("operation_list")));
        }
        "humidifier" => {
            out.set("currentHumidity", a_num(g("current_humidity")));
            out.set("targetHumidity", a_num(g("humidity")));
            out.set("minHumidity", a_num(g("min_humidity")));
            out.set("maxHumidity", a_num(g("max_humidity")));
            out.set("mode", a_text(g("mode")));
            out.set("modes", a_texts(g("available_modes")));
            out.set("hvacAction", a_text(g("action")));
        }
        "cover" | "valve" => {
            out.set("position", a_num(g("current_position")));
            out.set("tiltPosition", a_num(g("current_tilt_position")));
        }
        "fan" => {
            out.set("percentage", a_num(g("percentage")));
            out.set("percentageStep", a_num(g("percentage_step")));
            out.set("oscillating", a_bool(g("oscillating")));
            out.set("direction", a_text(g("direction")));
            out.set("presetMode", a_text(g("preset_mode")));
            out.set("presetModes", a_texts(g("preset_modes")));
        }
        "media_player" => {
            out.set("mediaTitle", a_text(g("media_title")));
            out.set(
                "mediaArtist",
                a_text(g("media_artist")).or_else(|| a_text(g("media_album_artist"))),
            );
            out.set("mediaAlbum", a_text(g("media_album_name")));
            out.set("mediaSeriesTitle", a_text(g("media_series_title")));
            out.set("mediaContentType", a_text(g("media_content_type")));
            out.set("mediaSource", a_text(g("source")));
            out.set("sources", a_texts(g("source_list")));
            out.set("appName", a_text(g("app_name")));
            out.set("volume", a_num(g("volume_level")));
            out.set("isMuted", a_bool(g("is_volume_muted")));
            out.set("mediaDuration", a_num(g("media_duration")));
            out.set("mediaPosition", a_num(g("media_position")));
            out.set(
                "mediaPositionUpdatedAt",
                a_time(g("media_position_updated_at")),
            );
            out.set("shuffle", a_bool(g("shuffle")));
            out.set("repeat", a_text(g("repeat")));
        }
        "weather" => {
            out.set("currentTemperature", a_num(g("temperature")));
            out.set("temperatureUnit", a_text(g("temperature_unit")));
            out.set("humidity", a_num(g("humidity")));
            out.set("pressure", a_num(g("pressure")));
            out.set("windSpeed", a_num(g("wind_speed")));
            out.set("windSpeedUnit", a_text(g("wind_speed_unit")));
        }
        "update" => {
            out.set("installedVersion", a_text(g("installed_version")));
            out.set("latestVersion", a_text(g("latest_version")));
            out.set("releaseSummary", a_text(g("release_summary")));
            out.set("releaseUrl", a_text(g("release_url")));
            out.set("inProgress", a_bool(g("in_progress")));
        }
        "automation" | "script" => {
            out.set("lastTriggered", a_time(g("last_triggered")));
            out.set("currentRunCount", a_num(g("current")));
        }
        "alarm_control_panel" => {
            out.set("codeRequired", a_bool(g("code_arm_required")));
            out.set("codeFormat", a_text(g("code_format")));
        }
        "lock" => out.set("codeFormat", a_text(g("code_format"))),
        "vacuum" | "lawn_mower" => {
            out.set("status", a_text(g("status")));
            out.set("fanSpeed", a_text(g("fan_speed")));
            out.set("fanSpeeds", a_texts(g("fan_speed_list")));
        }
        "input_select" | "select" => out.set("options", a_texts(g("options"))),
        "input_number" | "number" => {
            out.set("min", a_num(g("min")));
            out.set("max", a_num(g("max")));
            out.set("step", a_num(g("step")));
            out.set("mode", a_text(g("mode")));
        }
        "counter" => {
            out.set("min", a_num(g("minimum")));
            out.set("max", a_num(g("maximum")));
            out.set("step", a_num(g("step")));
        }
        "sun" => {
            out.set("nextSetting", a_time(g("next_setting")));
            out.set("nextRising", a_time(g("next_rising")));
        }
        "timer" => {
            out.set("remaining", a_text(g("remaining")));
            out.set("duration", a_text(g("duration")));
            out.set("finishesAt", a_time(g("finishes_at")));
        }
        "calendar" => {
            out.set("message", a_text(g("message")));
            out.set("startTime", a_time(g("start_time")));
            out.set("endTime", a_time(g("end_time")));
            out.set("location", a_text(g("location")));
        }
        _ => {}
    }
}

pub fn normalize_entity(raw: &RawState, ctx: &Lookup) -> Entity {
    let domain = domain_of(&raw.entity_id).to_string();
    let a = &raw.attributes;
    let g = |k: &str| a.get(k).unwrap_or(&Value::Null);
    let mut attrs = Attrs::default();
    attrs.set("supportedFeatures", a_num(g("supported_features")));
    attrs.set("batteryLevel", a_num(g("battery_level")));
    domain_attributes(&domain, a, &mut attrs);
    let s = |k: &str| g(k).as_str().filter(|s| !s.is_empty()).map(str::to_string);
    let name = s("friendly_name")
        .or_else(|| ctx.registry_name.clone())
        .unwrap_or_else(|| raw.entity_id.clone());
    let device = ctx.device.as_ref().map(|d| smart::EntityDevice {
        id: d.id.clone(),
        name: d.name.clone(),
        entity_name: entity_name_in_device(&name, d, ctx.registry_name.as_deref()),
    });
    Entity {
        id: raw.entity_id.clone(),
        name,
        domain,
        area_id: ctx.area_id.clone(),
        device,
        state: raw.state.clone(),
        icon: s("icon").or_else(|| ctx.registry_icon.clone()),
        device_class: s("device_class"),
        state_class: s("state_class"),
        unit: s("unit_of_measurement"),
        last_changed: raw.last_changed,
        last_updated: raw.last_updated,
        context_id: raw.context_id.clone(),
        attributes: attrs.0,
    }
}

/// Entity pictures (media artwork, camera stills). Home Assistant signs these with a
/// short-lived `token` query parameter so browsers can load them; Homarr strips it and
/// proxies the image, Hearth has no image proxy and keeps the signed link instead.
fn picture_url(c: &Ctx, raw: &RawState) -> Option<String> {
    let picture = raw
        .attributes
        .get("entity_picture")?
        .as_str()
        .filter(|s| !s.is_empty())?;
    if raw.state == "unavailable" {
        return None;
    }
    let mut url = if picture.starts_with("http://") || picture.starts_with("https://") {
        picture.to_string()
    } else {
        c.external_url(picture)
    };
    if domain_of(&raw.entity_id) == "camera" {
        let sep = if url.contains('?') { '&' } else { '?' };
        url = format!("{url}{sep}width=640&hearth={}", raw.last_updated / 10_000);
    }
    Some(url)
}

// --- selection -----------------------------------------------------------------------------

fn resolve_selection(
    states: &[RawState],
    lookup: &dyn Fn(&str) -> Lookup,
    sel: &Selection,
) -> Vec<String> {
    let known: HashSet<&str> = states.iter().map(|s| s.entity_id.as_str()).collect();
    let explicit: Vec<String> = sel
        .entity_ids
        .iter()
        .filter(|id| known.contains(id.as_str()))
        .cloned()
        .collect();
    let domains: Option<HashSet<&str>> =
        (!sel.domains.is_empty()).then(|| sel.domains.iter().map(String::as_str).collect());
    let areas: Option<HashSet<&str>> =
        (!sel.area_ids.is_empty()).then(|| sel.area_ids.iter().map(String::as_str).collect());
    let excluded: HashSet<&str> = sel.excluded_entity_ids.iter().map(String::as_str).collect();
    let include_all = explicit.is_empty() && areas.is_none() && sel.entity_ids.is_empty();
    let implicit = states.iter().map(|s| s.entity_id.as_str()).filter(|id| {
        let ctx = lookup(id);
        if ctx.hidden || excluded.contains(id) {
            return false;
        }
        if domains.as_ref().is_some_and(|d| !d.contains(domain_of(id))) {
            return false;
        }
        if let Some(areas) = &areas {
            return ctx.area_id.as_deref().is_some_and(|a| areas.contains(a));
        }
        include_all
    });
    let mut seen = HashSet::new();
    explicit
        .into_iter()
        .chain(implicit.map(str::to_string))
        .filter(|id| seen.insert(id.clone()))
        .collect()
}

fn resolve_snapshot_ids(
    states: &[RawState],
    lookup: &dyn Fn(&str) -> Lookup,
    areas: &[Area],
    sel: &Selection,
) -> R<Vec<String>> {
    let known: HashSet<&str> = states.iter().map(|s| s.entity_id.as_str()).collect();
    let excluded: HashSet<&str> = sel.excluded_entity_ids.iter().map(String::as_str).collect();
    let domains: HashSet<&str> = sel.domains.iter().map(String::as_str).collect();
    let ambient = areas
        .iter()
        .filter(|a| sel.area_ids.contains(&a.id))
        .flat_map(|a| {
            [
                a.temperature_entity_id.clone(),
                a.humidity_entity_id.clone(),
            ]
        })
        .flatten()
        .filter(|id| {
            known.contains(id.as_str())
                && !lookup(id).hidden
                && !excluded.contains(id.as_str())
                && (domains.is_empty() || domains.contains(domain_of(id)))
        });
    let mut seen = HashSet::new();
    let ids: Vec<String> = resolve_selection(states, lookup, sel)
        .into_iter()
        .chain(ambient)
        .filter(|id| seen.insert(id.clone()))
        .collect();
    smart::check_limit(ids.len())?;
    Ok(ids)
}

// --- capabilities --------------------------------------------------------------------------

async fn snapshot(c: &Ctx, sel: &Selection) -> R<smart::Snapshot> {
    let w = world(c, true).await?;
    let reg = w.registry.unwrap_or_default();
    let lookup = |id: &str| reg.lookup(id);
    let ids = resolve_snapshot_ids(&w.states, &lookup, &reg.areas, sel)?;
    let by_id: HashMap<&str, &RawState> =
        w.states.iter().map(|s| (s.entity_id.as_str(), s)).collect();
    let entities: Vec<Entity> = ids
        .iter()
        .filter_map(|id| by_id.get(id.as_str()))
        .map(|raw| {
            let mut e = normalize_entity(raw, &reg.lookup(&raw.entity_id));
            if let Some(p) = picture_url(c, raw) {
                e.attributes.insert("pictureUrl".into(), json!(p));
            }
            e
        })
        .collect();
    let used: HashSet<Option<&str>> = entities
        .iter()
        .map(|e| e.area_id.as_deref())
        .chain(sel.area_ids.iter().map(|a| Some(a.as_str())))
        .collect();
    let areas = reg
        .areas
        .iter()
        .filter(|a| used.contains(&Some(a.id.as_str())))
        .cloned()
        .collect();
    Ok(smart::Snapshot {
        entities,
        areas,
        updated_at: chrono::Utc::now().timestamp_millis(),
    })
}

async fn snapshot_value(c: Ctx, selection: String) -> R<Value> {
    let sel = Selection::parse(&selection)?;
    Ok(serde_json::to_value(snapshot(&c, &sel).await?)?)
}

async fn catalog_value(c: Ctx) -> R<Value> {
    let w = world(&c, true).await?;
    let reg = w.registry.unwrap_or_default();
    let mut entities: Vec<Value> = w
        .states
        .iter()
        .map(|raw| {
            let ctx = reg.lookup(&raw.entity_id);
            let e = normalize_entity(raw, &ctx);
            json!({ "id": e.id, "domain": e.domain, "name": e.name, "areaId": e.area_id, "icon": e.icon, "deviceClass": e.device_class, "hidden": ctx.hidden })
        })
        .collect();
    entities.sort_by(|a, b| {
        text(&a["name"])
            .to_lowercase()
            .cmp(&text(&b["name"]).to_lowercase())
    });
    Ok(json!({ "entities": entities, "areas": reg.areas, "floors": reg.floors }))
}

/// Toggling means different things per domain (Homarr's resolveAction).
fn resolve_action(e: &Entity, action: Action) -> Action {
    if !matches!(action, Action::Toggle) {
        return action;
    }
    match e.domain.as_str() {
        "climate" => {
            if e.state != "off" {
                return Action::SetHvacMode {
                    value: "off".into(),
                };
            }
            let modes = e.strings("hvacModes");
            let value = ["heat_cool", "heat", "cool"]
                .iter()
                .find(|m| modes.iter().any(|x| x == *m))
                .map(|m| m.to_string())
                .or_else(|| modes.iter().find(|m| *m != "off").cloned());
            match value {
                Some(value) => Action::SetHvacMode { value },
                None => action,
            }
        }
        "lock" => {
            if e.state == "locked" {
                Action::Unlock { code: None }
            } else {
                Action::Lock { code: None }
            }
        }
        "scene" | "button" | "input_button" => Action::Trigger,
        _ => action,
    }
}

/// The service call for an action (Homarr's homeassistant-actions.ts).
pub fn service_call(domain: &str, action: &Action) -> Option<(String, String, Value)> {
    let call = |d: &str, s: &str, data: Value| Some((d.to_string(), s.to_string(), data));
    let none = json!({});
    let code = |c: &Option<String>| match c.as_deref().filter(|c| !c.is_empty()) {
        Some(c) => json!({ "code": c }),
        None => json!({}),
    };
    const ON_OFF: &[&str] = &[
        "light",
        "switch",
        "fan",
        "input_boolean",
        "humidifier",
        "automation",
        "siren",
        "remote",
        "media_player",
        "climate",
        "water_heater",
        "script",
        "group",
    ];
    const TOGGLE: &[&str] = &[
        "light",
        "switch",
        "fan",
        "input_boolean",
        "humidifier",
        "automation",
        "siren",
        "remote",
        "media_player",
        "climate",
        "cover",
        "valve",
        "script",
        "group",
    ];
    let pct = |v: f64, lo: f64, hi: f64| v.clamp(lo, hi);
    match action {
        Action::Toggle => match domain {
            "group" => call("homeassistant", "toggle", none),
            d if TOGGLE.contains(&d) => call(d, "toggle", none),
            _ => None,
        },
        Action::TurnOn => match domain {
            "group" => call("homeassistant", "turn_on", none),
            "scene" => call("scene", "turn_on", none),
            d if ON_OFF.contains(&d) => call(d, "turn_on", none),
            _ => None,
        },
        Action::TurnOff => match domain {
            "group" => call("homeassistant", "turn_off", none),
            d if ON_OFF.contains(&d) => call(d, "turn_off", none),
            _ => None,
        },
        Action::SetBrightness { value } if domain == "light" => {
            if *value <= 0.0 {
                call("light", "turn_off", none)
            } else {
                call(
                    "light",
                    "turn_on",
                    json!({ "brightness_pct": pct(*value, 1.0, 100.0) }),
                )
            }
        }
        Action::SetColorTemp { value } if domain == "light" => call(
            "light",
            "turn_on",
            json!({ "color_temp_kelvin": value.round() }),
        ),
        Action::SetRgbColor { value } if domain == "light" => {
            call("light", "turn_on", json!({ "rgb_color": value }))
        }
        Action::SetEffect { value } if domain == "light" => {
            call("light", "turn_on", json!({ "effect": value }))
        }
        Action::SetTemperature { value } if domain == "climate" || domain == "water_heater" => {
            call(domain, "set_temperature", json!({ "temperature": value }))
        }
        Action::SetTemperatureRange { low, high } if domain == "climate" => call(
            "climate",
            "set_temperature",
            json!({ "target_temp_low": low, "target_temp_high": high }),
        ),
        Action::SetHvacMode { value } if domain == "climate" => {
            call("climate", "set_hvac_mode", json!({ "hvac_mode": value }))
        }
        Action::SetPresetMode { value } if domain == "climate" || domain == "fan" => {
            call(domain, "set_preset_mode", json!({ "preset_mode": value }))
        }
        Action::SetFanMode { value } if domain == "climate" => {
            call("climate", "set_fan_mode", json!({ "fan_mode": value }))
        }
        Action::SetHumidity { value } if domain == "humidifier" || domain == "climate" => {
            call(domain, "set_humidity", json!({ "humidity": value }))
        }
        Action::SetMode { value } => match domain {
            "humidifier" => call("humidifier", "set_mode", json!({ "mode": value })),
            "water_heater" => call(
                "water_heater",
                "set_operation_mode",
                json!({ "operation_mode": value }),
            ),
            _ => None,
        },
        Action::SetPosition { value } => match domain {
            "cover" => call(
                "cover",
                "set_cover_position",
                json!({ "position": pct(*value, 0.0, 100.0) }),
            ),
            "valve" => call(
                "valve",
                "set_valve_position",
                json!({ "position": pct(*value, 0.0, 100.0) }),
            ),
            _ => None,
        },
        Action::SetTiltPosition { value } if domain == "cover" => call(
            "cover",
            "set_cover_tilt_position",
            json!({ "tilt_position": pct(*value, 0.0, 100.0) }),
        ),
        Action::Open | Action::Close | Action::Stop if domain == "cover" || domain == "valve" => {
            let verb = match action {
                Action::Open => "open",
                Action::Close => "close",
                _ => "stop",
            };
            call(domain, &format!("{verb}_{domain}"), none)
        }
        Action::Lock { code: c } if domain == "lock" => call("lock", "lock", code(c)),
        Action::Unlock { code: c } if domain == "lock" => call("lock", "unlock", code(c)),
        Action::OpenLatch { code: c } if domain == "lock" => call("lock", "open", code(c)),
        Action::MediaPlayPause if domain == "media_player" => {
            call(domain, "media_play_pause", none)
        }
        Action::MediaPlay if domain == "media_player" => call(domain, "media_play", none),
        Action::MediaPause if domain == "media_player" => call(domain, "media_pause", none),
        Action::MediaNext if domain == "media_player" => call(domain, "media_next_track", none),
        Action::MediaPrevious if domain == "media_player" => {
            call(domain, "media_previous_track", none)
        }
        Action::SetVolume { value } if domain == "media_player" => call(
            domain,
            "volume_set",
            json!({ "volume_level": pct(*value, 0.0, 1.0) }),
        ),
        Action::SetMuted { value } if domain == "media_player" => {
            call(domain, "volume_mute", json!({ "is_volume_muted": value }))
        }
        Action::SelectSource { value } if domain == "media_player" => {
            call(domain, "select_source", json!({ "source": value }))
        }
        Action::Trigger => match domain {
            "scene" => call("scene", "turn_on", none),
            "script" => call("script", "turn_on", none),
            "automation" => call("automation", "trigger", none),
            "button" | "input_button" => call(domain, "press", none),
            _ => None,
        },
        Action::SelectOption { value } if domain == "input_select" || domain == "select" => {
            call(domain, "select_option", json!({ "option": value }))
        }
        Action::SetValue { value } if domain == "input_number" || domain == "number" => {
            call(domain, "set_value", json!({ "value": value }))
        }
        Action::SetFanPercentage { value } if domain == "fan" => call(
            "fan",
            "set_percentage",
            json!({ "percentage": pct(*value, 0.0, 100.0) }),
        ),
        Action::SetOscillating { value } if domain == "fan" => {
            call("fan", "oscillate", json!({ "oscillating": value }))
        }
        Action::Increment if domain == "counter" || domain == "input_number" => {
            call(domain, "increment", none)
        }
        Action::Decrement if domain == "counter" || domain == "input_number" => {
            call(domain, "decrement", none)
        }
        Action::VacuumStart => match domain {
            "vacuum" => call("vacuum", "start", none),
            "lawn_mower" => call("lawn_mower", "start_mowing", none),
            _ => None,
        },
        Action::VacuumPause if domain == "vacuum" || domain == "lawn_mower" => {
            call(domain, "pause", none)
        }
        Action::VacuumReturn => match domain {
            "vacuum" => call("vacuum", "return_to_base", none),
            "lawn_mower" => call("lawn_mower", "dock", none),
            _ => None,
        },
        Action::VacuumLocate if domain == "vacuum" => call("vacuum", "locate", none),
        Action::AlarmArm { mode, code: c } if domain == "alarm_control_panel" => {
            call(domain, &format!("alarm_arm_{mode}"), code(c))
        }
        Action::AlarmDisarm { code: c } if domain == "alarm_control_panel" => {
            call(domain, "alarm_disarm", code(c))
        }
        Action::Install if domain == "update" => call("update", "install", none),
        Action::TimerStart if domain == "timer" => call("timer", "start", none),
        Action::TimerPause if domain == "timer" => call("timer", "pause", none),
        Action::TimerCancel if domain == "timer" => call("timer", "cancel", none),
        _ => None,
    }
}

async fn execute(c: &Ctx, entity: &Entity, action: Action) -> R<Value> {
    let not_supported = |a: &Action| {
        Error::Other(format!(
            "Action {} is not supported for {}",
            a.kind(),
            entity.id
        ))
    };
    if !smart::supports(entity, &action) {
        return Err(not_supported(&action));
    }
    let resolved = resolve_action(entity, action.clone());
    if !smart::supports(entity, &resolved) {
        return Err(not_supported(&action));
    }
    let (domain, service, data) =
        service_call(&entity.domain, &resolved).ok_or_else(|| not_supported(&action))?;
    let res = ws::session(
        c,
        &[json!({ "type": "call_service", "domain": domain, "service": service, "service_data": data, "target": { "entity_id": entity.id } })],
    )
    .await?;
    let result = res.into_iter().next().unwrap_or(Ok(Value::Null))?;
    Ok(match result["context"]["id"].as_str() {
        Some(id) => json!({ "contextId": id }),
        None => json!({}),
    })
}

async fn action_value(c: Ctx, v: Value) -> R<Value> {
    let (entity_id, action) = smart::parse_action_input(&v)?;
    let snap = snapshot(
        &c,
        &Selection {
            entity_ids: vec![entity_id.clone()],
            ..Default::default()
        },
    )
    .await?;
    let entity = smart::checked_entity(snap, &entity_id)?;
    execute(&c, &entity, action).await
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let w = world(&c, false).await?;
    let count = |f: &dyn Fn(&RawState) -> bool| w.states.iter().filter(|s| f(s)).count();
    Ok(vec![
        stat("Entities", w.states.len()),
        stat("Unavailable entities", count(&|s| s.state == "unavailable")),
        stat(
            "Lights on",
            count(&|s| s.entity_id.starts_with("light.") && s.state == "on"),
        ),
        stat(
            "People home",
            count(&|s| s.entity_id.starts_with("person.") && s.state == "home"),
        ),
    ])
}

async fn history_value(c: Ctx, v: Value) -> R<Value> {
    let (ids, hours, samples) = smart::history_input(&v);
    if ids.is_empty() {
        return Ok(json!([]));
    }
    let end = chrono::Utc::now();
    let start = end - chrono::Duration::hours(hours as i64);
    let res = ws::session(
        &c,
        &[json!({
            "type": "history/history_during_period",
            "start_time": start.to_rfc3339(),
            "end_time": end.to_rfc3339(),
            "entity_ids": ids,
            "minimal_response": true,
            "no_attributes": true,
            "significant_changes_only": false,
        })],
    )
    .await?;
    let history = res.into_iter().next().unwrap_or(Ok(Value::Null))?;
    let (s, e) = (start.timestamp_millis(), end.timestamp_millis());
    let series: Vec<Value> = ids
        .iter()
        .map(|id| {
            let states: Vec<(String, i64)> = history[id.as_str()]
                .as_array()
                .into_iter()
                .flatten()
                .map(|i| {
                    (
                        text(&i["s"]),
                        ((i["lu"].as_f64().or(i["lc"].as_f64()).unwrap_or(0.0)) * 1000.0) as i64,
                    )
                })
                .collect();
            json!({ "entityId": id, "points": smart::bucket_history(&states, s, e, samples) })
        })
        .collect();
    Ok(json!(series))
}

async fn forecast_value(c: Ctx, v: Value) -> R<Value> {
    let id = v["entityId"]
        .as_str()
        .filter(|id| id.starts_with("weather."))
        .ok_or_else(|| Error::Other("Choose a weather entity.".into()))?;
    let kind = if v["type"] == "hourly" {
        "hourly"
    } else {
        "daily"
    };
    let res = ws::session(
        &c,
        &[json!({
            "type": "call_service", "domain": "weather", "service": "get_forecasts",
            "service_data": { "type": kind }, "target": { "entity_id": id }, "return_response": true,
        })],
    )
    .await?;
    let result = res.into_iter().next().unwrap_or(Ok(Value::Null))?;
    Ok(json!(map_forecast(&result, id)))
}

fn map_forecast(result: &Value, id: &str) -> Vec<Value> {
    result["response"][id]["forecast"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some(json!({
                "time": super::util::date(&f["datetime"])?.timestamp_millis(),
                "condition": f["condition"].as_str().unwrap_or("unknown"),
                "temperatureHigh": f["temperature"].as_f64(),
                "temperatureLow": f["templow"].as_f64(),
                "precipitationProbability": f["precipitation_probability"].as_f64(),
            }))
        })
        .collect()
}

// --- the model shared with Homey -------------------------------------------------------------

/// Homarr's smart-home interface (interfaces/smart-home): entities, selections, actions,
/// action support checks and history bucketing.
pub mod smart {
    use serde::{Deserialize, Serialize};
    use serde_json::{Map, Value, json};

    use crate::integrations::{Error, R};

    pub const ENTITY_LIMIT: usize = 400;

    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Entity {
        pub id: String,
        pub domain: String,
        pub name: String,
        pub area_id: Option<String>,
        /// The device this entity belongs to, for grouping a device's entities.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub device: Option<EntityDevice>,
        pub state: String,
        pub icon: Option<String>,
        pub device_class: Option<String>,
        pub state_class: Option<String>,
        pub unit: Option<String>,
        pub last_changed: i64,
        pub last_updated: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub context_id: Option<String>,
        pub attributes: Map<String, Value>,
    }

    /// An entity's device: its ID, its name, and the entity's own name within it (`None`
    /// when the entity is the device itself).
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct EntityDevice {
        pub id: String,
        pub name: String,
        pub entity_name: Option<String>,
    }

    impl Entity {
        pub fn num(&self, k: &str) -> Option<f64> {
            self.attributes.get(k).and_then(Value::as_f64)
        }
        pub fn flag(&self, k: &str) -> bool {
            self.attributes
                .get(k)
                .and_then(Value::as_bool)
                .unwrap_or(false)
        }
        pub fn strings(&self, k: &str) -> Vec<String> {
            self.attributes
                .get(k)
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default()
        }
        fn features(&self) -> i64 {
            self.num("supportedFeatures").unwrap_or(0.0) as i64
        }
        fn has(&self, f: i64) -> bool {
            self.features() & f != 0
        }
    }

    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Area {
        pub id: String,
        pub name: String,
        pub floor_id: Option<String>,
        pub icon: Option<String>,
        pub temperature_entity_id: Option<String>,
        pub humidity_entity_id: Option<String>,
    }

    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Snapshot {
        pub entities: Vec<Entity>,
        pub areas: Vec<Area>,
        pub updated_at: i64,
    }

    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    pub struct Selection {
        pub entity_ids: Vec<String>,
        pub area_ids: Vec<String>,
        pub domains: Vec<String>,
        pub excluded_entity_ids: Vec<String>,
    }

    impl Selection {
        /// Parse and bound a selection as Homarr's router does.
        pub fn parse(s: &str) -> R<Selection> {
            let sel: Selection = if s.trim().is_empty() {
                Selection::default()
            } else {
                serde_json::from_str(s)?
            };
            if sel.entity_ids.len() > 200
                || sel.area_ids.len() > 50
                || sel.domains.len() > 400
                || sel.excluded_entity_ids.len() > 400
            {
                return Err(Error::Other(
                    "This selection is too large. Select at most 200 individual entities, 50 rooms and 400 exclusions per widget.".into(),
                ));
            }
            Ok(sel)
        }
    }

    pub fn check_limit(n: usize) -> R<()> {
        if n > ENTITY_LIMIT {
            return Err(Error::Other(format!(
                "Selected {n} entities; the maximum is {ENTITY_LIMIT}. Narrow the selection."
            )));
        }
        Ok(())
    }

    /// Lowercase letters, digits and underscores on both sides of one dot.
    pub fn valid_entity_id(id: &str) -> bool {
        let ok = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        };
        matches!(id.split_once('.'), Some((d, o)) if ok(d) && ok(o)) && id.len() <= 255
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    #[serde(tag = "type", rename_all = "camelCase")]
    pub enum Action {
        Toggle,
        TurnOn,
        TurnOff,
        SetBrightness { value: f64 },
        SetColorTemp { value: f64 },
        SetRgbColor { value: [i64; 3] },
        SetEffect { value: String },
        SetTemperature { value: f64 },
        SetTemperatureRange { low: f64, high: f64 },
        SetHvacMode { value: String },
        SetPresetMode { value: String },
        SetFanMode { value: String },
        SetHumidity { value: f64 },
        SetMode { value: String },
        SetPosition { value: f64 },
        SetTiltPosition { value: f64 },
        Open,
        Close,
        Stop,
        Lock { code: Option<String> },
        Unlock { code: Option<String> },
        OpenLatch { code: Option<String> },
        MediaPlayPause,
        MediaPlay,
        MediaPause,
        MediaNext,
        MediaPrevious,
        SetVolume { value: f64 },
        SetMuted { value: bool },
        SelectSource { value: String },
        Trigger,
        SelectOption { value: String },
        SetValue { value: f64 },
        SetFanPercentage { value: f64 },
        SetOscillating { value: bool },
        Increment,
        Decrement,
        VacuumStart,
        VacuumPause,
        VacuumReturn,
        VacuumLocate,
        AlarmArm { mode: String, code: Option<String> },
        AlarmDisarm { code: Option<String> },
        Install,
        TimerStart,
        TimerPause,
        TimerCancel,
    }

    impl Action {
        /// The action's `type`, for messages.
        pub fn kind(&self) -> String {
            serde_json::to_value(self)
                .ok()
                .and_then(|v| v["type"].as_str().map(str::to_string))
                .unwrap_or_default()
        }
    }

    /// `{ entityId, action: { type, … } }`, checked as Homarr's router checks it.
    pub fn parse_action_input(v: &Value) -> R<(String, Action)> {
        let id = v["entityId"]
            .as_str()
            .filter(|id| valid_entity_id(id))
            .ok_or_else(|| {
                Error::Other("Expected an entity ID such as light.living_room.".into())
            })?;
        let action: Action = serde_json::from_value(v["action"].clone())
            .map_err(|e| Error::Other(format!("That action isn't valid: {e}")))?;
        if let Action::AlarmArm { mode, .. } = &action
            && !["away", "home", "night", "vacation", "custom_bypass"].contains(&mode.as_str())
        {
            return Err(Error::Other(format!("Unknown alarm mode {mode}.")));
        }
        if let Action::SetRgbColor { value } = &action
            && value.iter().any(|c| !(0..=255).contains(c))
        {
            return Err(Error::Other(
                "Colors are three numbers from 0 to 255.".into(),
            ));
        }
        Ok((id.to_string(), action))
    }

    /// The entity an action targets, refusing missing and unavailable ones.
    pub fn checked_entity(snap: Snapshot, id: &str) -> R<Entity> {
        let e = snap
            .entities
            .into_iter()
            .find(|e| e.id == id)
            .ok_or_else(|| Error::Other(format!("Entity {id} was not found")))?;
        if e.state == "unavailable" {
            return Err(Error::Other(format!("Entity {id} is unavailable")));
        }
        Ok(e)
    }

    pub struct LightCaps {
        pub brightness: bool,
        pub color: bool,
        pub color_temperature: bool,
    }

    pub fn light_capabilities(modes: &[String]) -> LightCaps {
        const COLOR: &[&str] = &["hs", "xy", "rgb", "rgbw", "rgbww"];
        const BRIGHTNESS: &[&str] = &[
            "brightness",
            "color_temp",
            "hs",
            "xy",
            "rgb",
            "rgbw",
            "rgbww",
            "white",
        ];
        LightCaps {
            brightness: modes.iter().any(|m| BRIGHTNESS.contains(&m.as_str())),
            color: modes.iter().any(|m| COLOR.contains(&m.as_str())),
            color_temperature: modes.iter().any(|m| m == "color_temp"),
        }
    }

    /// "single", "range" or none: how a climate entity takes its target temperature.
    pub fn climate_temperature_mode(e: &Entity) -> Option<&'static str> {
        if e.domain != "climate"
            || ["dry", "fan_only", "unknown", "unavailable"].contains(&e.state.as_str())
        {
            return None;
        }
        let single = e.has(1);
        let range = e.has(2);
        let reported =
            e.num("targetTemperatureLow").is_some() && e.num("targetTemperatureHigh").is_some();
        if range && (e.state == "heat_cool" || !single || (e.state == "auto" && reported)) {
            return Some("range");
        }
        single.then_some("single")
    }

    fn within(v: f64, min: Option<f64>, max: Option<f64>) -> bool {
        v.is_finite() && min.is_none_or(|m| v >= m) && max.is_none_or(|m| v <= m)
    }

    /// Homarr's supportsSmartHomeAction.
    pub fn supports(e: &Entity, action: &Action) -> bool {
        let d = e.domain.as_str();
        const COVER_OPEN: i64 = 1;
        const COVER_CLOSE: i64 = 2;
        const COVER_SET: i64 = 4;
        const COVER_STOP: i64 = 8;
        const COVER_TILT: i64 = 128;
        let media = |f: i64| d == "media_player" && e.has(f);
        match action {
            Action::Toggle => {
                if d == "cover" {
                    if e.flag("coverPositionUnknown") {
                        return false;
                    }
                    let required = COVER_OPEN | COVER_CLOSE;
                    return e.features() & required == required;
                }
                true
            }
            Action::SetFanPercentage { value } => {
                d == "fan" && e.has(1) && within(*value, Some(0.0), Some(100.0))
            }
            Action::SetOscillating { .. } => d == "fan" && e.has(2),
            Action::SetPosition { value } => {
                d == "valve"
                    || (d == "cover" && e.has(COVER_SET) && within(*value, Some(0.0), Some(100.0)))
            }
            Action::SetTiltPosition { value } => {
                d == "cover" && e.has(COVER_TILT) && within(*value, Some(0.0), Some(100.0))
            }
            Action::Open => d == "valve" || (d == "cover" && e.has(COVER_OPEN)),
            Action::Close => d == "valve" || (d == "cover" && e.has(COVER_CLOSE)),
            Action::Stop => d == "valve" || (d == "cover" && e.has(COVER_STOP)),
            Action::MediaPlayPause => media(if e.state == "playing" { 1 } else { 16384 }),
            Action::MediaPlay => media(16384),
            Action::MediaPause => media(1),
            Action::MediaNext => media(32),
            Action::MediaPrevious => media(16),
            Action::SetVolume { value } => media(4) && within(*value, Some(0.0), Some(1.0)),
            Action::SetMuted { .. } => media(8),
            Action::SelectSource { value } => media(2048) && e.strings("sources").contains(value),
            Action::AlarmArm { mode, .. } => {
                let f = match mode.as_str() {
                    "home" => 1,
                    "away" => 2,
                    "night" => 4,
                    "custom_bypass" => 16,
                    "vacation" => 32,
                    _ => 0,
                };
                d == "alarm_control_panel" && e.has(f)
            }
            Action::AlarmDisarm { .. } => d == "alarm_control_panel",
            Action::SetTemperature { value } => {
                (d == "water_heater" || climate_temperature_mode(e) == Some("single"))
                    && within(*value, e.num("minTemperature"), e.num("maxTemperature"))
            }
            Action::SetTemperatureRange { low, high } => {
                climate_temperature_mode(e) == Some("range")
                    && low <= high
                    && within(*low, e.num("minTemperature"), e.num("maxTemperature"))
                    && within(*high, e.num("minTemperature"), e.num("maxTemperature"))
            }
            Action::SetHvacMode { value } => {
                d == "climate" && e.strings("hvacModes").contains(value)
            }
            Action::SetHumidity { value } => {
                (d == "humidifier" || (d == "climate" && e.has(4)))
                    && value.fract() == 0.0
                    && within(
                        *value,
                        Some(e.num("minHumidity").unwrap_or(0.0)),
                        Some(e.num("maxHumidity").unwrap_or(100.0)),
                    )
            }
            Action::SetBrightness { .. } => {
                d == "light" && light_capabilities(&e.strings("colorModes")).brightness
            }
            Action::SetRgbColor { .. } => {
                d == "light" && light_capabilities(&e.strings("colorModes")).color
            }
            Action::SetColorTemp { value } => {
                d == "light"
                    && light_capabilities(&e.strings("colorModes")).color_temperature
                    && within(
                        *value,
                        e.num("minColorTempKelvin"),
                        e.num("maxColorTempKelvin"),
                    )
            }
            _ => true,
        }
    }

    /// `{ entityIds, hours, samples }` bounded as in Homarr's router.
    pub fn history_input(v: &Value) -> (Vec<String>, u32, usize) {
        let mut ids: Vec<String> = v["entityIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| i.as_str())
            .filter(|i| valid_entity_id(i))
            .map(str::to_string)
            .take(20)
            .collect();
        ids.sort();
        let hours = v["hours"].as_u64().unwrap_or(24).clamp(1, 168) as u32;
        let samples = v["samples"].as_u64().unwrap_or(48).clamp(2, 200) as usize;
        (ids, hours, samples)
    }

    /// Evenly spaced points from a state history (Homarr's bucketHistory): the mean of the
    /// numeric states in each step, or the last known value when nothing changed.
    pub fn bucket_history(
        states: &[(String, i64)],
        start: i64,
        end: i64,
        samples: usize,
    ) -> Vec<Value> {
        let mut obs: Vec<(i64, Option<f64>)> = states
            .iter()
            .map(|(s, t)| {
                let v = s
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && !s.trim().is_empty());
                ((*t).max(start), v)
            })
            .collect();
        obs.sort_by_key(|o| o.0);
        if obs.is_empty() || samples < 2 {
            return Vec::new();
        }
        let step = (end - start) as f64 / (samples - 1) as f64;
        let mut points = Vec::with_capacity(samples);
        let mut cursor = 0;
        let mut current: Option<f64> = None;
        for i in 0..samples {
            let time = (start as f64 + step * i as f64).round() as i64;
            let (mut sum, mut count) = (0.0, 0);
            while cursor < obs.len() && obs[cursor].0 <= time {
                let v = obs[cursor].1;
                current = v;
                cursor += 1;
                match v {
                    None => {
                        sum = 0.0;
                        count = 0;
                    }
                    Some(v) => {
                        sum += v;
                        count += 1;
                    }
                }
            }
            let value = if count > 0 {
                Some((sum / count as f64 * 100.0).round() / 100.0)
            } else {
                current
            };
            points.push(json!({ "time": time, "value": value }));
        }
        points
    }
}

// --- a minimal WebSocket client ---------------------------------------------------------------

/// Just enough of RFC 6455 to talk to Home Assistant: upgrade through reqwest, authenticate,
/// send each command with an id, and collect the matching results.
mod ws {
    use std::time::Duration;

    use serde_json::{Value, json};
    use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

    use crate::integrations::{Ctx, Error, R};

    const TIMEOUT: Duration = Duration::from_secs(20);

    fn base64(bytes: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b = [
                chunk[0],
                *chunk.get(1).unwrap_or(&0),
                *chunk.get(2).unwrap_or(&0),
            ];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    fn random<const N: usize>() -> [u8; N] {
        let mut b = [0u8; N];
        let _ = getrandom::fill(&mut b);
        b
    }

    /// A client frame: final, masked.
    pub fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![0x80 | opcode];
        let len = payload.len();
        if len < 126 {
            out.push(0x80 | len as u8);
        } else if len <= 0xFFFF {
            out.push(0x80 | 126);
            out.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            out.push(0x80 | 127);
            out.extend_from_slice(&(len as u64).to_be_bytes());
        }
        let mask: [u8; 4] = random();
        out.extend_from_slice(&mask);
        out.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        out
    }

    /// Read one frame: (final, opcode, payload).
    async fn read_frame<S: AsyncRead + Unpin>(s: &mut S) -> std::io::Result<(bool, u8, Vec<u8>)> {
        let mut head = [0u8; 2];
        s.read_exact(&mut head).await?;
        let fin = head[0] & 0x80 != 0;
        let opcode = head[0] & 0x0F;
        let masked = head[1] & 0x80 != 0;
        let mut len = u64::from(head[1] & 0x7F);
        if len == 126 {
            let mut b = [0u8; 2];
            s.read_exact(&mut b).await?;
            len = u64::from(u16::from_be_bytes(b));
        } else if len == 127 {
            let mut b = [0u8; 8];
            s.read_exact(&mut b).await?;
            len = u64::from_be_bytes(b);
        }
        if len > 256 * 1024 * 1024 {
            return Err(std::io::Error::other("frame too large"));
        }
        let mut mask = [0u8; 4];
        if masked {
            s.read_exact(&mut mask).await?;
        }
        let mut payload = vec![0u8; len as usize];
        s.read_exact(&mut payload).await?;
        if masked {
            payload
                .iter_mut()
                .enumerate()
                .for_each(|(i, b)| *b ^= mask[i % 4]);
        }
        Ok((fin, opcode, payload))
    }

    struct Conn<S> {
        s: S,
    }

    impl<S: AsyncRead + AsyncWrite + Unpin> Conn<S> {
        async fn send(&mut self, v: &Value) -> R<()> {
            self.s
                .write_all(&frame(1, v.to_string().as_bytes()))
                .await
                .map_err(io)?;
            self.s.flush().await.map_err(io)
        }

        /// The next text message, answering pings; the server's messages as JSON values (an
        /// array is split into its items).
        async fn recv(&mut self) -> R<Vec<Value>> {
            let mut buf = Vec::new();
            loop {
                let (fin, op, payload) = read_frame(&mut self.s).await.map_err(io)?;
                match op {
                    0..=2 => {
                        buf.extend_from_slice(&payload);
                        if fin {
                            let v: Value = serde_json::from_slice(&buf)?;
                            return Ok(match v {
                                Value::Array(a) => a,
                                v => vec![v],
                            });
                        }
                    }
                    8 => return Err(Error::Other("Home Assistant closed the connection.".into())),
                    9 => {
                        self.s.write_all(&frame(10, &payload)).await.map_err(io)?;
                    }
                    _ => {}
                }
            }
        }
    }

    /// A command's result message: its result, `Error::Other("code: …")` when Home Assistant
    /// rejected it (`success: false`), or a parse error when the success flag is missing.
    pub(super) fn command_result(m: &Value) -> R<Value> {
        match m["success"].as_bool() {
            Some(true) => Ok(m["result"].clone()),
            Some(false) => {
                let code = m["error"]["code"].as_str().unwrap_or("unknown_error");
                let msg = m["error"]["message"]
                    .as_str()
                    .unwrap_or("Home Assistant rejected the command");
                Err(Error::Other(format!("{code}: {msg}")))
            }
            None => Err(Error::Parse(
                "Home Assistant's command result is missing a success flag".into(),
            )),
        }
    }

    fn io(e: std::io::Error) -> Error {
        Error::Other(format!("The Home Assistant connection failed ({e})."))
    }

    /// Open a session, authenticate with the access token and run the commands. Each command
    /// gets its own result; a command Home Assistant rejects becomes `Error::Other("code: …")`.
    pub async fn session(c: &Ctx, commands: &[Value]) -> R<Vec<R<Value>>> {
        match tokio::time::timeout(TIMEOUT, run(c, commands)).await {
            Ok(r) => r,
            Err(_) => Err(Error::Timeout),
        }
    }

    async fn run(c: &Ctx, commands: &[Value]) -> R<Vec<R<Value>>> {
        let token = c.secret("apiKey")?.to_string();
        let res = c
            .get("/api/websocket")
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header("Sec-WebSocket-Key", base64(&random::<16>()))
            .send()
            .await?;
        if res.status() != reqwest::StatusCode::SWITCHING_PROTOCOLS {
            return Err(Error::from_status(res.status()));
        }
        let mut conn = Conn {
            s: res
                .upgrade()
                .await
                .map_err(|e| Error::Other(format!("The WebSocket upgrade failed ({e}).")))?,
        };
        // auth_required → auth → auth_ok / auth_invalid
        loop {
            let msgs = conn.recv().await?;
            if let Some(m) = msgs.iter().find(|m| m["type"] == "auth_required") {
                let _ = m;
                conn.send(&json!({ "type": "auth", "access_token": token }))
                    .await?;
            }
            if msgs.iter().any(|m| m["type"] == "auth_invalid") {
                return Err(Error::Unauthorized);
            }
            if msgs.iter().any(|m| m["type"] == "auth_ok") {
                break;
            }
        }
        for (i, cmd) in commands.iter().enumerate() {
            let mut cmd = cmd.clone();
            cmd["id"] = json!(i + 1);
            conn.send(&cmd).await?;
        }
        let mut results: Vec<Option<R<Value>>> = (0..commands.len()).map(|_| None).collect();
        while results.iter().any(Option::is_none) {
            for m in conn.recv().await? {
                if m["type"] != "result" {
                    continue;
                }
                let Some(slot) = m["id"]
                    .as_u64()
                    .and_then(|id| results.get_mut((id as usize).wrapping_sub(1)))
                else {
                    continue;
                };
                *slot = Some(command_result(&m));
            }
        }
        let _ = conn.s.write_all(&frame(8, &[])).await;
        Ok(results
            .into_iter()
            .map(|r| r.unwrap_or(Ok(Value::Null)))
            .collect())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn encodes_base64() {
            assert_eq!(base64(b"hello world!!"), "aGVsbG8gd29ybGQhIQ==");
            assert_eq!(base64(&[0u8; 16]).len(), 24);
        }

        #[tokio::test]
        async fn frames_round_trip() {
            let f = frame(1, b"{\"type\":\"auth\"}");
            assert_eq!(f[0], 0x81);
            let mut r = &f[..];
            let (fin, op, payload) = read_frame(&mut r).await.unwrap();
            assert!(fin);
            assert_eq!(op, 1);
            assert_eq!(payload, b"{\"type\":\"auth\"}");
            let big = vec![b'x'; 70_000];
            let f = frame(1, &big);
            let mut r = &f[..];
            assert_eq!(read_frame(&mut r).await.unwrap().2.len(), 70_000);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::smart::*;
    use super::*;

    fn states() -> Vec<RawState> {
        parse_states(&json!([
            { "entity_id": "light.kitchen", "state": "on", "last_changed": "2026-01-01T10:00:00Z", "last_updated": "2026-01-01T10:00:00Z",
              "context": { "id": "ctx1" },
              "attributes": { "friendly_name": "Kitchen", "brightness": 128, "supported_color_modes": ["color_temp", "hs"],
                "color_temp_kelvin": 3000, "min_color_temp_kelvin": 2000, "max_color_temp_kelvin": 6500, "rgb_color": [255, 200, 100], "supported_features": 44 } },
            { "entity_id": "sensor.kitchen_temp", "state": "21.5", "last_changed": "2026-01-01T10:00:00Z", "last_updated": "2026-01-01T10:00:00Z",
              "attributes": { "unit_of_measurement": "°C", "device_class": "temperature", "state_class": "measurement" } },
            { "entity_id": "climate.hall", "state": "heat", "last_changed": "2026-01-01T10:00:00Z", "last_updated": "2026-01-01T10:00:00Z",
              "attributes": { "friendly_name": "Hall", "supported_features": 1, "temperature": 20, "min_temp": 7, "max_temp": 35, "hvac_modes": ["off", "heat"] } },
            { "entity_id": "automation.morning", "state": "on", "last_changed": "2026-01-01T10:00:00Z", "last_updated": "2026-01-01T10:00:00Z",
              "attributes": { "friendly_name": "Morning", "last_triggered": "2026-01-01T07:00:00Z" } },
            { "entity_id": "person.ann", "state": "home", "last_changed": "2026-01-01T10:00:00Z", "last_updated": "2026-01-01T10:00:00Z", "attributes": {} },
            { "entity_id": "lock.front", "state": "locked", "last_changed": "2026-01-01T10:00:00Z", "last_updated": "2026-01-01T10:00:00Z", "attributes": {} },
        ]))
    }

    fn registry() -> Registry_ {
        parse_registry(
            &json!([{ "area_id": "kitchen", "name": "Kitchen", "floor_id": "ground", "temperature_entity_id": "sensor.kitchen_temp" }]),
            &json!([{ "floor_id": "ground", "name": "Ground", "level": 0 }]),
            &json!([{ "id": "dev1", "area_id": "kitchen", "name": "Ceiling", "name_by_user": "Kitchen" }]),
            &json!({ "entities": [
                { "ei": "light.kitchen", "di": "dev1" },
                { "ei": "lock.front", "hb": true },
                { "ei": "automation.morning", "ec": 1 },
            ] }),
        )
    }

    #[test]
    fn normalizes_a_light() {
        let s = states();
        let r = registry();
        let e = normalize_entity(&s[0], &r.lookup("light.kitchen"));
        assert_eq!(e.name, "Kitchen");
        assert_eq!(e.area_id.as_deref(), Some("kitchen"));
        assert_eq!(e.num("brightness"), Some(50.0));
        assert_eq!(e.num("colorTempKelvin"), Some(3000.0));
        assert_eq!(e.attributes["rgbColor"], json!([255, 200, 100]));
        assert_eq!(e.last_changed, 1767261600000);
        assert_eq!(e.context_id.as_deref(), Some("ctx1"));
        // The light's friendly name is the device's name: it is the device itself.
        let d = e.device.unwrap();
        assert_eq!((d.id.as_str(), d.name.as_str()), ("dev1", "Kitchen"));
        assert_eq!(d.entity_name, None);
        let c = normalize_entity(&s[2], &Lookup::default());
        assert!(c.device.is_none());
        assert_eq!(c.num("targetTemperature"), Some(20.0));
        assert!(c.attributes.get("targetTemperatureLow").is_none());
    }

    #[test]
    fn names_entities_within_their_device() {
        let dev = |has_entity_name| DeviceRef {
            id: "d".into(),
            name: "Living room plug".into(),
            has_entity_name,
        };
        let name =
            |full: &str, d: &DeviceRef, reg: Option<&str>| entity_name_in_device(full, d, reg);
        assert_eq!(
            name("Living room plug Power", &dev(false), None).as_deref(),
            Some("Power")
        );
        assert_eq!(name("Living room plug", &dev(false), None), None);
        assert_eq!(name("Living room plug ", &dev(false), None), None);
        assert_eq!(
            name("Desk power", &dev(false), None).as_deref(),
            Some("Desk power")
        );
        // With has_entity_name, the registry name is already relative to the device.
        assert_eq!(
            name("Living room plug Power", &dev(true), Some("Power")).as_deref(),
            Some("Power")
        );
        assert_eq!(name("Living room plug", &dev(true), None), None);
    }

    #[test]
    fn resolves_selections() {
        let s = states();
        let r = registry();
        let lookup = |id: &str| r.lookup(id);
        // Everything that isn't hidden or an entity-category entity.
        let all = resolve_snapshot_ids(&s, &lookup, &r.areas, &Selection::default()).unwrap();
        assert!(all.contains(&"light.kitchen".to_string()));
        assert!(!all.contains(&"lock.front".to_string()));
        assert!(!all.contains(&"automation.morning".to_string()));
        // A room brings its ambient temperature sensor along.
        let room = Selection {
            area_ids: vec!["kitchen".into()],
            domains: vec!["light".into(), "sensor".into()],
            ..Default::default()
        };
        let ids = resolve_snapshot_ids(&s, &lookup, &r.areas, &room).unwrap();
        assert_eq!(
            ids,
            vec![
                "light.kitchen".to_string(),
                "sensor.kitchen_temp".to_string()
            ]
        );
        // Explicit entities come through even when hidden.
        let one = Selection {
            entity_ids: vec!["lock.front".into()],
            ..Default::default()
        };
        assert_eq!(
            resolve_snapshot_ids(&s, &lookup, &r.areas, &one).unwrap(),
            vec!["lock.front".to_string()]
        );
    }

    #[test]
    fn maps_actions_to_services() {
        let s = states();
        let light = normalize_entity(&s[0], &Lookup::default());
        assert!(supports(&light, &Action::SetBrightness { value: 40.0 }));
        assert_eq!(
            service_call("light", &Action::SetBrightness { value: 140.0 }),
            Some((
                "light".into(),
                "turn_on".into(),
                json!({ "brightness_pct": 100.0 })
            ))
        );
        assert_eq!(
            service_call("light", &Action::SetBrightness { value: 0.0 })
                .unwrap()
                .1,
            "turn_off"
        );
        assert!(!supports(&light, &Action::SetColorTemp { value: 9000.0 }));
        let climate = normalize_entity(&s[2], &Lookup::default());
        assert!(
            matches!(resolve_action(&climate, Action::Toggle), Action::SetHvacMode { ref value } if value == "off")
        );
        assert!(supports(&climate, &Action::SetTemperature { value: 21.0 }));
        assert!(!supports(&climate, &Action::SetTemperature { value: 50.0 }));
        let lock = normalize_entity(&s[5], &Lookup::default());
        assert!(matches!(
            resolve_action(&lock, Action::Toggle),
            Action::Unlock { .. }
        ));
        assert_eq!(
            service_call(
                "lock",
                &Action::Unlock {
                    code: Some("1234".into())
                }
            ),
            Some(("lock".into(), "unlock".into(), json!({ "code": "1234" })))
        );
        assert_eq!(
            service_call("automation", &Action::Trigger).unwrap().1,
            "trigger"
        );
        assert_eq!(
            service_call("cover", &Action::Open).unwrap().1,
            "open_cover"
        );
        assert_eq!(
            service_call(
                "alarm_control_panel",
                &Action::AlarmArm {
                    mode: "away".into(),
                    code: None
                }
            )
            .unwrap()
            .1,
            "alarm_arm_away"
        );
        assert!(service_call("sensor", &Action::Toggle).is_none());
    }

    #[test]
    fn parses_action_input() {
        let (id, a) = parse_action_input(&json!({ "entityId": "light.kitchen", "action": { "type": "setRgbColor", "value": [1, 2, 3] } })).unwrap();
        assert_eq!(id, "light.kitchen");
        assert!(matches!(a, Action::SetRgbColor { value: [1, 2, 3] }));
        assert!(
            parse_action_input(
                &json!({ "entityId": "Light.Kitchen", "action": { "type": "toggle" } })
            )
            .is_err()
        );
        assert!(
            parse_action_input(
                &json!({ "entityId": "light.kitchen", "action": { "type": "explode" } })
            )
            .is_err()
        );
        assert_eq!(Action::MediaPlayPause.kind(), "mediaPlayPause");
    }

    #[test]
    fn fingerprints_notifications() {
        let list = json!([
            { "notification_id": "backup", "created_at": "2026-12-11T10:00:00+00:00", "title": "Backup", "message": "Done" },
            { "notification_id": "backup", "created_at": "2026-12-11T11:00:00+00:00", "title": "Backup", "message": "Done" },
            { "notification_id": "other", "created_at": "2026-12-11T10:00:00+00:00", "title": "Backup", "message": "Done" }
        ]);
        let n = map_notifications(&list, "http://ha.lan/");
        let revisions: Vec<&str> = n.iter().map(|n| n.revision.as_deref().unwrap()).collect();
        assert_eq!(revisions[0].len(), 64);
        // The same ID with a newer message gets a different revision.
        assert_ne!(revisions[0], revisions[1]);
        assert_ne!(revisions[0], revisions[2]);
        // The same notification listed again keeps its revision.
        assert_eq!(
            map_notifications(&list, "http://ha.lan/")[0]
                .revision
                .as_deref(),
            Some(revisions[0])
        );
    }

    #[test]
    fn reads_command_results() {
        assert_eq!(
            ws::command_result(
                &json!({ "id": 1, "type": "result", "success": true, "result": null })
            )
            .unwrap(),
            Value::Null
        );
        let refused = ws::command_result(&json!({ "id": 1, "type": "result", "success": false,
            "error": { "code": "not_found", "message": "Service not found." } }));
        assert!(matches!(refused, Err(Error::Other(m)) if m == "not_found: Service not found."));
        assert!(matches!(
            ws::command_result(&json!({ "id": 1, "type": "result", "result": null })),
            Err(Error::Parse(_))
        ));
    }

    #[test]
    fn classifies_dismissals() {
        let res: R<Vec<R<Value>>> = Ok(vec![
            Ok(Value::Null),
            Err(Error::Other("not_found: Service not found.".into())),
            Err(Error::Parse("missing success flag".into())),
        ]);
        assert_eq!(
            dismissal_outcomes(3, &res),
            ["deleted", "refused", "unconfirmed"]
        );
        // A session that failed may have dismissed any of them.
        assert_eq!(
            dismissal_outcomes(2, &Err(Error::Timeout)),
            ["unconfirmed", "unconfirmed"]
        );
    }

    #[test]
    fn buckets_history() {
        let states = vec![
            ("10".to_string(), 0),
            ("20".to_string(), 50),
            ("unavailable".to_string(), 80),
        ];
        let points = bucket_history(&states, 0, 100, 3);
        assert_eq!(points[0], json!({ "time": 0, "value": 10.0 }));
        assert_eq!(points[1], json!({ "time": 50, "value": 20.0 }));
        assert_eq!(points[2], json!({ "time": 100, "value": null }));
    }

    #[test]
    fn maps_calendar_notifications_and_forecasts() {
        let e = map_calendar_event(&json!({
            "start": { "date": "2026-03-01" }, "end": { "date": "2026-03-02" }, "summary": "Holiday", "description": null, "location": "Home"
        }))
        .unwrap();
        assert!(e.is_all_day);
        assert_eq!(e.title, "Holiday");
        assert_eq!(e.location.as_deref(), Some("Home"));
        let e = map_calendar_event(&json!({
            "start": { "dateTime": "2026-03-01T10:00:00+01:00" }, "end": { "dateTime": "2026-03-01T11:00:00+01:00" }, "summary": "Call", "description": "x", "location": null
        }))
        .unwrap();
        assert!(!e.is_all_day);
        assert_eq!(e.start_date.to_rfc3339(), "2026-03-01T09:00:00+00:00");

        let n = map_notifications(
            &json!([{ "notification_id": "a", "created_at": "2026-01-01T00:00:00Z", "title": "  ", "message": "Hello" }]),
            "http://ha/",
        );
        assert_eq!(n[0].title, "Home Assistant");
        assert_eq!(n[0].body, "Hello");

        let f = map_forecast(
            &json!({ "response": { "weather.home": { "forecast": [{ "datetime": "2026-01-02T00:00:00Z", "condition": "sunny", "temperature": 12.5, "templow": 3 }] } } }),
            "weather.home",
        );
        assert_eq!(f[0]["condition"], "sunny");
        assert_eq!(f[0]["temperatureHigh"], 12.5);
        assert_eq!(f[0]["precipitationProbability"], Value::Null);
    }

    #[test]
    fn checks_entity_ids() {
        assert!(valid_entity_id("light.living_room"));
        assert!(!valid_entity_id("light"));
        assert!(!valid_entity_id("light.Living"));
        assert!(Selection::parse("").is_ok());
        assert!(Selection::parse(&json!({ "areaIds": vec!["a"; 51] }).to_string()).is_err());
    }

    /// A pretend Home Assistant WebSocket server: answers the handshake, the auth exchange
    /// and each command from `answer(command)`.
    async fn fake_ha(answer: fn(&Value) -> Value) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (s, _) = listener.accept().await.unwrap();
                tokio::spawn(serve(s, answer));
            }
        });
        format!("http://{addr}")
    }

    async fn serve(mut s: tokio::net::TcpStream, answer: fn(&Value) -> Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        {
            let mut req = Vec::new();
            while !req.ends_with(b"\r\n\r\n") {
                let mut b = [0u8; 1];
                s.read_exact(&mut b).await.unwrap();
                req.push(b[0]);
            }
            let req = String::from_utf8_lossy(&req).to_lowercase();
            assert!(req.starts_with("get /api/websocket"));
            assert!(req.contains("upgrade: websocket"));
            s.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: x\r\n\r\n").await.unwrap();
            let send = |v: Value| {
                let p = v.to_string().into_bytes();
                let mut f = vec![0x81u8];
                if p.len() < 126 {
                    f.push(p.len() as u8);
                } else {
                    f.push(126);
                    f.extend_from_slice(&(p.len() as u16).to_be_bytes());
                }
                f.extend(p);
                f
            };
            s.write_all(&send(json!({ "type": "auth_required" })))
                .await
                .unwrap();
            loop {
                let Ok((_, op, payload)) = ws_read(&mut s).await else {
                    break;
                };
                if op == 8 {
                    break;
                }
                let msg: Value = serde_json::from_slice(&payload).unwrap();
                if msg["type"] == "auth" {
                    let ok = msg["access_token"] == "secret";
                    s.write_all(&send(
                        json!({ "type": if ok { "auth_ok" } else { "auth_invalid" } }),
                    ))
                    .await
                    .unwrap();
                    continue;
                }
                let mut res = answer(&msg);
                res["id"] = msg["id"].clone();
                res["type"] = json!("result");
                s.write_all(&send(res)).await.unwrap();
            }
        }
    }

    async fn ws_read(s: &mut tokio::net::TcpStream) -> std::io::Result<(bool, u8, Vec<u8>)> {
        use tokio::io::AsyncReadExt;
        let mut head = [0u8; 2];
        s.read_exact(&mut head).await?;
        let mut len = u64::from(head[1] & 0x7F);
        if len == 126 {
            let mut b = [0u8; 2];
            s.read_exact(&mut b).await?;
            len = u64::from(u16::from_be_bytes(b));
        }
        let mut mask = [0u8; 4];
        s.read_exact(&mut mask).await?;
        let mut p = vec![0u8; len as usize];
        s.read_exact(&mut p).await?;
        p.iter_mut()
            .enumerate()
            .for_each(|(i, b)| *b ^= mask[i % 4]);
        Ok((true, head[0] & 0x0F, p))
    }

    fn ctx(url: &str, token: &str) -> Ctx {
        std::sync::Arc::new(Context {
            integ: Integration {
                id: "ha".into(),
                name: "HA".into(),
                kind: "homeAssistant".into(),
                url: url.into(),
                external_url: String::new(),
                secrets: [("apiKey".to_string(), token.to_string())]
                    .into_iter()
                    .collect(),
            },
            client: reqwest::Client::new(),
        })
    }

    #[tokio::test]
    async fn talks_to_home_assistant_over_websocket() {
        let url = fake_ha(|cmd| match cmd["type"].as_str().unwrap() {
            "get_states" => json!({ "success": true, "result": [
                { "entity_id": "light.kitchen", "state": "on", "attributes": { "friendly_name": "Kitchen" }, "last_changed": "2026-01-01T00:00:00Z", "last_updated": "2026-01-01T00:00:00Z" },
                { "entity_id": "person.ann", "state": "home", "attributes": {}, "last_changed": "2026-01-01T00:00:00Z", "last_updated": "2026-01-01T00:00:00Z" },
            ] }),
            "config/area_registry/list" => json!({ "success": true, "result": [{ "area_id": "kitchen", "name": "Kitchen" }] }),
            "config/floor_registry/list" => json!({ "success": false, "error": { "code": "unknown_command", "message": "Unknown command." } }),
            "config/device_registry/list" => json!({ "success": true, "result": [] }),
            "config/entity_registry/list_for_display" => json!({ "success": true, "result": { "entities": [{ "ei": "light.kitchen", "ai": "kitchen" }] } }),
            "call_service" => json!({ "success": true, "result": { "context": { "id": "c-1" } } }),
            _ => json!({ "success": false, "error": { "code": "unknown_command", "message": "?" } }),
        })
        .await;
        let c = ctx(&url, "secret");
        let snap = snapshot(
            &c,
            &Selection {
                area_ids: vec!["kitchen".into()],
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(snap.entities.len(), 1);
        assert_eq!(snap.entities[0].area_id.as_deref(), Some("kitchen"));
        assert_eq!(snap.areas[0].name, "Kitchen");

        let url = fake_ha(|cmd| match cmd["type"].as_str().unwrap() {
            "get_states" => json!({ "success": true, "result": [
                { "entity_id": "light.kitchen", "state": "on", "attributes": { "supported_color_modes": ["brightness"] }, "last_changed": "2026-01-01T00:00:00Z", "last_updated": "2026-01-01T00:00:00Z" },
            ] }),
            "call_service" => {
                assert_eq!(cmd["service_data"], json!({ "brightness_pct": 40.0 }));
                assert_eq!(cmd["target"]["entity_id"], "light.kitchen");
                json!({ "success": true, "result": { "context": { "id": "c-1" } } })
            }
            _ => json!({ "success": false, "error": { "code": "unauthorized", "message": "Admin only" } }),
        })
        .await;
        let out = action_value(ctx(&url, "secret"), json!({ "entityId": "light.kitchen", "action": { "type": "setBrightness", "value": 40 } })).await.unwrap();
        assert_eq!(out, json!({ "contextId": "c-1" }));

        let url = fake_ha(|_| json!({ "success": true, "result": null })).await;
        assert!(matches!(
            ws::session(&ctx(&url, "wrong"), &[]).await,
            Err(Error::Unauthorized)
        ));
    }
}
