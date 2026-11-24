//! PeaNUT: UPS devices from a NUT server, for the UPS widget.
//! Ported from Homarr's peanut/peanut-integration.ts and peanut-types.ts.
//!
//! PeaNUT answers each device as a flat map of NUT variables ("ups.status",
//! "battery.charge", …) whose values are strings or numbers. Basic auth is optional.

use reqwest::Method;
use serde_json::{Map, Value, json};

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("peaNut", |c| Box::pin(test(c)));
    r.ups.insert("peaNut", |c| Box::pin(summaries(c)));
    r.stats.insert("peaNut", |c| Box::pin(stats(c)));
}

async fn test(c: Ctx) -> R<()> {
    c.json::<Value>(c.authed(Method::GET, "/api/v1/devices")?)
        .await
        .map(|_| ())
}

/// A list of `UpsSummary`.
async fn summaries(c: Ctx) -> R<Value> {
    let v: Value = c
        .json(
            c.authed(Method::GET, "/api/v1/devices")?
                .query(&[("meta", "true")]),
        )
        .await?;
    map_devices(&v)
}

fn map_devices(v: &Value) -> R<Value> {
    let devices = v
        .as_array()
        .ok_or_else(|| Error::Parse("expected a list of devices".into()))?;
    let mut out = Vec::new();
    for (i, d) in devices.iter().enumerate() {
        let d = d
            .as_object()
            .ok_or_else(|| Error::Parse("expected device variables".into()))?;
        out.push(map_device(d, i));
    }
    Ok(Value::Array(out))
}

fn read_string(d: &Map<String, Value>, key: &str) -> Option<String> {
    let s = match d.get(key)? {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!s.is_empty()).then_some(s)
}

fn read_number(d: &Map<String, Value>, key: &str) -> Option<f64> {
    match d.get(key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) if !s.is_empty() => s.trim().parse::<f64>().ok().filter(|n| n.is_finite()),
        _ => None,
    }
}

/// The most critical NUT status flag wins.
fn parse_status(raw: Option<&str>) -> &'static str {
    let flags: Vec<String> = raw
        .unwrap_or("")
        .split_whitespace()
        .map(str::to_uppercase)
        .collect();
    let has = |f: &str| flags.iter().any(|x| x == f);
    if has("LB") {
        "lowBattery"
    } else if has("OB") {
        "onBattery"
    } else if has("OL") {
        if has("CHRG") { "charging" } else { "online" }
    } else {
        "unknown"
    }
}

fn map_device(d: &Map<String, Value>, index: usize) -> Value {
    let manufacturer = read_string(d, "device.mfr").or_else(|| read_string(d, "ups.mfr"));
    let model = read_string(d, "device.model").or_else(|| read_string(d, "ups.model"));
    let id = read_string(d, "peanut.device_id").unwrap_or_else(|| format!("ups-{index}"));
    let name = [manufacturer.as_deref(), model.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let n = |k: &str| read_number(d, k);
    json!({
        "id": id,
        "name": if name.is_empty() { id.clone() } else { name },
        "manufacturer": manufacturer,
        "model": model,
        "serial": read_string(d, "device.serial"),
        "status": parse_status(read_string(d, "ups.status").as_deref()),
        "batteryCharge": n("battery.charge"),
        "batteryRuntime": n("battery.runtime"),
        "batteryVoltage": n("battery.voltage"),
        "load": n("ups.load"),
        "inputVoltage": n("input.voltage"),
        "outputVoltage": n("output.voltage"),
        "power": n("ups.realpower").or_else(|| n("ups.power")),
        "temperature": n("ups.temperature"),
    })
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v = summaries(c).await?;
    let list = v.as_array().cloned().unwrap_or_default();
    let count = |s: &str| list.iter().filter(|u| u["status"] == s).count() as f64;
    Ok(vec![
        stat("UPS devices", thousands(list.len() as f64)),
        stat("On battery", thousands(count("onBattery"))),
        stat("Low battery", thousands(count("lowBattery"))),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_nut_variables() {
        let v = json!([{
            "device.mfr": "CyberPower", "device.model": "CP1500EPFCLCD", "device.serial": "ABC123",
            "ups.status": "OL CHRG", "ups.load": "23", "ups.realpower": "120", "ups.temperature": "31.5",
            "battery.charge": "100", "battery.runtime": "3720", "battery.voltage": "27.3",
            "input.voltage": "230", "output.voltage": "229",
            "peanut.device_id": "ups", "peanut.server": "localhost:3493"
        }]);
        let s = &map_devices(&v).unwrap()[0];
        assert_eq!(
            s,
            &json!({
                "id": "ups", "name": "CyberPower CP1500EPFCLCD", "manufacturer": "CyberPower", "model": "CP1500EPFCLCD",
                "serial": "ABC123", "status": "charging", "batteryCharge": 100.0, "batteryRuntime": 3720.0,
                "batteryVoltage": 27.3, "load": 23.0, "inputVoltage": 230.0, "outputVoltage": 229.0, "power": 120.0,
                "temperature": 31.5
            })
        );
    }

    #[test]
    fn falls_back_and_resolves_status() {
        let v = json!([{ "ups.status": "OB DISCHRG LB", "ups.power": 80, "battery.charge": "" }]);
        let s = &map_devices(&v).unwrap()[0];
        assert_eq!(s["id"], "ups-0");
        assert_eq!(s["name"], "ups-0");
        assert_eq!(s["status"], "lowBattery");
        assert_eq!(s["power"], 80.0);
        assert_eq!(s["batteryCharge"], Value::Null);
        assert_eq!(parse_status(Some("OB")), "onBattery");
        assert_eq!(parse_status(Some("ol")), "online");
        assert_eq!(parse_status(None), "unknown");
    }
}
