//! Homey: devices, flows and zones as smart home entities, with actions, Insights history and
//! hub stats. Ported from Homarr's homey/homey-integration.ts and homey-normalize.ts.
//!
//! Homey devices are mapped onto Home Assistant's entity model (see `homeassistant::smart`):
//! one primary entity per device (light, cover, climate, …) plus one entity per remaining
//! capability (sensors, switches, numbers, selects), and flows as automations.

use std::collections::{HashMap, HashSet};

use reqwest::Method;
use serde_json::{Map, Value, json};

use super::homeassistant::smart::{self, Action, Area, Entity, Selection, Snapshot};
use super::util::{opt_text, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("homey", AdapterAuth::Static(HttpAuth::Bearer("apiKey")));
    r.test.insert("homey", |c| Box::pin(test(c)));
    r.stats.insert("homey", |c| Box::pin(stats(c)));
    r.smart_home_state
        .insert("homey", |c, s| Box::pin(snapshot_value(c, s)));
    r.smart_home_action
        .insert("homey", |c, v| Box::pin(action_value(c, v)));
    r.extra
        .insert(("homey", "catalog"), |c, _| Box::pin(catalog_value(c)));
    r.extra
        .insert(("homey", "history"), |c, v| Box::pin(history_value(c, v)));
    // Homey has no weather forecasts.
    r.extra.insert(("homey", "forecast"), |_, _| {
        Box::pin(async { Ok(json!([])) })
    });
}

fn authed(c: &Ctx, method: Method, path: &str) -> R<reqwest::RequestBuilder> {
    Ok(c.request(method, path).bearer_auth(c.secret("apiKey")?))
}

async fn get_json(c: &Ctx, path: &str) -> R<Value> {
    c.json(authed(c, Method::GET, path)?).await
}

/// Endpoints that need extra API key scopes: missing data instead of an error.
async fn get_optional(c: &Ctx, path: &str, query: &[(&str, String)]) -> Value {
    match authed(c, Method::GET, path) {
        Ok(req) => c.json(req.query(query)).await.unwrap_or(Value::Null),
        Err(_) => Value::Null,
    }
}

async fn send(c: &Ctx, method: Method, path: &str, body: Value) -> R<()> {
    c.ok(authed(c, method, path)?.json(&body)).await
}

async fn test(c: Ctx) -> R<()> {
    let v = get_json(&c, "/api/manager/devices/device/").await?;
    if !v.is_object() {
        return Err(Error::Parse("expected Homey devices".into()));
    }
    Ok(())
}

// --- raw data --------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Flow {
    id: String,
    name: String,
    enabled: bool,
    triggerable: bool,
    broken: bool,
    advanced: bool,
}

fn devices_of(v: &Value) -> Vec<Value> {
    v.as_object()
        .map(|o| {
            o.values()
                .filter(|d| d["id"].is_string() && d["class"].is_string())
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

fn flows_of(v: &Value, advanced: bool) -> Vec<Flow> {
    v.as_object()
        .into_iter()
        .flat_map(|o| o.values())
        .filter_map(|f| {
            Some(Flow {
                id: opt_text(&f["id"])?,
                name: text(&f["name"]),
                enabled: f["enabled"] != false,
                triggerable: f["triggerable"] != false,
                broken: f["broken"] == true,
                advanced,
            })
        })
        .collect()
}

async fn devices(c: &Ctx) -> R<Vec<Value>> {
    Ok(devices_of(
        &get_json(c, "/api/manager/devices/device/").await?,
    ))
}

/// Flows are optional: API keys without the flow scope still expose devices.
async fn flows(c: &Ctx) -> Vec<Flow> {
    let (basic, advanced) = tokio::join!(
        get_optional(c, "/api/manager/flow/flow/", &[]),
        get_optional(c, "/api/manager/flow/advancedflow/", &[])
    );
    let mut out = flows_of(&basic, false);
    out.extend(flows_of(&advanced, true));
    out
}

async fn areas(c: &Ctx) -> R<Vec<Area>> {
    Ok(normalize_zones(
        &get_json(c, "/api/manager/zones/zone/").await?,
    ))
}

async fn records(c: &Ctx) -> R<Vec<Record>> {
    let (d, f) = tokio::join!(devices(c), flows(c));
    let mut r = normalize_devices(&d?);
    r.extend(normalize_flows(&f));
    Ok(r)
}

// --- normalization (homey-normalize.ts) -------------------------------------------------------

/// Homey reports light temperature as 0 (cold) to 1 (warm).
const WARMEST_KELVIN: f64 = 2700.0;
const COLDEST_KELVIN: f64 = 6500.0;

fn kelvin_to_homey(k: f64) -> f64 {
    ((COLDEST_KELVIN - k) / (COLDEST_KELVIN - WARMEST_KELVIN)).clamp(0.0, 1.0)
}

fn homey_to_kelvin(v: f64) -> f64 {
    (COLDEST_KELVIN - v.clamp(0.0, 1.0) * (COLDEST_KELVIN - WARMEST_KELVIN)).round()
}

fn hs_to_rgb(hue: f64, sat: f64) -> [i64; 3] {
    let h = (hue.clamp(0.0, 1.0) * 6.0) % 6.0;
    let c = sat.clamp(0.0, 1.0);
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = 1.0 - c;
    let (r, g, b) = match h {
        h if h < 1.0 => (c, x, 0.0),
        h if h < 2.0 => (x, c, 0.0),
        h if h < 3.0 => (0.0, c, x),
        h if h < 4.0 => (0.0, x, c),
        h if h < 5.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [
        ((r + m) * 255.0).round() as i64,
        ((g + m) * 255.0).round() as i64,
        ((b + m) * 255.0).round() as i64,
    ]
}

fn rgb_to_hs([r, g, b]: [i64; 3]) -> (f64, f64) {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let max = r.max(g).max(b);
    let delta = max - r.min(g).min(b);
    let mut hue = 0.0;
    if delta > 0.0 {
        hue = if max == r {
            ((g - b) / delta) % 6.0
        } else if max == g {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
    }
    let hue = (if hue < 0.0 { hue + 6.0 } else { hue } / 6.0) % 1.0;
    (hue, if max == 0.0 { 0.0 } else { delta / max })
}

/// camelCase and punctuation to snake_case, as entity ids need.
fn slug(s: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = s.chars().collect();
    for (i, &ch) in chars.iter().enumerate() {
        if ch.is_ascii_uppercase()
            && i > 0
            && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit())
        {
            out.push('_');
        }
        out.push(ch.to_ascii_lowercase());
    }
    let mut cleaned = String::new();
    for ch in out.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            cleaned.push(ch);
        } else if !cleaned.ends_with('_') {
            cleaned.push('_');
        }
    }
    let t = cleaned.trim_matches('_').to_string();
    if t.is_empty() { "x".into() } else { t }
}

fn cap<'a>(d: &'a Value, id: &str) -> Option<&'a Value> {
    d["capabilitiesObj"].get(id).filter(|c| c.is_object())
}
fn c_num(c: Option<&Value>) -> Option<f64> {
    c.and_then(|c| c["value"].as_f64())
        .filter(|n| n.is_finite())
}
fn c_bool(c: Option<&Value>) -> Option<bool> {
    c.and_then(|c| c["value"].as_bool())
}
fn c_text(c: Option<&Value>) -> Option<String> {
    c.and_then(|c| c["value"].as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}
fn c_pct(c: Option<&Value>) -> Option<f64> {
    c_num(c).map(|v| (v * 100.0).round())
}
fn setable(c: Option<&Value>) -> bool {
    c.is_some_and(|c| c["setable"] == true)
}
fn option_ids(c: Option<&Value>) -> Option<Vec<String>> {
    c.and_then(|c| c["values"].as_array()).map(|a| {
        a.iter()
            .filter_map(|o| o["id"].as_str().map(str::to_string))
            .collect()
    })
}
fn timestamp(v: &Value) -> i64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0) as i64,
        v => super::util::date(v)
            .map(|d| d.timestamp_millis())
            .unwrap_or(0),
    }
}
fn state_of(c: &Value) -> String {
    match &c["value"] {
        Value::Null => "unknown".into(),
        Value::String(s) if s.is_empty() => "unknown".into(),
        Value::Bool(b) => (if *b { "on" } else { "off" }).into(),
        Value::String(s) => s.clone(),
        v => {
            let n = v.as_f64().unwrap_or(0.0);
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{}", n as i64)
            } else {
                n.to_string()
            }
        }
    }
}

/// Homey stores many setpoints as 0..1 with a "%" unit; Homarr shows them as 0..100.
fn is_fraction_percent(c: &Value) -> bool {
    c["units"] == "%" && c["max"].as_f64() == Some(1.0)
}

#[derive(Default)]
struct A(Map<String, Value>);
impl A {
    fn set(mut self, k: &str, v: Option<impl Into<Value>>) -> Self {
        if let Some(v) = v {
            self.0.insert(k.into(), v.into());
        }
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    Light,
    Switch,
    Cover,
    Lock,
    Climate,
    Fan,
    Media,
    Vacuum,
    Button,
    Humidifier,
    WaterHeater,
    Alarm,
    Valve,
}

fn primary_role(d: &Value) -> Option<Role> {
    let class = d["class"].as_str().unwrap_or("");
    Some(match class {
        _ if class == "light" || d["virtualClass"] == "light" => Role::Light,
        "windowcoverings" | "blinds" | "curtain" | "sunshade" | "shutterblinds" | "garagedoor" => {
            Role::Cover
        }
        "lock" => Role::Lock,
        "thermostat" | "heater" | "airconditioning" | "heatpump" | "radiator" => Role::Climate,
        "waterheater" | "boiler" => Role::WaterHeater,
        "fan" | "airpurifier" | "airtreatment" => Role::Fan,
        "humidifier" | "dehumidifier" => Role::Humidifier,
        "speaker" | "tv" | "amplifier" | "settopbox" | "mediaplayer" => Role::Media,
        "vacuumcleaner" | "mop" => Role::Vacuum,
        "homealarm" => Role::Alarm,
        "watervalve" => Role::Valve,
        "button" => Role::Button,
        "sensor" | "smokealarm" | "doorbell" | "camera" | "remote" => return None,
        _ => Role::Switch,
    })
}

fn to_hvac(m: &str) -> String {
    if m == "fan" {
        "fan_only".into()
    } else {
        m.into()
    }
}
fn from_hvac(m: &str) -> String {
    if m == "fan_only" {
        "fan".into()
    } else {
        m.into()
    }
}

struct Primary {
    domain: &'static str,
    state: String,
    device_class: Option<String>,
    attributes: A,
    consumed: Vec<&'static str>,
}

fn build_switch(d: &Value) -> Option<Primary> {
    let onoff = cap(d, "onoff").filter(|c| setable(Some(c)))?;
    Some(Primary {
        domain: "switch",
        state: state_of(onoff),
        device_class: None,
        attributes: A::default(),
        consumed: vec!["onoff"],
    })
}

fn supports_motion(c: Option<&Value>, v: &str) -> bool {
    setable(c) && option_ids(c).is_none_or(|ids| ids.iter().any(|i| i == v))
}

fn build_primary(d: &Value, role: Role) -> Option<Primary> {
    let c = |id: &str| cap(d, id);
    match role {
        Role::Light => {
            let (onoff, dim) = (c("onoff"), c("dim"));
            if onoff.is_none() && dim.is_none() {
                return None;
            }
            let has_color = setable(c("light_hue")) && setable(c("light_saturation"));
            let has_temp = setable(c("light_temperature"));
            let mut modes: Vec<&str> = Vec::new();
            if has_color {
                modes.push("hs");
            }
            if has_temp {
                modes.push("color_temp");
            }
            if modes.is_empty() {
                modes.push(if setable(dim) { "brightness" } else { "onoff" });
            }
            let uses_temp = has_temp
                && (!has_color || c_text(c("light_mode")).as_deref() == Some("temperature"));
            let on = c_bool(onoff).unwrap_or(c_num(dim).unwrap_or(0.0) > 0.0);
            Some(Primary {
                domain: "light",
                state: (if on { "on" } else { "off" }).into(),
                device_class: None,
                attributes: A::default()
                    .set("brightness", c_pct(dim))
                    .set("colorModes", Some(json!(modes)))
                    .set(
                        "colorMode",
                        Some(if uses_temp { "color_temp" } else { modes[0] }),
                    )
                    .set(
                        "rgbColor",
                        (has_color && !uses_temp).then(|| {
                            json!(hs_to_rgb(
                                c_num(c("light_hue")).unwrap_or(0.0),
                                c_num(c("light_saturation")).unwrap_or(0.0)
                            ))
                        }),
                    )
                    .set(
                        "colorTempKelvin",
                        if uses_temp {
                            c_num(c("light_temperature")).map(homey_to_kelvin)
                        } else {
                            None
                        },
                    )
                    .set("minColorTempKelvin", has_temp.then_some(WARMEST_KELVIN))
                    .set("maxColorTempKelvin", has_temp.then_some(COLDEST_KELVIN)),
                consumed: vec![
                    "onoff",
                    "dim",
                    "light_hue",
                    "light_saturation",
                    "light_temperature",
                    "light_mode",
                ],
            })
        }
        Role::Switch => build_switch(d),
        Role::Cover => {
            let (position, motion, closed, tilt, garage) = (
                c("windowcoverings_set"),
                c("windowcoverings_state"),
                c("windowcoverings_closed"),
                c("windowcoverings_tilt_set"),
                c("garagedoor_closed"),
            );
            if position.is_none() && motion.is_none() && closed.is_none() && garage.is_none() {
                return None;
            }
            let pos = c_pct(position);
            let is_closed = c_bool(garage).or(match pos {
                None => c_bool(closed),
                Some(p) => Some(p <= 0.0),
            });
            let state = match (is_closed, c_text(motion).as_deref()) {
                (Some(true), _) => "closed",
                (Some(false), _) => "open",
                (None, Some("up")) => "opening",
                (None, Some("down")) => "closing",
                (None, Some("idle")) => "idle",
                _ => "unknown",
            };
            let can_set = [position, closed, garage].iter().any(|c| setable(*c));
            let features = (if can_set || supports_motion(motion, "up") {
                1
            } else {
                0
            }) | (if can_set || supports_motion(motion, "down") {
                2
            } else {
                0
            }) | (if setable(position) { 4 } else { 0 })
                | (if supports_motion(motion, "idle") {
                    8
                } else {
                    0
                })
                | (if setable(tilt) { 128 } else { 0 });
            Some(Primary {
                domain: "cover",
                state: state.into(),
                device_class: if garage.is_some() {
                    Some("garage".into())
                } else {
                    opt_text(&d["virtualClass"])
                },
                attributes: A::default()
                    .set("supportedFeatures", Some(features))
                    .set("position", pos)
                    .set("coverPositionUnknown", is_closed.is_none().then_some(true))
                    .set("tiltPosition", c_pct(tilt)),
                consumed: vec![
                    "windowcoverings_set",
                    "windowcoverings_state",
                    "windowcoverings_closed",
                    "windowcoverings_tilt_set",
                    "garagedoor_closed",
                ],
            })
        }
        Role::Lock => {
            let locked = c("locked")?;
            Some(Primary {
                domain: "lock",
                state: match c_bool(Some(locked)) {
                    None => "unknown",
                    Some(true) => "locked",
                    Some(false) => "unlocked",
                }
                .into(),
                device_class: None,
                attributes: A::default(),
                consumed: vec!["locked"],
            })
        }
        Role::Climate => {
            let target = c("target_temperature");
            let mode = c("thermostat_mode");
            if target.is_none() && mode.is_none() && c("target_temperature_min").is_none() {
                return None;
            }
            let onoff = c("onoff");
            let fan = if setable(c("thermostat_fan_speed")) {
                c("thermostat_fan_speed")
            } else {
                c("fan_mode")
            };
            let (low, high) = (c("target_temperature_min"), c("target_temperature_max"));
            let has_range = setable(low) && setable(high);
            let humidity = c("target_humidity");
            let modes: Vec<String> = if setable(mode) {
                option_ids(mode)
                    .unwrap_or_default()
                    .iter()
                    .map(|m| to_hvac(m))
                    .collect()
            } else {
                vec![]
            };
            let mut hvac: Vec<String> = Vec::new();
            if setable(onoff) {
                hvac.push("off".into());
            }
            for m in if modes.is_empty() {
                vec!["heat".to_string()]
            } else {
                modes
            } {
                if !hvac.contains(&m) {
                    hvac.push(m);
                }
            }
            let state = if c_bool(onoff) == Some(false) {
                "off".into()
            } else {
                c_text(mode)
                    .map(|m| to_hvac(&m))
                    .unwrap_or_else(|| "heat".into())
            };
            let mut consumed = vec!["onoff", "target_temperature", "thermostat_mode"];
            if setable(fan) {
                consumed.push(if fan.is_some_and(|f| f["id"] == "thermostat_fan_speed") {
                    "thermostat_fan_speed"
                } else {
                    "fan_mode"
                });
            }
            if has_range {
                consumed.extend(["target_temperature_min", "target_temperature_max"]);
            }
            if setable(humidity) {
                consumed.push("target_humidity");
            }
            let f = |c: Option<&Value>, k: &str| c.and_then(|c| c[k].as_f64());
            Some(Primary {
                domain: "climate",
                state,
                device_class: None,
                attributes: A::default()
                    .set(
                        "supportedFeatures",
                        Some(
                            (if setable(target) { 1 } else { 0 })
                                | (if has_range { 2 } else { 0 })
                                | (if setable(humidity) { 4 } else { 0 }),
                        ),
                    )
                    .set("currentTemperature", c_num(c("measure_temperature")))
                    .set("targetTemperature", c_num(target))
                    .set(
                        "targetTemperatureLow",
                        if has_range { c_num(low) } else { None },
                    )
                    .set(
                        "targetTemperatureHigh",
                        if has_range { c_num(high) } else { None },
                    )
                    .set("minTemperature", f(target, "min").or(f(low, "min")))
                    .set("maxTemperature", f(target, "max").or(f(high, "max")))
                    .set("temperatureStep", f(target, "step"))
                    .set(
                        "temperatureUnit",
                        target
                            .or(low)
                            .and_then(|c| c["units"].as_str())
                            .map(str::to_string),
                    )
                    .set("currentHumidity", c_num(c("measure_humidity")))
                    .set(
                        "targetHumidity",
                        if setable(humidity) {
                            c_pct(humidity)
                        } else {
                            None
                        },
                    )
                    .set("hvacModes", Some(json!(hvac)))
                    .set("fanMode", if setable(fan) { c_text(fan) } else { None })
                    .set(
                        "fanModes",
                        if setable(fan) {
                            option_ids(fan).map(|v| json!(v))
                        } else {
                            None
                        },
                    ),
                consumed,
            })
        }
        Role::Fan => {
            let onoff = c("onoff").filter(|c| setable(Some(c)))?;
            let (speed, osc) = (c("fan_speed"), c("oscillating"));
            Some(Primary {
                domain: "fan",
                state: state_of(onoff),
                device_class: None,
                attributes: A::default()
                    .set(
                        "supportedFeatures",
                        Some(
                            (if setable(speed) { 1 } else { 0 })
                                | (if setable(osc) { 2 } else { 0 }),
                        ),
                    )
                    .set("percentage", c_pct(speed))
                    .set("oscillating", c_bool(osc)),
                consumed: vec!["onoff", "fan_speed", "oscillating"],
            })
        }
        Role::Media => {
            let (onoff, playing, volume) = (c("onoff"), c("speaker_playing"), c("volume_set"));
            if onoff.is_none() && playing.is_none() && volume.is_none() {
                return None;
            }
            let state = if c_bool(onoff) == Some(false) {
                "off"
            } else if playing.is_some() {
                if c_bool(playing) == Some(true) {
                    "playing"
                } else {
                    "paused"
                }
            } else if onoff.is_some() {
                "on"
            } else {
                "idle"
            };
            let features = (if setable(playing) { 1 | 16384 } else { 0 })
                | (if setable(volume) { 4 } else { 0 })
                | (if setable(c("volume_mute")) { 8 } else { 0 })
                | (if setable(c("speaker_prev")) { 16 } else { 0 })
                | (if setable(c("speaker_next")) { 32 } else { 0 })
                | (if setable(onoff) { 128 | 256 } else { 0 })
                | (if setable(c("media_input")) { 2048 } else { 0 });
            let repeat = c_text(c("speaker_repeat")).and_then(|r| match r.as_str() {
                "none" => Some("off"),
                "track" => Some("one"),
                "playlist" => Some("all"),
                _ => None,
            });
            Some(Primary {
                domain: "media_player",
                state: state.into(),
                device_class: Some((if d["class"] == "tv" { "tv" } else { "speaker" }).into()),
                attributes: A::default()
                    .set("supportedFeatures", Some(features))
                    .set("mediaTitle", c_text(c("speaker_track")))
                    .set("mediaArtist", c_text(c("speaker_artist")))
                    .set("mediaAlbum", c_text(c("speaker_album")))
                    .set("volume", c_num(volume))
                    .set("isMuted", c_bool(c("volume_mute")))
                    .set("mediaDuration", c_num(c("speaker_duration")))
                    .set("mediaPosition", c_num(c("speaker_position")))
                    .set("shuffle", c_bool(c("speaker_shuffle")))
                    .set("repeat", repeat)
                    .set("mediaSource", c_text(c("media_input")))
                    .set(
                        "sources",
                        if setable(c("media_input")) {
                            option_ids(c("media_input")).map(|v| json!(v))
                        } else {
                            None
                        },
                    ),
                consumed: vec![
                    "onoff",
                    "speaker_playing",
                    "speaker_next",
                    "speaker_prev",
                    "speaker_track",
                    "speaker_artist",
                    "speaker_album",
                    "speaker_duration",
                    "speaker_position",
                    "speaker_shuffle",
                    "speaker_repeat",
                    "speaker_stop",
                    "media_input",
                    "volume_set",
                    "volume_mute",
                    "volume_up",
                    "volume_down",
                ],
            })
        }
        Role::Vacuum => {
            let (vs, onoff) = (c("vacuumcleaner_state"), c("onoff"));
            if !setable(vs) && !setable(onoff) {
                return None;
            }
            let state = if vs.is_some() {
                match c_text(vs).as_deref() {
                    Some("cleaning" | "spot_cleaning") => "cleaning",
                    Some("docked" | "charging") => "docked",
                    _ => "idle",
                }
            } else if c_bool(onoff) == Some(true) {
                "cleaning"
            } else if c_bool(c("docked")) == Some(true) {
                "docked"
            } else {
                "idle"
            };
            Some(Primary {
                domain: "vacuum",
                state: state.into(),
                device_class: None,
                attributes: A::default().set("batteryLevel", c_num(c("measure_battery"))),
                consumed: vec!["vacuumcleaner_state", "onoff", "docked"],
            })
        }
        Role::Button => {
            let b = c("button").filter(|b| setable(Some(b)))?;
            Some(Primary {
                domain: "button",
                state: pressed_state(b),
                device_class: None,
                attributes: A::default(),
                consumed: vec!["button"],
            })
        }
        Role::Humidifier => {
            let onoff = c("onoff").filter(|c| setable(Some(c)))?;
            let target = c("target_humidity");
            let s = setable(target);
            Some(Primary {
                domain: "humidifier",
                state: state_of(onoff),
                device_class: opt_text(&d["class"]),
                attributes: A::default()
                    .set("currentHumidity", c_num(c("measure_humidity")))
                    .set("targetHumidity", if s { c_pct(target) } else { None })
                    .set("minHumidity", s.then_some(0))
                    .set("maxHumidity", s.then_some(100)),
                consumed: vec!["onoff", "target_humidity"],
            })
        }
        Role::WaterHeater => {
            let (target, mode, onoff) = (
                c("target_temperature"),
                c("heater_operation_mode"),
                c("onoff"),
            );
            if target.is_none() && mode.is_none() && onoff.is_none() {
                return None;
            }
            let state = c_text(mode).unwrap_or_else(|| {
                (if c_bool(onoff) == Some(false) {
                    "off"
                } else {
                    "on"
                })
                .into()
            });
            Some(Primary {
                domain: "water_heater",
                state,
                device_class: None,
                attributes: A::default()
                    .set("currentTemperature", c_num(c("measure_temperature")))
                    .set("targetTemperature", c_num(target))
                    .set("minTemperature", target.and_then(|t| t["min"].as_f64()))
                    .set("maxTemperature", target.and_then(|t| t["max"].as_f64()))
                    .set(
                        "temperatureUnit",
                        target.and_then(|t| t["units"].as_str()).map(str::to_string),
                    )
                    .set("mode", c_text(mode))
                    .set(
                        "modes",
                        if setable(mode) {
                            option_ids(mode).map(|v| json!(v))
                        } else {
                            None
                        },
                    ),
                consumed: vec!["onoff", "target_temperature", "heater_operation_mode"],
            })
        }
        Role::Alarm => {
            let a = c("homealarm_state")?;
            let state = match c_text(Some(a)).as_deref() {
                Some("armed") => "armed_away",
                Some("partially_armed") => "armed_home",
                Some("disarmed") => "disarmed",
                _ => "unknown",
            };
            Some(Primary {
                domain: "alarm_control_panel",
                state: state.into(),
                device_class: None,
                // Arm home (1) maps to "partially_armed", arm away (2) to "armed".
                attributes: A::default()
                    .set(
                        "supportedFeatures",
                        Some(if setable(Some(a)) { 3 } else { 0 }),
                    )
                    .set("codeRequired", Some(false)),
                consumed: vec!["homealarm_state"],
            })
        }
        Role::Valve => {
            let (onoff, position) = (c("onoff"), c("valve_position"));
            if onoff.is_none() && position.is_none() {
                return None;
            }
            let pos = c_pct(position);
            let mut state = if c_bool(onoff) == Some(true) {
                "open"
            } else {
                "closed"
            };
            if let (None, Some(p)) = (onoff, pos) {
                state = if p > 0.0 { "open" } else { "closed" };
            }
            Some(Primary {
                domain: "valve",
                state: state.into(),
                device_class: None,
                attributes: A::default().set("position", pos),
                consumed: vec!["onoff", "valve_position"],
            })
        }
    }
}

fn pressed_state(c: &Value) -> String {
    let t = timestamp(&c["lastUpdated"]);
    if t > 0 {
        chrono::DateTime::from_timestamp_millis(t)
            .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
            .unwrap_or_else(|| "idle".into())
    } else {
        "idle".into()
    }
}

fn sensor_class(base: &str) -> Option<&'static str> {
    Some(match base {
        "measure_temperature" => "temperature",
        "measure_humidity" => "humidity",
        "measure_power" => "power",
        "measure_apparent_power" => "apparent_power",
        "measure_voltage" => "voltage",
        "measure_current" => "current",
        "measure_battery" => "battery",
        "measure_pressure" => "pressure",
        "measure_luminance" => "illuminance",
        "measure_co2" => "carbon_dioxide",
        "measure_co" => "carbon_monoxide",
        "measure_pm25" => "pm25",
        "measure_pm10" => "pm10",
        "measure_noise" => "sound_pressure",
        "measure_rain" => "precipitation",
        "measure_wind_strength" | "measure_gust_strength" => "wind_speed",
        "meter_power" => "energy",
        "meter_gas" => "gas",
        "meter_water" => "water",
        _ => return None,
    })
}

fn binary_class(base: &str) -> Option<&'static str> {
    Some(match base {
        "alarm_motion" => "motion",
        "alarm_contact" => "door",
        "alarm_smoke" | "alarm_fire" => "smoke",
        "alarm_water" => "moisture",
        "alarm_battery" => "battery",
        "alarm_tamper" => "tamper",
        "alarm_heat" => "heat",
        "alarm_co" => "carbon_monoxide",
        "alarm_co2" => "gas",
        "alarm_presence" => "presence",
        "alarm_vibration" => "vibration",
        _ => return None,
    })
}

struct Secondary {
    domain: &'static str,
    state: String,
    device_class: Option<String>,
    state_class: Option<String>,
    unit: Option<String>,
    attributes: A,
}

fn build_secondary(c: &Value) -> Option<Secondary> {
    let id = c["id"].as_str().unwrap_or("");
    let base = id.split('.').next().unwrap_or(id);
    let measurement = base.starts_with("measure_") || base.starts_with("meter_");
    let units = opt_text(&c["units"]);
    let sensor = || Secondary {
        domain: "sensor",
        state: state_of(c),
        device_class: sensor_class(base).map(str::to_string),
        state_class: if base.starts_with("meter_") {
            Some("total_increasing".into())
        } else if measurement {
            Some("measurement".into())
        } else {
            None
        },
        unit: units.clone(),
        attributes: A::default(),
    };
    let plain = |domain, state, attributes, unit| Secondary {
        domain,
        state,
        device_class: None,
        state_class: None,
        unit,
        attributes,
    };
    let is_setable = setable(Some(c));
    match c["type"].as_str()? {
        "boolean" => {
            if is_setable && c["getable"] == false {
                return Some(plain("button", pressed_state(c), A::default(), None));
            }
            Some(Secondary {
                domain: if is_setable {
                    "switch"
                } else {
                    "binary_sensor"
                },
                state: state_of(c),
                device_class: if is_setable {
                    None
                } else {
                    binary_class(base)
                        .map(str::to_string)
                        .or_else(|| base.starts_with("alarm_").then(|| "problem".into()))
                },
                state_class: None,
                unit: None,
                attributes: A::default(),
            })
        }
        "number" => {
            if !is_setable || measurement {
                return Some(sensor());
            }
            if is_fraction_percent(c) {
                let state = c["value"]
                    .as_f64()
                    .map(|v| ((v * 100.0).round() as i64).to_string())
                    .unwrap_or_else(|| "unknown".into());
                let min = (c["min"].as_f64().unwrap_or(0.0) * 100.0).round();
                return Some(plain(
                    "number",
                    state,
                    A::default()
                        .set("min", Some(min))
                        .set("max", Some(100))
                        .set("step", Some(1)),
                    Some("%".into()),
                ));
            }
            Some(plain(
                "number",
                state_of(c),
                A::default()
                    .set("min", c["min"].as_f64())
                    .set("max", c["max"].as_f64())
                    .set("step", c["step"].as_f64()),
                units,
            ))
        }
        "enum" => {
            if !is_setable {
                return Some(sensor());
            }
            Some(plain(
                "select",
                state_of(c),
                A::default().set("options", option_ids(Some(c)).map(|v| json!(v))),
                None,
            ))
        }
        "string" => Some(sensor()),
        _ => None,
    }
}

#[derive(Clone, Debug)]
enum Target {
    Device {
        role: Role,
        device: Value,
    },
    Capability {
        device: Value,
        capability_id: String,
    },
    Flow(Flow),
}

#[derive(Clone, Debug)]
struct Record {
    entity: Entity,
    target: Target,
    hidden: bool,
}

fn unique_id(used: &mut HashSet<String>, candidate: String) -> String {
    let mut id = candidate.clone();
    let mut n = 2;
    while used.contains(&id) {
        id = format!("{candidate}_{n}");
        n += 1;
    }
    used.insert(id.clone());
    id
}

fn normalize_devices(devices: &[Value]) -> Vec<Record> {
    let mut used = HashSet::new();
    let mut records = Vec::new();
    let mut sorted: Vec<&Value> = devices.iter().collect();
    sorted.sort_by(|a, b| text(&a["id"]).cmp(&text(&b["id"])));
    for d in sorted {
        let caps: Vec<&Value> = d["capabilitiesObj"]
            .as_object()
            .map(|o| o.values().filter(|c| c["id"].is_string()).collect())
            .unwrap_or_default();
        let device_updated = caps
            .iter()
            .map(|c| timestamp(&c["lastUpdated"]))
            .max()
            .unwrap_or(0)
            .max(0);
        let available = d["available"] != false;
        let device_slug = slug(&text(&d["id"]));
        let hidden = d["hidden"] == true;
        let name = text(&d["name"]);
        let zone = opt_text(&d["zone"]);
        let device_ref = |entity_name: Option<String>| smart::EntityDevice {
            id: text(&d["id"]),
            name: name.clone(),
            entity_name,
        };
        let role = primary_role(d);
        let mut primary = role.and_then(|r| build_primary(d, r));
        let mut primary_role = role;
        if primary.is_none() && role.is_some_and(|r| r != Role::Switch) {
            primary = build_switch(d);
            primary_role = Some(Role::Switch);
        }
        let consumed: HashSet<&str> = primary
            .as_ref()
            .map(|p| p.consumed.iter().copied().collect())
            .unwrap_or_default();
        if let (Some(p), Some(role)) = (primary, primary_role) {
            let updated = p
                .consumed
                .iter()
                .filter_map(|id| cap(d, id))
                .map(|c| timestamp(&c["lastUpdated"]))
                .max()
                .filter(|t| *t > 0)
                .unwrap_or(device_updated);
            let mut attrs = A::default()
                .set("batteryLevel", c_num(cap(d, "measure_battery")))
                .0;
            attrs.extend(p.attributes.0);
            records.push(Record {
                hidden,
                target: Target::Device {
                    role,
                    device: d.clone(),
                },
                entity: Entity {
                    id: unique_id(&mut used, format!("{}.{device_slug}", p.domain)),
                    domain: p.domain.into(),
                    name: name.clone(),
                    area_id: zone.clone(),
                    device: Some(device_ref(None)),
                    state: if available {
                        p.state
                    } else {
                        "unavailable".into()
                    },
                    device_class: p.device_class,
                    last_changed: updated,
                    last_updated: updated,
                    attributes: attrs,
                    ..Default::default()
                },
            });
        }
        for c in caps {
            let id = text(&c["id"]);
            if consumed.contains(id.as_str()) {
                continue;
            }
            // Apps use capabilities that are neither readable nor settable as internal markers.
            if c["getable"] == false && !setable(Some(c)) {
                continue;
            }
            let Some(s) = build_secondary(c) else {
                continue;
            };
            let updated = Some(timestamp(&c["lastUpdated"]))
                .filter(|t| *t > 0)
                .unwrap_or(device_updated);
            let title = opt_text(&c["title"]).unwrap_or_else(|| id.clone());
            records.push(Record {
                hidden: hidden || c["maintenanceAction"] == true,
                target: Target::Capability {
                    device: d.clone(),
                    capability_id: id.clone(),
                },
                entity: Entity {
                    id: unique_id(
                        &mut used,
                        format!("{}.{device_slug}_{}", s.domain, slug(&id)),
                    ),
                    domain: s.domain.into(),
                    // The capability comes first so truncated names of one device's sensors stay distinguishable.
                    name: format!("{title} · {name}"),
                    area_id: zone.clone(),
                    device: Some(device_ref(Some(title.clone()))),
                    state: if available {
                        s.state
                    } else {
                        "unavailable".into()
                    },
                    device_class: s.device_class,
                    state_class: s.state_class,
                    unit: s.unit,
                    last_changed: updated,
                    last_updated: updated,
                    attributes: s.attributes.0,
                    ..Default::default()
                },
            });
        }
    }
    records
}

fn normalize_flows(flows: &[Flow]) -> Vec<Record> {
    let mut list: Vec<&Flow> = flows
        .iter()
        .filter(|f| f.triggerable && !f.broken)
        .collect();
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list.into_iter()
        .map(|f| Record {
            hidden: false,
            target: Target::Flow(f.clone()),
            entity: Entity {
                id: format!("automation.{}", slug(&f.id)),
                domain: "automation".into(),
                name: f.name.clone(),
                state: (if f.enabled { "on" } else { "off" }).into(),
                ..Default::default()
            },
        })
        .collect()
}

fn normalize_zones(v: &Value) -> Vec<Area> {
    let mut areas: Vec<Area> = v
        .as_object()
        .into_iter()
        .flat_map(|o| o.values())
        .filter_map(|z| {
            let icon = z["icon"].as_str().filter(|s| !s.is_empty()).map(|i| {
                if i.starts_with("bedroom") {
                    "bedroom".to_string()
                } else if ["garden", "terrace", "balcony", "outside", "yard", "patio"].contains(&i)
                {
                    "outside".into()
                } else if i == "study" {
                    "office".into()
                } else {
                    slug(i)
                }
            });
            Some(Area {
                id: opt_text(&z["id"])?,
                name: text(&z["name"]),
                icon,
                ..Default::default()
            })
        })
        .collect();
    areas.sort_by_key(|a| a.name.to_lowercase());
    areas
}

fn select_records(records: &[Record], sel: &Selection) -> R<Vec<Record>> {
    let by_id: HashMap<&str, &Record> = records.iter().map(|r| (r.entity.id.as_str(), r)).collect();
    let explicit = sel
        .entity_ids
        .iter()
        .filter_map(|id| by_id.get(id.as_str()).copied());
    let domains: Option<HashSet<&str>> =
        (!sel.domains.is_empty()).then(|| sel.domains.iter().map(String::as_str).collect());
    let areas: Option<HashSet<&str>> =
        (!sel.area_ids.is_empty()).then(|| sel.area_ids.iter().map(String::as_str).collect());
    let excluded: HashSet<&str> = sel.excluded_entity_ids.iter().map(String::as_str).collect();
    let include_all = sel.entity_ids.is_empty() && areas.is_none();
    let implicit = records.iter().filter(|r| {
        if r.hidden || excluded.contains(r.entity.id.as_str()) {
            return false;
        }
        if domains
            .as_ref()
            .is_some_and(|d| !d.contains(r.entity.domain.as_str()))
        {
            return false;
        }
        if let Some(areas) = &areas {
            return r
                .entity
                .area_id
                .as_deref()
                .is_some_and(|a| areas.contains(a));
        }
        include_all
    });
    let mut seen = HashSet::new();
    let out: Vec<Record> = explicit
        .chain(implicit)
        .filter(|r| seen.insert(r.entity.id.clone()))
        .cloned()
        .collect();
    smart::check_limit(out.len())?;
    Ok(out)
}

// --- capabilities ----------------------------------------------------------------------------

async fn snapshot(c: &Ctx, sel: &Selection) -> R<Snapshot> {
    let (records, areas) = tokio::join!(records(c), areas(c));
    let (records, areas) = (records?, areas?);
    let entities: Vec<Entity> = select_records(&records, sel)?
        .into_iter()
        .map(|r| r.entity)
        .collect();
    let used: HashSet<&str> = entities
        .iter()
        .filter_map(|e| e.area_id.as_deref())
        .chain(sel.area_ids.iter().map(String::as_str))
        .collect();
    let areas = areas
        .into_iter()
        .filter(|a| used.contains(a.id.as_str()))
        .collect();
    Ok(Snapshot {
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
    let (records, areas) = tokio::join!(records(&c), areas(&c));
    let mut entities: Vec<Value> = records?
        .iter()
        .map(|r| {
            let e = &r.entity;
            json!({ "id": e.id, "domain": e.domain, "name": e.name, "areaId": e.area_id, "icon": e.icon, "deviceClass": e.device_class, "hidden": r.hidden })
        })
        .collect();
    entities.sort_by(|a, b| {
        text(&a["name"])
            .to_lowercase()
            .cmp(&text(&b["name"]).to_lowercase())
    });
    Ok(json!({ "entities": entities, "areas": areas?, "floors": [] }))
}

type Write = (String, Value);

fn w(id: &str, v: impl Into<Value>) -> Write {
    (id.to_string(), v.into())
}

/// Capability writes for an action (Homarr's toCapabilityWrites).
fn capability_writes(r: &Record, action: &Action) -> Option<Vec<Write>> {
    let e = &r.entity;
    let (role, d) = match &r.target {
        Target::Capability {
            device,
            capability_id,
        } => return secondary_writes(e, device, capability_id, action),
        Target::Device { role, device } => (*role, device),
        Target::Flow(_) => return None,
    };
    let has = |id: &str| setable(cap(d, id));
    let write = |id: &str, v: Value| has(id).then(|| vec![w(id, v)]);
    let power = |on: bool| write("onoff", json!(on));
    let is_on = e.state != "off";
    match role {
        Role::Light => match action {
            Action::Toggle => {
                power(!is_on).or_else(|| write("dim", json!(if is_on { 0 } else { 1 })))
            }
            Action::TurnOn => power(true).or_else(|| write("dim", json!(1))),
            Action::TurnOff => power(false).or_else(|| write("dim", json!(0))),
            Action::SetBrightness { value } => {
                if *value <= 0.0 {
                    power(false).or_else(|| write("dim", json!(0)))
                } else {
                    write("dim", json!(value.min(100.0) / 100.0))
                }
            }
            Action::SetColorTemp { value } => {
                let t = write("light_temperature", json!(kelvin_to_homey(*value)))?;
                Some(
                    write("light_mode", json!("temperature"))
                        .unwrap_or_default()
                        .into_iter()
                        .chain(t)
                        .collect(),
                )
            }
            Action::SetRgbColor { value } => {
                let (hue, sat) = rgb_to_hs(*value);
                if !has("light_hue") || !has("light_saturation") {
                    return None;
                }
                let mut out = write("light_mode", json!("color")).unwrap_or_default();
                out.extend([w("light_hue", hue), w("light_saturation", sat)]);
                Some(out)
            }
            _ => None,
        },
        Role::Switch | Role::Fan => match action {
            Action::Toggle => power(!is_on),
            Action::TurnOn => power(true),
            Action::TurnOff => power(false),
            Action::SetFanPercentage { value } => {
                if *value <= 0.0 {
                    return power(false);
                }
                let mut out = if is_on {
                    vec![]
                } else {
                    power(true).unwrap_or_default()
                };
                out.extend(write("fan_speed", json!(value.min(100.0) / 100.0)).unwrap_or_default());
                Some(out)
            }
            Action::SetOscillating { value } => write("oscillating", json!(value)),
            _ => None,
        },
        Role::Cover => cover_writes(d, e, action),
        Role::Lock => match action {
            Action::Lock { .. } => write("locked", json!(true)),
            Action::Unlock { .. } => write("locked", json!(false)),
            Action::Toggle => write("locked", json!(e.state != "locked")),
            _ => None,
        },
        Role::Climate => climate_writes(d, e, action),
        Role::Media => {
            let m = |id: &str, v: Value| write(id, v);
            match action {
                Action::MediaPlayPause => m("speaker_playing", json!(e.state != "playing")),
                Action::MediaPlay => m("speaker_playing", json!(true)),
                Action::MediaPause => m("speaker_playing", json!(false)),
                Action::MediaNext => m("speaker_next", json!(true)),
                Action::MediaPrevious => m("speaker_prev", json!(true)),
                Action::SetVolume { value } => m("volume_set", json!(value)),
                Action::SetMuted { value } => m("volume_mute", json!(value)),
                Action::SelectSource { value } => m("media_input", json!(value)),
                Action::TurnOn => m("onoff", json!(true)),
                Action::TurnOff => m("onoff", json!(false)),
                Action::Toggle => {
                    if has("onoff") {
                        m("onoff", json!(e.state == "off"))
                    } else {
                        m("speaker_playing", json!(e.state != "playing"))
                    }
                }
                _ => None,
            }
        }
        Role::Vacuum => {
            let vac = |state: &str, fallback: Option<bool>| {
                write("vacuumcleaner_state", json!(state)).or_else(|| fallback.and_then(power))
            };
            match action {
                Action::VacuumStart => vac("cleaning", Some(true)),
                Action::VacuumPause => vac("stopped", Some(false)),
                Action::VacuumReturn => vac("docked", None),
                Action::Toggle => {
                    if e.state == "cleaning" {
                        vac("stopped", Some(false))
                    } else {
                        vac("cleaning", Some(true))
                    }
                }
                _ => None,
            }
        }
        Role::Button => matches!(action, Action::Trigger | Action::Toggle)
            .then(|| write("button", json!(true)))
            .flatten(),
        Role::Humidifier => match action {
            Action::Toggle => power(!is_on),
            Action::TurnOn => power(true),
            Action::TurnOff => power(false),
            Action::SetHumidity { value } => write("target_humidity", json!(value / 100.0)),
            _ => None,
        },
        Role::WaterHeater => match action {
            Action::SetTemperature { value } => write("target_temperature", json!(value)),
            Action::SetMode { value } => write("heater_operation_mode", json!(value)),
            Action::Toggle => power(!is_on),
            Action::TurnOn => power(true),
            Action::TurnOff => power(false),
            _ => None,
        },
        Role::Alarm => match action {
            Action::AlarmDisarm { .. } => write("homealarm_state", json!("disarmed")),
            Action::AlarmArm { mode, .. } => write(
                "homealarm_state",
                json!(if mode == "away" {
                    "armed"
                } else {
                    "partially_armed"
                }),
            ),
            _ => None,
        },
        Role::Valve => {
            let open = |v: bool| {
                power(v).or_else(|| write("valve_position", json!(if v { 1 } else { 0 })))
            };
            match action {
                Action::Open => open(true),
                Action::Close => open(false),
                Action::Toggle => open(e.state == "closed"),
                Action::SetPosition { value } => write("valve_position", json!(value / 100.0)),
                _ => None,
            }
        }
    }
}

fn secondary_writes(e: &Entity, d: &Value, id: &str, action: &Action) -> Option<Vec<Write>> {
    let write = |v: Value| Some(vec![w(id, v)]);
    match e.domain.as_str() {
        "switch" => match action {
            Action::Toggle => write(json!(e.state != "on")),
            Action::TurnOn => write(json!(true)),
            Action::TurnOff => write(json!(false)),
            _ => None,
        },
        "button" => matches!(action, Action::Trigger | Action::Toggle).then(|| vec![w(id, true)]),
        "select" => match action {
            Action::SelectOption { value } if e.strings("options").contains(value) => {
                write(json!(value))
            }
            _ => None,
        },
        "number" => match action {
            Action::SetValue { value } => {
                if e.num("min").is_some_and(|m| *value < m)
                    || e.num("max").is_some_and(|m| *value > m)
                {
                    return None;
                }
                let frac = cap(d, id).is_some_and(is_fraction_percent);
                write(json!(if frac { value / 100.0 } else { *value }))
            }
            _ => None,
        },
        _ => None,
    }
}

fn cover_writes(d: &Value, e: &Entity, action: &Action) -> Option<Vec<Write>> {
    let motion = cap(d, "windowcoverings_state");
    let mv = |open: bool| -> Option<Vec<Write>> {
        if setable(cap(d, "garagedoor_closed")) {
            return Some(vec![w("garagedoor_closed", !open)]);
        }
        let dir = if open { "up" } else { "down" };
        if supports_motion(motion, dir) {
            return Some(vec![w("windowcoverings_state", dir)]);
        }
        if setable(cap(d, "windowcoverings_closed")) {
            return Some(vec![w("windowcoverings_closed", !open)]);
        }
        if setable(cap(d, "windowcoverings_set")) {
            return Some(vec![w("windowcoverings_set", if open { 1 } else { 0 })]);
        }
        None
    };
    match action {
        Action::Open => mv(true),
        Action::Close => mv(false),
        Action::Toggle => mv(e.state == "closed"),
        Action::Stop => {
            supports_motion(motion, "idle").then(|| vec![w("windowcoverings_state", "idle")])
        }
        Action::SetPosition { value } => Some(vec![w("windowcoverings_set", value / 100.0)]),
        Action::SetTiltPosition { value } => {
            Some(vec![w("windowcoverings_tilt_set", value / 100.0)])
        }
        _ => None,
    }
}

fn climate_writes(d: &Value, e: &Entity, action: &Action) -> Option<Vec<Write>> {
    let modes = option_ids(cap(d, "thermostat_mode")).unwrap_or_default();
    let set = |id: &str| setable(cap(d, id));
    let set_mode = |mode: &str| -> Option<Vec<Write>> {
        let homey_mode = from_hvac(mode);
        if mode == "off" {
            if set("onoff") {
                return Some(vec![w("onoff", false)]);
            }
            return modes
                .iter()
                .any(|m| m == "off")
                .then(|| vec![w("thermostat_mode", "off")]);
        }
        let mut out = Vec::new();
        if set("onoff") && e.state == "off" {
            out.push(w("onoff", true));
        }
        if set("thermostat_mode") && modes.contains(&homey_mode) {
            out.push(w("thermostat_mode", homey_mode));
        }
        (!out.is_empty()).then_some(out)
    };
    match action {
        Action::SetTemperature { value } => {
            set("target_temperature").then(|| vec![w("target_temperature", *value)])
        }
        Action::SetHvacMode { value } => set_mode(value),
        Action::Toggle => {
            if e.state != "off" {
                return set_mode("off");
            }
            let mode = e.strings("hvacModes").into_iter().find(|m| m != "off")?;
            set_mode(&mode)
        }
        Action::TurnOn | Action::TurnOff => {
            set("onoff").then(|| vec![w("onoff", matches!(action, Action::TurnOn))])
        }
        Action::SetTemperatureRange { low, high } => {
            (set("target_temperature_min") && set("target_temperature_max")).then(|| {
                vec![
                    w("target_temperature_min", *low),
                    w("target_temperature_max", *high),
                ]
            })
        }
        Action::SetHumidity { value } => {
            set("target_humidity").then(|| vec![w("target_humidity", value / 100.0)])
        }
        Action::SetFanMode { value } => {
            if !e.strings("fanModes").contains(value) {
                return None;
            }
            let id = if set("thermostat_fan_speed") {
                "thermostat_fan_speed"
            } else {
                "fan_mode"
            };
            Some(vec![w(id, value.as_str())])
        }
        _ => None,
    }
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

async fn action_value(c: Ctx, v: Value) -> R<Value> {
    let (entity_id, action) = smart::parse_action_input(&v)?;
    let records = records(&c).await?;
    let record = records
        .iter()
        .find(|r| r.entity.id == entity_id)
        .ok_or_else(|| Error::Other(format!("Entity {entity_id} was not found")))?;
    if record.entity.state == "unavailable" {
        return Err(Error::Other(format!("Entity {entity_id} is unavailable")));
    }
    let not_supported = || {
        Error::Other(format!(
            "Action {} is not supported for {entity_id}",
            action.kind()
        ))
    };
    if !smart::supports(&record.entity, &action) {
        return Err(not_supported());
    }
    if let Target::Flow(flow) = &record.target {
        let path = format!(
            "/api/manager/flow/{}/{}",
            if flow.advanced {
                "advancedflow"
            } else {
                "flow"
            },
            enc(&flow.id)
        );
        let next = match action {
            Action::Trigger => {
                send(&c, Method::POST, &format!("{path}/trigger"), json!({})).await?;
                return Ok(json!({}));
            }
            Action::Toggle => !flow.enabled,
            Action::TurnOn => true,
            Action::TurnOff => false,
            _ => return Err(not_supported()),
        };
        send(&c, Method::PUT, &path, json!({ "enabled": next })).await?;
        return Ok(json!({}));
    }
    let writes = capability_writes(record, &action).ok_or_else(not_supported)?;
    let device_id = match &record.target {
        Target::Device { device, .. } | Target::Capability { device, .. } => text(&device["id"]),
        Target::Flow(_) => unreachable!(),
    };
    for (cap_id, value) in writes {
        send(
            &c,
            Method::PUT,
            &format!(
                "/api/manager/devices/device/{}/capability/{}",
                enc(&device_id),
                enc(&cap_id)
            ),
            json!({ "value": value }),
        )
        .await?;
    }
    Ok(json!({}))
}

async fn history_value(c: Ctx, v: Value) -> R<Value> {
    let (ids, hours, samples) = smart::history_input(&v);
    if ids.is_empty() {
        return Ok(json!([]));
    }
    let records = records(&c).await?;
    let resolution = [
        (1, "lastHour"),
        (6, "last6Hours"),
        (24, "last24Hours"),
        (168, "last7Days"),
        (336, "last14Days"),
        (744, "last31Days"),
    ]
    .iter()
    .find(|(h, _)| *h >= hours)
    .map(|(_, r)| *r)
    .unwrap_or("last31Days");
    let end = chrono::Utc::now().timestamp_millis();
    let start = end - i64::from(hours) * 3_600_000;
    let mut out = Vec::new();
    for id in &ids {
        let target = records
            .iter()
            .find(|r| &r.entity.id == id)
            .map(|r| &r.target);
        let Some(Target::Capability {
            device,
            capability_id,
        }) = target
        else {
            out.push(json!({ "entityId": id, "points": [] }));
            continue;
        };
        let owner = format!("homey:device:{}", text(&device["id"]));
        // Energy-monitored devices log their power reading as energy_power.
        let logs: Vec<&str> = if capability_id == "measure_power" {
            vec!["measure_power", "energy_power"]
        } else {
            vec![capability_id]
        };
        let mut entries = None;
        for log in logs {
            let v = get_optional(
                &c,
                &format!("/api/manager/insights/log/{owner}/{owner}:{log}/entry"),
                &[("resolution", resolution.to_string())],
            )
            .await;
            if v["values"].is_array() {
                entries = Some(v);
                break;
            }
        }
        let Some(entries) = entries else {
            out.push(json!({ "entityId": id, "points": [] }));
            continue;
        };
        let scale = if cap(device, capability_id)
            .is_some_and(|c| setable(Some(c)) && is_fraction_percent(c))
        {
            100.0
        } else {
            1.0
        };
        out.push(json!({ "entityId": id, "points": insight_points(&entries, scale, start, end, samples) }));
    }
    Ok(json!(out))
}

fn insight_points(entries: &Value, scale: f64, start: i64, end: i64, samples: usize) -> Vec<Value> {
    let mut obs: Vec<(String, i64)> = entries["values"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| {
            (
                e["v"]
                    .as_f64()
                    .map(|v| (v * scale).to_string())
                    .unwrap_or_default(),
                super::util::date(&e["t"])
                    .map(|d| d.timestamp_millis())
                    .unwrap_or(0),
            )
        })
        .collect();
    obs.sort_by_key(|o| o.1);
    // Coarse resolutions return entries before the window; only the latest of them is still current.
    let before = obs.iter().rev().find(|o| o.1 < start).cloned();
    let mut list: Vec<(String, i64)> = before.into_iter().collect();
    list.extend(obs.into_iter().filter(|o| o.1 >= start));
    smart::bucket_history(&list, start, end, samples)
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let date = [("date", chrono::Local::now().format("%Y-%m-%d").to_string())];
    let (devs, flows, live, day, system) = tokio::join!(
        devices(&c),
        flows(&c),
        get_optional(&c, "/api/manager/energy/live", &[]),
        get_optional(&c, "/api/manager/energy/report/day", &date),
        get_optional(&c, "/api/manager/system/", &[]),
    );
    Ok(compute_stats(&devs?, flows.len(), &live, &day, &system))
}

fn compute_stats(
    devs: &[Value],
    flows: usize,
    live: &Value,
    day: &Value,
    system: &Value,
) -> Vec<Stat> {
    let lights = normalize_devices(devs)
        .into_iter()
        .filter(|r| r.entity.domain == "light" && r.entity.state == "on")
        .count();
    let available: Vec<&Value> = devs.iter().filter(|d| d["available"] != false).collect();
    let value = |d: &Value, id: &str| {
        cap(d, id)
            .map(|c| c["value"].clone())
            .unwrap_or(Value::Null)
    };
    let batteries_low = available
        .iter()
        .filter(|d| {
            value(d, "alarm_battery") == true
                || value(d, "measure_battery")
                    .as_f64()
                    .is_some_and(|l| l < 20.0)
        })
        .count();
    let open = available
        .iter()
        .filter(|d| value(d, "alarm_contact") == true)
        .count();
    let alarms = available
        .iter()
        .filter(|d| {
            d["capabilitiesObj"]
                .as_object()
                .into_iter()
                .flat_map(|o| o.values())
                .any(|c| {
                    let id = c["id"].as_str().unwrap_or("");
                    id.starts_with("alarm_")
                        && !id.starts_with("alarm_battery")
                        && !id.starts_with("alarm_contact")
                        && c["value"] == true
                })
        })
        .count();
    let mut out = vec![
        stat("Devices", devs.len()),
        stat("Unavailable devices", devs.len() - available.len()),
        stat("Lights on", lights),
        stat("Flows", flows),
    ];
    let mut opt = |label: &str, v: Option<String>| {
        if let Some(v) = v {
            out.push(stat(label, v));
        }
    };
    let fmt = |n: f64| super::util::thousands(n);
    opt(
        "Power usage",
        live["totalConsumed"]["W"]
            .as_f64()
            .map(|w| format!("{} W", fmt(w))),
    );
    opt(
        "Power generated",
        live["totalGenerated"]["W"]
            .as_f64()
            .map(|w| format!("{} W", fmt(w))),
    );
    opt(
        "Energy used today",
        day["electricity"]["consumedPeriod"]
            .as_f64()
            .map(|k| format!("{k:.1} kWh")),
    );
    opt(
        "Energy generated today",
        day["electricity"]["generatedPeriod"]
            .as_f64()
            .map(|k| format!("{k:.1} kWh")),
    );
    opt("Batteries low", Some(batteries_low.to_string()));
    opt("Open doors and windows", Some(open.to_string()));
    opt("Devices with active alarms", Some(alarms.to_string()));
    opt("Homey uptime", system["uptime"].as_f64().map(format_uptime));
    let cores = system["cpus"].as_array().map(Vec::len).unwrap_or(0);
    opt(
        "Homey CPU load",
        system["loadavg"][0]
            .as_f64()
            .filter(|_| cores > 0)
            .map(|l| format!("{}%", (l / cores as f64 * 1000.0).round() / 10.0)),
    );
    opt(
        "Homey memory usage",
        match (system["totalmem"].as_f64(), system["freemem"].as_f64()) {
            (Some(t), Some(f)) if t > 0.0 => {
                Some(format!("{}%", ((t - f) / t * 1000.0).round() / 10.0))
            }
            _ => None,
        },
    );
    opt(
        "Homey temperature",
        system["videoCoreTemperature"]
            .as_f64()
            .map(|t| format!("{t:.1} °C")),
    );
    opt("Homey version", opt_text(&system["homeyVersion"]));
    out
}

fn format_uptime(secs: f64) -> String {
    let s = secs as i64;
    let (d, h, m) = (s / 86_400, (s % 86_400) / 3_600, (s % 3_600) / 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_devices() -> Vec<Value> {
        devices_of(&json!({
            "dev-1": {
                "id": "dev-1", "name": "Desk lamp", "zone": "z1", "class": "light",
                "capabilitiesObj": {
                    "onoff": { "id": "onoff", "type": "boolean", "value": true, "setable": true, "getable": true, "lastUpdated": 1000 },
                    "dim": { "id": "dim", "type": "number", "value": 0.5, "setable": true, "getable": true, "min": 0, "max": 1, "units": "%" },
                    "light_temperature": { "id": "light_temperature", "type": "number", "value": 0, "setable": true },
                    "measure_power": { "id": "measure_power", "type": "number", "title": "Power", "value": 7.5, "units": "W", "getable": true, "lastUpdated": "2026-01-01T00:00:00Z" },
                    "alarm_battery": { "id": "alarm_battery", "type": "boolean", "value": false, "getable": true },
                },
            },
            "dev-2": {
                "id": "dev-2", "name": "Blinds", "zone": "z1", "class": "windowcoverings", "available": true,
                "capabilitiesObj": {
                    "windowcoverings_set": { "id": "windowcoverings_set", "type": "number", "value": 0.3, "setable": true },
                    "windowcoverings_state": { "id": "windowcoverings_state", "type": "enum", "value": "idle", "setable": true,
                        "values": [{ "id": "up" }, { "id": "idle" }, { "id": "down" }] },
                },
            },
            "dev-3": {
                "id": "dev-3", "name": "Thermostat", "class": "thermostat", "available": false,
                "capabilitiesObj": {
                    "target_temperature": { "id": "target_temperature", "type": "number", "value": 21, "setable": true, "min": 5, "max": 30, "units": "°C" },
                    "measure_temperature": { "id": "measure_temperature", "type": "number", "value": 19.5, "getable": true },
                },
            },
        }))
    }

    #[test]
    fn normalizes_devices() {
        let r = normalize_devices(&sample_devices());
        let light = r.iter().find(|r| r.entity.id == "light.dev_1").unwrap();
        assert_eq!(light.entity.state, "on");
        assert_eq!(light.entity.num("brightness"), Some(50.0));
        assert_eq!(light.entity.num("colorTempKelvin"), Some(6500.0));
        assert_eq!(light.entity.attributes["colorModes"], json!(["color_temp"]));
        let power = r
            .iter()
            .find(|r| r.entity.id == "sensor.dev_1_measure_power")
            .unwrap();
        assert_eq!(power.entity.name, "Power · Desk lamp");
        // Both belong to the lamp: the light is the device itself, the power its own reading.
        let lamp = |entity_name: Option<&str>| {
            Some(smart::EntityDevice {
                id: "dev-1".into(),
                name: "Desk lamp".into(),
                entity_name: entity_name.map(str::to_string),
            })
        };
        assert_eq!(light.entity.device, lamp(None));
        assert_eq!(power.entity.device, lamp(Some("Power")));
        assert_eq!(power.entity.state, "7.5");
        assert_eq!(power.entity.device_class.as_deref(), Some("power"));
        assert_eq!(power.entity.state_class.as_deref(), Some("measurement"));
        let battery = r
            .iter()
            .find(|r| r.entity.id == "binary_sensor.dev_1_alarm_battery")
            .unwrap();
        assert_eq!(battery.entity.device_class.as_deref(), Some("battery"));
        let cover = r.iter().find(|r| r.entity.id == "cover.dev_2").unwrap();
        assert_eq!(cover.entity.state, "open");
        assert_eq!(cover.entity.num("position"), Some(30.0));
        assert_eq!(cover.entity.num("supportedFeatures"), Some(15.0));
        let climate = r.iter().find(|r| r.entity.id == "climate.dev_3").unwrap();
        assert_eq!(climate.entity.state, "unavailable");
        assert_eq!(climate.entity.attributes["hvacModes"], json!(["heat"]));
    }

    #[test]
    fn writes_capabilities() {
        let r = normalize_devices(&sample_devices());
        let light = r.iter().find(|r| r.entity.id == "light.dev_1").unwrap();
        assert_eq!(
            capability_writes(light, &Action::Toggle),
            Some(vec![w("onoff", false)])
        );
        assert_eq!(
            capability_writes(light, &Action::SetBrightness { value: 25.0 }),
            Some(vec![w("dim", 0.25)])
        );
        let ct = capability_writes(light, &Action::SetColorTemp { value: 2700.0 }).unwrap();
        assert_eq!(ct, vec![w("light_temperature", 1.0)]);
        assert!(capability_writes(light, &Action::SetRgbColor { value: [255, 0, 0] }).is_none());
        let cover = r.iter().find(|r| r.entity.id == "cover.dev_2").unwrap();
        assert_eq!(
            capability_writes(cover, &Action::Close),
            Some(vec![w("windowcoverings_state", "down")])
        );
        assert_eq!(
            capability_writes(cover, &Action::Stop),
            Some(vec![w("windowcoverings_state", "idle")])
        );
    }

    #[test]
    fn selects_and_converts() {
        let mut r = normalize_devices(&sample_devices());
        r.extend(normalize_flows(&flows_of(
            &json!({ "f1": { "id": "Morning-Flow", "name": "Morning", "enabled": false } }),
            false,
        )));
        let flow = r.iter().find(|r| r.entity.domain == "automation").unwrap();
        assert_eq!(flow.entity.id, "automation.morning_flow");
        assert_eq!(flow.entity.state, "off");
        let room = Selection {
            area_ids: vec!["z1".into()],
            domains: vec!["light".into(), "cover".into()],
            ..Default::default()
        };
        let ids: Vec<String> = select_records(&r, &room)
            .unwrap()
            .into_iter()
            .map(|r| r.entity.id)
            .collect();
        assert_eq!(ids, vec!["light.dev_1", "cover.dev_2"]);
        assert_eq!(slug("myDeviceID-1"), "my_device_id_1");
        assert_eq!(hs_to_rgb(0.0, 1.0), [255, 0, 0]);
        let (h, s) = rgb_to_hs([0, 0, 255]);
        assert!((h - 2.0 / 3.0).abs() < 1e-9 && s == 1.0);
        assert_eq!(homey_to_kelvin(kelvin_to_homey(4000.0)), 4000.0);
    }

    #[test]
    fn computes_stats_and_history() {
        let s = compute_stats(
            &sample_devices(),
            2,
            &json!({ "totalConsumed": { "W": 1234 } }),
            &Value::Null,
            &json!({ "uptime": 90000, "homeyVersion": "12.1.0" }),
        );
        let get = |l: &str| s.iter().find(|x| x.label == l).map(|x| x.value.clone());
        assert_eq!(get("Devices").as_deref(), Some("3"));
        assert_eq!(get("Unavailable devices").as_deref(), Some("1"));
        assert_eq!(get("Lights on").as_deref(), Some("1"));
        assert_eq!(get("Power usage").as_deref(), Some("1,234 W"));
        assert_eq!(get("Homey uptime").as_deref(), Some("1d 1h"));
        assert_eq!(get("Homey version").as_deref(), Some("12.1.0"));
        assert!(get("Energy used today").is_none());
        let points = insight_points(
            &json!({ "values": [{ "t": "1970-01-01T00:00:00.000Z", "v": 0.2 }, { "t": "1970-01-01T00:00:00.100Z", "v": 0.4 }] }),
            100.0,
            50,
            150,
            2,
        );
        assert_eq!(points[0]["value"], 20.0);
        assert_eq!(points[1]["value"], 40.0);
    }
}
