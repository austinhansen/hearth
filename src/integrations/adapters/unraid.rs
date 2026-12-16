//! Unraid: system health from the Unraid API's GraphQL endpoint.
//! Ported from Homarr's unraid/unraid-integration.ts.

use serde_json::{Value, json};

use super::util::{date, num, opt_num, opt_text, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("unraid", |c| Box::pin(test(c)));
    r.health_system.insert("unraid", |c| Box::pin(system(c)));
    r.stats.insert("unraid", |c| {
        Box::pin(async move { Ok(super::util::system_stats(&system(c).await?)) })
    });
}

const TEST_QUERY: &str = "query { info { os { platform } } }";

const SYSTEM_QUERY: &str = "query {
  metrics {
    cpu { percentTotal cpus { percentTotal } }
    memory { available used free total swapFree swapTotal swapUsed percentTotal }
  }
  array {
    state
    capacity { disks { free total used } }
    disks { id name device fsSize fsFree fsUsed status temp }
    caches { id name device fsSize fsFree fsUsed status temp }
  }
  info {
    os { platform distro release uptime }
    cpu { manufacturer brand cores threads }
  }
}";

async fn graphql(c: &Ctx, query: &str) -> R<Value> {
    let v: Value = c
        .json(
            c.post("/graphql")
                .header("x-api-key", c.secret("apiKey")?)
                .json(&json!({ "query": query })),
        )
        .await?;
    if let Some(errors) = v["errors"].as_array() {
        let msgs: Vec<String> = errors.iter().map(|e| text(&e["message"])).collect();
        return Err(Error::Other(format!(
            "Unraid reported: {}",
            msgs.join(", ")
        )));
    }
    Ok(v["data"].clone())
}

async fn test(c: Ctx) -> R<()> {
    graphql(&c, TEST_QUERY).await.map(|_| ())
}

async fn system(c: Ctx) -> R<SystemHealthMonitoring> {
    let data = graphql(&c, SYSTEM_QUERY).await?;
    map(&data, chrono::Utc::now())
}

/// Filesystem sizes may be numbers or numeric strings, or null for pool members.
fn fs_size(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

fn map(data: &Value, now: chrono::DateTime<chrono::Utc>) -> R<SystemHealthMonitoring> {
    let metrics = &data["metrics"];
    let info = &data["info"];
    if !metrics.is_object() || !info.is_object() {
        return Err(Error::Parse("no metrics or info".into()));
    }
    let cpus = metrics["cpu"]["cpus"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let cpu_total: f64 = cpus.iter().map(|c| num(&c["percentTotal"])).sum();
    // Without per-core readings, the overall figure.
    let cpu = if cpus.is_empty() {
        opt_num(&metrics["cpu"]["percentTotal"])
    } else {
        Some(cpu_total / cpus.len() as f64)
    };
    let memory = opt_num(&metrics["memory"]["total"])
        .zip(opt_num(&metrics["memory"]["available"]))
        .map(|(total, available)| ((total - available).max(0.0), total));
    let uptime = date(&info["os"]["uptime"]).map(|d| (now - d).num_seconds().max(0) as f64);
    let disks: Vec<&Value> = ["disks", "caches"]
        .iter()
        .flat_map(|k| data["array"][*k].as_array().into_iter().flatten())
        .collect();
    let name = |d: &Value| {
        opt_text(&d["name"])
            .or_else(|| opt_text(&d["device"]))
            .unwrap_or_else(|| text(&d["id"]))
    };
    let file_system = disks
        .iter()
        .filter_map(|d| {
            let (size, free, used) = (
                fs_size(&d["fsSize"])?,
                fs_size(&d["fsFree"])?,
                fs_size(&d["fsUsed"])?,
            );
            if size == 0.0 {
                return None;
            }
            // The API reports filesystem sizes in KiB.
            Some(FileSystem {
                device_name: name(d),
                used: format!("{}", used * 1024.0),
                available: format!("{}", free * 1024.0),
                percentage: used / size * 100.0,
            })
        })
        .collect();
    let smart = disks
        .iter()
        .map(|d| SmartDisk {
            device_name: name(d),
            temperature: d["temp"].as_f64(),
            overall_status: d["status"].as_str().unwrap_or("UNKNOWN").to_string(),
            // No verdict for an empty slot (DISK_NP) or a disk without a status.
            healthy: d["status"]
                .as_str()
                .filter(|s| !s.is_empty() && *s != "DISK_NP")
                .map(|s| s == "DISK_OK"),
        })
        .collect();
    Ok(SystemHealthMonitoring {
        version: text(&info["os"]["release"]),
        cpu_model_name: text(&info["cpu"]["brand"]),
        cpu_utilization: cpu,
        mem_used_in_bytes: memory.map(|(used, _)| used),
        mem_available_in_bytes: memory.map(|(used, total)| total - used),
        mem_total_in_bytes: None,
        uptime,
        load_average: None,
        // The Unraid API doesn't report these.
        reboot_required: None,
        available_pkg_updates: None,
        cpu_temp: None,
        file_system,
        smart,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_system_info() {
        let data = json!({
            "metrics": {
                "cpu": { "percentTotal": 30, "cpus": [{ "percentTotal": 20 }, { "percentTotal": 40 }] },
                "memory": { "available": 6000, "used": 10000, "free": 2000, "total": 16000, "percentTotal": 60 }
            },
            "array": {
                "state": "STARTED",
                "capacity": { "disks": { "free": "1", "total": "2", "used": "1" } },
                "disks": [
                    { "id": "d1", "name": "disk1", "device": "sdb", "fsSize": "1000", "fsFree": 250, "fsUsed": 750, "status": "DISK_OK", "temp": 34 },
                    { "id": "d2", "name": null, "device": "sdc", "fsSize": null, "fsFree": null, "fsUsed": null, "status": "DISK_DSBL", "temp": null }
                ],
                "caches": [{ "id": "c1", "name": "cache", "device": "nvme0n1", "fsSize": 0, "fsFree": 0, "fsUsed": 0, "status": "DISK_OK" }]
            },
            "info": {
                "os": { "platform": "linux", "distro": "Unraid OS", "release": "7.1.2", "uptime": "2026-01-01T00:00:00Z" },
                "cpu": { "manufacturer": "AMD", "brand": "Ryzen 7", "cores": 8, "threads": 16 }
            }
        });
        let now = chrono::DateTime::parse_from_rfc3339("2026-01-01T01:00:00Z")
            .unwrap()
            .to_utc();
        let s = map(&data, now).unwrap();
        assert_eq!(s.version, "7.1.2");
        assert_eq!(s.cpu_utilization, Some(30.0));
        assert_eq!(
            (s.mem_used_in_bytes, s.mem_available_in_bytes),
            (Some(10000.0), Some(6000.0))
        );
        assert_eq!(s.uptime, Some(3600.0));
        assert_eq!((s.reboot_required, s.available_pkg_updates), (None, None));
        assert_eq!(s.file_system.len(), 1);
        assert_eq!(s.file_system[0].used, "768000");
        assert_eq!(s.file_system[0].percentage, 75.0);
        assert_eq!(s.smart.len(), 3);
        assert_eq!(s.smart[1].device_name, "sdc");
        assert_eq!(s.smart[1].healthy, Some(false));
        assert_eq!(s.smart[0].healthy, Some(true));
        assert_eq!(s.smart[0].temperature, Some(34.0));
    }

    #[test]
    fn missing_readings_are_unavailable() {
        let data = json!({
            "metrics": { "cpu": { "percentTotal": 12, "cpus": [] }, "memory": {} },
            "array": { "disks": [
                { "id": "d1", "name": "disk1", "status": "DISK_NP" },
                { "id": "d2", "name": "disk2" }
            ] },
            "info": { "os": {}, "cpu": {} }
        });
        let s = map(&data, chrono::Utc::now()).unwrap();
        // No per-core readings: the overall CPU figure.
        assert_eq!(s.cpu_utilization, Some(12.0));
        assert_eq!(
            (s.mem_used_in_bytes, s.mem_available_in_bytes),
            (None, None)
        );
        assert_eq!(s.uptime, None);
        assert_eq!(s.smart[0].healthy, None);
        assert_eq!(s.smart[1].healthy, None);
        assert_eq!(s.smart[1].overall_status, "UNKNOWN");
    }
}
