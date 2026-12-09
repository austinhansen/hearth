//! Dash.: system health from dashdot's info and load endpoints.
//! Ported from Homarr's dashdot/dashdot-integration.ts.
//!
//! Dash. has no load average, so, like Homarr, we keep the CPU samples we read and average
//! the last 1, 5 and 15 of them (one per widget refresh, kept for 15 minutes).

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::util::{num, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("dashDot", |c| Box::pin(test(c)));
    r.health_system.insert("dashDot", |c| Box::pin(system(c)));
    r.stats.insert("dashDot", |c| {
        Box::pin(async move { Ok(super::util::system_stats(&system(c).await?)) })
    });
}

/// Per-integration CPU samples (average load across cores), newest first.
static HISTORY: LazyLock<Mutex<HashMap<String, VecDeque<(Instant, f64)>>>> =
    LazyLock::new(Default::default);

async fn test(c: Ctx) -> R<()> {
    c.json::<Value>(c.get("/info")).await.map(|_| ())
}

/// Some endpoints answer an empty body when that part of dashdot is turned off.
async fn optional_json(c: &Ctx, path: &str) -> R<Option<Value>> {
    let body = c.text(c.get(path)).await?;
    if body.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(serde_json::from_str(&body)?))
}

async fn system(c: Ctx) -> R<SystemHealthMonitoring> {
    let (info, cpu, ram, storage) = tokio::try_join!(
        c.json::<Value>(c.get("/info")),
        optional_json(&c, "/load/cpu"),
        c.json::<Value>(c.get("/load/ram")),
        optional_json(&c, "/load/storage"),
    )?;
    let cpu = cpu.unwrap_or(Value::Array(vec![]));
    let now = Instant::now();
    let history: Vec<f64> = {
        let mut all = HISTORY.lock().unwrap();
        let h = all.entry(c.integ.id.clone()).or_default();
        if cpu.as_array().is_some_and(|a| !a.is_empty()) {
            h.push_front((now, average_load(&cpu)));
        }
        h.retain(|(at, _)| now.duration_since(*at) < Duration::from_secs(15 * 60));
        h.truncate(100);
        h.iter().map(|(_, l)| *l).collect()
    };
    map(&info, &cpu, &ram, storage.as_ref(), &history)
}

fn average_load(cores: &Value) -> f64 {
    let cores = cores.as_array().map(Vec::as_slice).unwrap_or_default();
    if cores.is_empty() {
        return 0.0;
    }
    cores.iter().map(|c| num(&c["load"])).sum::<f64>() / cores.len() as f64
}

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        0.0
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}

fn map(
    info: &Value,
    cpu: &Value,
    ram: &Value,
    storage: Option<&Value>,
    history: &[f64],
) -> R<SystemHealthMonitoring> {
    if !info["os"].is_object() || !info["ram"].is_object() {
        return Err(Error::Parse("no system info".into()));
    }
    let cores = cpu.as_array().map(Vec::as_slice).unwrap_or_default();
    let temp = if cores.is_empty() {
        0.0
    } else {
        cores.iter().map(|c| num(&c["temp"])).sum::<f64>() / cores.len() as f64
    };
    let mem_used = num(&ram["load"]);
    let loads: Vec<f64> = storage
        .and_then(Value::as_array)
        .map(|a| a.iter().map(num).collect())
        .unwrap_or_default();
    let file_system = info["storage"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, s)| {
            let used = *loads.get(i)?;
            let size = num(&s["size"]);
            if !used.is_finite() || used < 0.0 || size <= 0.0 {
                return None;
            }
            let disks: Vec<String> = s["disks"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|d| text(&d["device"]))
                .collect();
            Some(FileSystem {
                device_name: format!("Storage {}: ({})", i + 1, disks.join(", ")),
                used: format!("{used}"),
                available: format!("{}", (size - used).max(0.0)),
                percentage: used / size * 100.0,
            })
        })
        .collect();
    let (brand, model) = (text(&info["cpu"]["brand"]), text(&info["cpu"]["model"]));
    let os = &info["os"];
    Ok(SystemHealthMonitoring {
        version: format!(
            "{} {} ({})",
            text(&os["distro"]),
            text(&os["release"]),
            text(&os["kernel"])
        ),
        cpu_model_name: if model.is_empty() {
            format!("Unknown Model ({brand})")
        } else {
            format!("{model} ({brand})")
        },
        cpu_utilization: average_load(cpu),
        mem_used_in_bytes: mem_used,
        mem_available_in_bytes: num(&info["ram"]["size"]) - mem_used,
        uptime: num(&os["uptime"]),
        load_average: Some(LoadAverage {
            one: history.first().copied().unwrap_or(0.0).round(),
            five: mean(&history[..history.len().min(4)]).round(),
            fifteen: mean(&history[..history.len().min(14)]).round(),
        }),
        reboot_required: false,
        available_pkg_updates: 0,
        cpu_temp: Some(temp),
        file_system,
        // Dash. doesn't report S.M.A.R.T. data.
        smart: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_like_homarr_spec() {
        let info = json!({
            "os": { "distro": "Linux", "kernel": "6.0", "release": "1", "uptime": 60 },
            "cpu": { "brand": "Intel", "model": "Test CPU" },
            "ram": { "size": 16_000 },
            "storage": [{ "size": 1_000, "disks": [{ "device": "sda", "brand": "Test", "type": "SSD" }] }],
            "gpu": { "layout": [{ "brand": "Test GPU" }] }
        });
        let cpu = json!([{ "load": 10, "temp": 40 }, { "load": 20, "temp": 50 }]);
        let s = map(
            &info,
            &cpu,
            &json!({ "load": 4_000 }),
            Some(&json!([250])),
            &[15.0, 25.0],
        )
        .unwrap();
        assert_eq!(s.cpu_utilization, 15.0);
        assert_eq!(
            (s.mem_used_in_bytes, s.mem_available_in_bytes),
            (4000.0, 12000.0)
        );
        assert_eq!(s.file_system[0].used, "250");
        assert_eq!(s.file_system[0].available, "750");
        assert_eq!(s.file_system[0].percentage, 25.0);
        assert_eq!(s.file_system[0].device_name, "Storage 1: (sda)");
        assert_eq!(s.cpu_model_name, "Test CPU (Intel)");
        assert_eq!(s.version, "Linux 1 (6.0)");
        assert_eq!(s.cpu_temp, Some(45.0));
        let la = s.load_average.unwrap();
        assert_eq!((la.one, la.five), (15.0, 20.0));
    }

    #[test]
    fn skips_unavailable_drives_and_disabled_cpu() {
        let info = json!({
            "os": { "distro": "D", "kernel": "k", "release": "r", "uptime": 1 },
            "cpu": { "brand": "AMD", "model": "" },
            "ram": { "size": 10 },
            "storage": [{ "size": 0, "disks": [] }, { "size": 100, "disks": [{ "device": "sdb" }] }]
        });
        let s = map(&info, &json!([]), &json!({}), Some(&json!([5, 50])), &[]).unwrap();
        assert_eq!(s.cpu_model_name, "Unknown Model (AMD)");
        assert_eq!(s.file_system.len(), 1);
        assert_eq!(s.file_system[0].device_name, "Storage 2: (sdb)");
        assert_eq!(s.cpu_utilization, 0.0);
    }
}
