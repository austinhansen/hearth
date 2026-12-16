//! Glances: system health from Glances' REST API (v4 and v5).
//! Ported from Homarr's glances/glances-integration.ts.
//!
//! Glances 5 only serves `/api/5` and Glances 4 only `/api/4`. The version and API version
//! are detected once and kept per integration, as Homarr's session store does; if a call
//! fails, they're detected again in case Glances was upgraded or downgraded. Glances 5 wraps
//! list plugins as `{ "data": [...] }` and reports uptime in seconds; [`normalize_v5`] turns
//! its answers into Glances 4's shape so both share the mapping. CPU temperature and
//! S.M.A.R.T. data are optional: Glances answers 400 when the SMART plugin is off, so
//! failures there never fail the whole call.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use reqwest::RequestBuilder;
use serde_json::{Map, Value, json};

use super::util::{num, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("glances", |c| Box::pin(test(c)));
    r.health_system.insert("glances", |c| Box::pin(system(c)));
    r.stats.insert("glances", |c| {
        Box::pin(async move { Ok(super::util::system_stats(&system(c).await?)) })
    });
}

#[derive(Clone, Debug, PartialEq)]
struct Session {
    version: String,
    /// 4 or 5.
    api: u8,
}

static SESSIONS: LazyLock<Mutex<HashMap<String, Session>>> = LazyLock::new(Default::default);

fn get(c: &Ctx, path: &str) -> RequestBuilder {
    c.get(path).header("User-Agent", "Hearth")
}

async fn test(c: Ctx) -> R<()> {
    if probe(&c).await?.is_some_and(|s| s.api == 5) {
        return Ok(());
    }
    c.ok(get(&c, "/api/4/status")).await
}

/// Ask Glances 5 for its version. `None` when nothing answers there (404), so it's Glances 4.
async fn probe(c: &Ctx) -> R<Option<Session>> {
    let res = get(c, "/api/5/version").send().await?;
    let status = res.status();
    if status.is_success() {
        let v: Value = serde_json::from_slice(&res.bytes().await?)?;
        let version = v["version"]
            .as_str()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| Error::Parse("no Glances version".into()))?;
        return Ok(Some(Session {
            version: version.to_string(),
            api: 5,
        }));
    }
    if status.as_u16() == 404 {
        return Ok(None);
    }
    // A Glances 4 behind a proxy that refuses unknown paths.
    if matches!(status.as_u16(), 401 | 403)
        && let Ok(s) = glances4_version(c).await
        && is_glances4_version(&s.version)
    {
        return Ok(Some(s));
    }
    Err(Error::from_status(status))
}

fn is_glances4_version(v: &str) -> bool {
    v.strip_prefix("4.").is_some_and(|rest| {
        rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            && rest
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_.+-".contains(c))
    })
}

async fn glances4_version(c: &Ctx) -> R<Session> {
    let v = c.text(get(c, "/api/4/version")).await?;
    let v = v.trim();
    let v = v
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(v);
    Ok(Session {
        version: v.to_string(),
        api: 4,
    })
}

async fn detect(c: &Ctx) -> R<Session> {
    let s = match probe(c).await? {
        Some(s) => s,
        None => glances4_version(c).await?,
    };
    SESSIONS
        .lock()
        .unwrap()
        .insert(c.integ.id.clone(), s.clone());
    Ok(s)
}

async fn system(c: Ctx) -> R<SystemHealthMonitoring> {
    let stored = SESSIONS.lock().unwrap().get(&c.integ.id).cloned();
    let Some(session) = stored else {
        return system_for(&c, &detect(&c).await?).await;
    };
    match system_for(&c, &session).await {
        Ok(s) => Ok(s),
        Err(e) => match detect(&c).await {
            Ok(now) if now.api != session.api => system_for(&c, &now).await,
            _ => Err(e),
        },
    }
}

async fn optional(c: &Ctx, path: &str) -> Option<Value> {
    c.json::<Value>(get(c, path)).await.ok()
}

async fn system_for(c: &Ctx, session: &Session) -> R<SystemHealthMonitoring> {
    let api = session.api;
    let (sensors_path, smart_path) = (format!("/api/{api}/sensors"), format!("/api/{api}/smart"));
    let (all, sensors, smart) = tokio::join!(
        c.json::<Value>(get(c, &format!("/api/{api}/all"))),
        optional(c, &sensors_path),
        optional(c, &smart_path),
    );
    let (mut all, mut sensors, mut smart) = (all?, sensors, smart);
    if api == 5 {
        all = normalize_v5(all);
        sensors = sensors.map(unwrap_data);
        smart = smart.map(smart_v5);
    }
    let mut s = map(&all, session.version.clone())?;
    s.cpu_temp = sensors.as_ref().and_then(cpu_temp);
    s.smart = smart
        .as_ref()
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(smart_device).collect())
        .unwrap_or_default();
    Ok(s)
}

/// Glances 5 wraps list plugins as `{ "data": [...] }`.
fn unwrap_data(v: Value) -> Value {
    match v {
        Value::Object(mut m) => m.remove("data").unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

/// Glances 5's `/all` in Glances 4's shape: lists unwrapped, uptime as Python's timedelta text.
fn normalize_v5(all: Value) -> Value {
    let Value::Object(mut m) = all else {
        return all;
    };
    for key in ["fs", "sensors", "smart", "percpu", "network", "gpu"] {
        if let Some(v) = m.remove(key) {
            m.insert(key.into(), unwrap_data(v));
        }
    }
    // No uptime reading yet stays unknown.
    let secs = m.get("uptime").and_then(|u| u["seconds"].as_f64());
    m.insert(
        "uptime".into(),
        secs.map_or(Value::Null, |s| json!(format_uptime(s))),
    );
    Value::Object(m)
}

/// Seconds as Python's timedelta text ("2 days, 1:00:00"), which [`parse_uptime`] reads.
fn format_uptime(secs: f64) -> String {
    let total = secs.max(0.0) as u64;
    let (days, rest) = (total / 86400, total % 86400);
    let clock = format!("{}:{:02}:{:02}", rest / 3600, rest % 3600 / 60, rest % 60);
    match days {
        0 => clock,
        1 => format!("1 day, {clock}"),
        d => format!("{d} days, {clock}"),
    }
}

/// Glances 5 lists a disk's SMART attributes in an array instead of numbered keys.
fn smart_v5(v: Value) -> Value {
    let devices = unwrap_data(v);
    let Some(list) = devices.as_array() else {
        return Value::Null;
    };
    Value::Array(
        list.iter()
            .filter_map(|d| {
                let name = d["name"].as_str()?;
                let attrs = d["attributes"].as_array()?;
                let mut m: Map<String, Value> = attrs
                    .iter()
                    .enumerate()
                    .map(|(i, a)| (i.to_string(), a.clone()))
                    .collect();
                m.insert("DeviceName".into(), json!(name));
                Some(Value::Object(m))
            })
            .collect(),
    )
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

/// Glances leaves out plugins that are turned off, so CPU, memory and uptime may each be
/// missing; those readings are unavailable. A reply with none of them isn't Glances.
fn map(all: &Value, version: String) -> R<SystemHealthMonitoring> {
    let cpu = all["cpu"]["total"]
        .as_f64()
        .filter(|p| (0.0..=100.0).contains(p));
    let mem = &all["mem"];
    let memory = mem["total"]
        .as_f64()
        .zip(mem["used"].as_f64())
        .filter(|(total, used)| *total >= 0.0 && *used >= 0.0);
    let uptime = match &all["uptime"] {
        Value::Null => None,
        v => Some(
            v.as_str()
                .and_then(parse_uptime)
                .ok_or_else(|| Error::Parse("unreadable uptime".into()))?,
        ),
    };
    if cpu.is_none() && memory.is_none() && uptime.is_none() {
        return Err(Error::Parse("no CPU, memory or uptime stats".into()));
    }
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
        cpu_utilization: cpu,
        mem_used_in_bytes: memory.map(|(_, used)| used),
        mem_available_in_bytes: memory.map(|(total, used)| total - used),
        mem_total_in_bytes: None,
        uptime,
        load_average: None,
        reboot_required: None,
        available_pkg_updates: None,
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
        healthy: Some(healthy),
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
            (Some(400.0), Some(600.0))
        );
        assert_eq!(s.uptime, Some(2.0 * 86400.0 + 3600.0));
        assert_eq!(s.file_system[0].available, "70");
        assert_eq!((s.reboot_required, s.available_pkg_updates), (None, None));
    }

    #[test]
    fn keeps_partial_stats() {
        // The memory plugin turned off: CPU and uptime still come through.
        let s = map(
            &json!({ "cpu": { "total": 5 }, "uptime": "0:01:00" }),
            "4.3.0".into(),
        )
        .unwrap();
        assert_eq!(s.cpu_utilization, Some(5.0));
        assert_eq!(
            (s.mem_used_in_bytes, s.mem_available_in_bytes),
            (None, None)
        );
        let s = map(
            &json!({ "mem": { "total": 10, "used": 4 }, "uptime": "0:00:01" }),
            "4.3.0".into(),
        )
        .unwrap();
        assert_eq!(s.cpu_utilization, None);
        assert_eq!(s.mem_available_in_bytes, Some(6.0));
        assert!(map(&json!({}), "4.3.0".into()).is_err());
        assert!(
            map(
                &json!({ "cpu": { "total": 5 }, "uptime": "soon" }),
                "4.3.0".into()
            )
            .is_err()
        );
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
        assert_eq!(d.healthy, Some(true));

        let nvme = json!({ "DeviceName": "nvme0 WD", "a": { "key": "criticalWarning", "value": 4 }, "b": { "key": "_temperature", "value": 48 } });
        let d = smart_device(&nvme).unwrap();
        assert_eq!(d.healthy, Some(false));
        assert_eq!(d.overall_status, "FAILED");
        assert_eq!(d.temperature, Some(48.0));

        assert!(smart_device(&json!({ "DeviceName": "sdz" })).is_none());
    }

    #[test]
    fn maps_glances5_all_stats() {
        let all = json!({
            "cpu": { "total": 12.5, "cpucore": 4 },
            "percpu": { "data": [{ "cpu_number": 0, "total": null }] },
            "mem": { "total": 1000, "used": 400, "free": 600 },
            "network": { "data": [{ "bytes_sent": null, "bytes_recv": null }] },
            "fs": { "data": [{ "device_name": "/dev/sda1", "used": 30, "free": 70, "size": 100, "percent": 30 }] },
            "uptime": { "seconds": 176_461 },
            "quicklook": null,
            "gpu": { "data": [] }
        });
        let s = map(&normalize_v5(all), "5.0.0".into()).unwrap();
        assert_eq!(s.version, "5.0.0");
        assert_eq!(s.cpu_model_name, "Unknown");
        assert_eq!(s.cpu_utilization, Some(12.5));
        assert_eq!(s.uptime, Some(176_461.0));
        assert_eq!(s.file_system.len(), 1);
        assert_eq!(s.file_system[0].device_name, "/dev/sda1");
        assert_eq!(s.file_system[0].percentage, 30.0);
        // No uptime reading yet, and no file system list.
        let s = map(
            &normalize_v5(
                json!({ "cpu": { "total": 1 }, "mem": { "total": 1, "used": 1 }, "uptime": null }),
            ),
            "5.0.0".into(),
        )
        .unwrap();
        assert_eq!(s.uptime, None);
        assert!(s.file_system.is_empty());
    }

    #[test]
    fn formats_uptime_for_the_shared_parser() {
        assert_eq!(format_uptime(17.0), "0:00:17");
        assert_eq!(format_uptime(86401.0), "1 day, 0:00:01");
        for secs in [0.0, 59.0, 3600.0, 71.0 * 86400.0 + 35495.0] {
            assert_eq!(parse_uptime(&format_uptime(secs)), Some(secs));
        }
    }

    #[test]
    fn reads_glances5_sensors_and_smart() {
        let sensors = unwrap_data(json!({ "data": [
            { "label": "Package id 0", "value": 52, "type": "temperature_core" }
        ] }));
        assert_eq!(cpu_temp(&sensors), Some(52.0));
        let smart = smart_v5(json!({ "data": [{
            "name": "sda Samsung SSD",
            "attributes": [
                { "name": "Reallocated_Sector_Ct", "raw": "0", "when_failed": "-" },
                { "name": "Temperature_Celsius", "raw": "36", "when_failed": "-" }
            ]
        }] }));
        let d = smart_device(&smart[0]).unwrap();
        assert_eq!(d.device_name, "/dev/sda");
        assert_eq!(d.temperature, Some(36.0));
        assert_eq!(d.healthy, Some(true));
        assert_eq!(smart_v5(json!({ "data": null })), Value::Null);
    }

    #[test]
    fn recognises_glances4_versions() {
        assert!(is_glances4_version("4.3.0"));
        assert!(is_glances4_version("4.1.2_beta+1"));
        assert!(!is_glances4_version("5.0.0"));
        assert!(!is_glances4_version("4."));
        assert!(!is_glances4_version("<html>4.0</html>"));
    }
}
