//! Glances: system health from Glances' REST API (v4).
//! Ported from Homarr's glances/glances-integration.ts.
//!
//! The version is read once and kept per integration, as Homarr's session store does. CPU
//! temperature and S.M.A.R.T. data are optional: Glances answers 400 when the SMART plugin
//! is off, so failures there never fail the whole call.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use serde_json::Value;

use super::util::{num, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("glances", |c| Box::pin(test(c)));
    r.health_system.insert("glances", |c| Box::pin(system(c)));
    r.stats.insert("glances", |c| {
        Box::pin(async move { Ok(super::util::system_stats(&system(c).await?)) })
    });
}

static VERSIONS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

async fn test(c: Ctx) -> R<()> {
    c.ok(c.get("/api/4/status").header("User-Agent", "Hearth"))
        .await
}

async fn version(c: &Ctx) -> R<String> {
    if let Some(v) = VERSIONS.lock().unwrap().get(&c.integ.id) {
        return Ok(v.clone());
    }
    let v = c.text(c.get("/api/4/version")).await?;
    let v = serde_json::from_str::<String>(&v).unwrap_or(v);
    VERSIONS
        .lock()
        .unwrap()
        .insert(c.integ.id.clone(), v.clone());
    Ok(v)
}

async fn optional(c: &Ctx, path: &str) -> Option<Value> {
    c.json::<Value>(c.get(path)).await.ok()
}

async fn system(c: Ctx) -> R<SystemHealthMonitoring> {
    let (version, all, sensors, smart) = tokio::join!(
        version(&c),
        c.json::<Value>(c.get("/api/4/all")),
        optional(&c, "/api/4/sensors"),
        optional(&c, "/api/4/smart"),
    );
    let mut s = map(&all?, version?)?;
    s.cpu_temp = sensors.as_ref().and_then(cpu_temp);
    s.smart = smart
        .as_ref()
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(smart_device).collect())
        .unwrap_or_default();
    Ok(s)
}

/// Glances formats uptime with Python's timedelta: "71 days, 9:51:35", "1 day, 9:50:23", "0:00:17".
fn parse_uptime(s: &str) -> Option<f64> {
    let (days, clock) = match s.split_once(", ") {
        Some((d, rest)) => (d.split_whitespace().next()?.parse::<f64>().ok()?, rest),
        None => (0.0, s),
    };
    let parts: Vec<f64> = clock
        .trim()
        .split(':')
        .map(|p| p.parse::<f64>().ok())
        .collect::<Option<_>>()?;
    let [h, m, sec] = parts[..] else { return None };
    Some(days * 86400.0 + h * 3600.0 + m * 60.0 + sec)
}

fn map(all: &Value, version: String) -> R<SystemHealthMonitoring> {
    let mem = &all["mem"];
    if !all["cpu"]["total"].is_number() || !mem.is_object() {
        return Err(Error::Parse("no CPU or memory stats".into()));
    }
    let uptime = all["uptime"]
        .as_str()
        .and_then(parse_uptime)
        .ok_or_else(|| Error::Parse("unreadable uptime".into()))?;
    let file_system = all["fs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| FileSystem {
            device_name: text(&f["device_name"]),
            used: format!("{}", num(&f["used"])),
            available: format!("{}", num(&f["free"])),
            percentage: num(&f["percent"]),
        })
        .collect();
    Ok(SystemHealthMonitoring {
        version,
        cpu_model_name: all["quicklook"]["cpu_name"]
            .as_str()
            .unwrap_or("Unknown")
            .to_string(),
        cpu_utilization: num(&all["cpu"]["total"]),
        mem_used_in_bytes: num(&mem["used"]),
        mem_available_in_bytes: num(&mem["total"]) - num(&mem["used"]),
        uptime,
        load_average: None,
        reboot_required: false,
        available_pkg_updates: 0,
        cpu_temp: None,
        file_system,
        smart: vec![],
    })
}

/// The "CPU" or "Package id 0" sensor, else the first temperature sensor.
fn cpu_temp(sensors: &Value) -> Option<f64> {
    let temps: Vec<&Value> = sensors
        .as_array()?
        .iter()
        .filter(|s| s["type"] == "temperature_core" || s["type"] == "temperature")
        .collect();
    ["CPU", "Package id 0"]
        .iter()
        .find_map(|label| temps.iter().find(|s| s["label"] == *label))
        .or(temps.first())
        .and_then(|s| s["value"].as_f64())
}

/// One disk from Glances' SMART plugin (pySMART). Every object value besides `DeviceName` is
/// an ATA attribute or an NVMe health log entry. Without ATA thresholds or an NVMe critical
/// warning there's no verdict, so the disk is left out.
fn smart_device(d: &Value) -> Option<SmartDisk> {
    let name = d["DeviceName"].as_str()?;
    let attrs: Vec<&Value> = d.as_object()?.values().filter(|v| v.is_object()).collect();
    let failed = attrs.iter().any(|a| {
        a["when_failed"]
            .as_str()
            .is_some_and(|w| !w.is_empty() && w != "-")
    });
    let critical = attrs
        .iter()
        .find(|a| a["key"] == "criticalWarning")
        .map(|a| &a["value"])
        .and_then(|v| match v {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        });
    let has_ata = attrs.iter().any(|a| a["when_failed"].is_string());
    if !has_ata && critical.is_none() {
        return None;
    }
    let healthy = !failed && critical.is_none_or(|c| c == 0.0);
    let temperature = attrs
        .iter()
        .find(|a| a["key"] == "_temperature")
        .and_then(|a| a["value"].as_f64())
        .or_else(|| {
            ["Temperature_Celsius", "Airflow_Temperature_Cel"]
                .iter()
                .find_map(|n| {
                    let raw = text(&attrs.iter().find(|a| a["name"] == *n)?["raw"]);
                    let digits: String = raw
                        .trim()
                        .chars()
                        .take_while(|c| c.is_ascii_digit() || *c == '-')
                        .collect();
                    digits.parse::<f64>().ok()
                })
        });
    Some(SmartDisk {
        device_name: format!("/dev/{}", name.split(' ').next().unwrap_or(name)),
        temperature,
        overall_status: if healthy { "PASSED" } else { "FAILED" }.into(),
        healthy,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_uptime_formats() {
        assert_eq!(
            parse_uptime("71 days, 9:51:35"),
            Some(71.0 * 86400.0 + 9.0 * 3600.0 + 51.0 * 60.0 + 35.0)
        );
        assert_eq!(parse_uptime("1 day, 0:00:01"), Some(86401.0));
        assert_eq!(parse_uptime("0:22:02"), Some(1322.0));
        assert_eq!(parse_uptime("nonsense"), None);
    }

    #[test]
    fn maps_all_stats() {
        let all = json!({
            "cpu": { "total": 12.5 },
            "percpu": [{ "cpu_number": 0, "total": 10 }],
            "mem": { "total": 1000, "used": 400, "free": 600 },
            "network": [{ "bytes_sent_rate_per_sec": 1, "bytes_recv_rate_per_sec": 2 }],
            "fs": [{ "device_name": "/dev/sda1", "used": 30, "free": 70, "size": 100, "percent": 30 }],
            "uptime": "2 days, 1:00:00",
            "quicklook": { "cpu_name": "Intel N100" }
        });
        let s = map(&all, "4.3.0".into()).unwrap();
        assert_eq!(s.cpu_model_name, "Intel N100");
        assert_eq!(
            (s.mem_used_in_bytes, s.mem_available_in_bytes),
            (400.0, 600.0)
        );
        assert_eq!(s.uptime, 2.0 * 86400.0 + 3600.0);
        assert_eq!(s.file_system[0].available, "70");
    }

    #[test]
    fn picks_cpu_temperature() {
        let sensors = json!([
            { "label": "acpitz 1", "value": 30, "type": "temperature_core" },
            { "label": "Package id 0", "value": 55, "type": "temperature_core" },
            { "label": "fan", "value": 1200, "type": "fan_speed" }
        ]);
        assert_eq!(cpu_temp(&sensors), Some(55.0));
        assert_eq!(
            cpu_temp(&json!([{ "label": "x", "value": 41, "type": "temperature" }])),
            Some(41.0)
        );
        assert_eq!(cpu_temp(&json!([])), None);
    }

    #[test]
    fn maps_smart_devices() {
        let ata = json!({
            "DeviceName": "sda Samsung SSD",
            "5": { "name": "Reallocated_Sector_Ct", "raw": "0", "when_failed": "-" },
            "194": { "name": "Temperature_Celsius", "raw": "35 (Min/Max 20/45)", "when_failed": "-" }
        });
        let d = smart_device(&ata).unwrap();
        assert_eq!(d.device_name, "/dev/sda");
        assert_eq!(d.temperature, Some(35.0));
        assert!(d.healthy);

        let nvme = json!({ "DeviceName": "nvme0 WD", "a": { "key": "criticalWarning", "value": 4 }, "b": { "key": "_temperature", "value": 48 } });
        let d = smart_device(&nvme).unwrap();
        assert!(!d.healthy);
        assert_eq!(d.overall_status, "FAILED");
        assert_eq!(d.temperature, Some(48.0));

        assert!(smart_device(&json!({ "DeviceName": "sdz" })).is_none());
    }
}
