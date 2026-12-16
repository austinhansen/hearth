//! ReCasaOS: system health from `/v2/mcp/summary` (schema 1), with the API key as a bearer
//! token. Ported from Homarr's recasaos/recasaos-integration.ts and recasaos-summary.ts.
//!
//! Volumes are named by ReCasaOS ("System", "Backup"). When two volumes share a name, or a
//! name that looks like another disk's, the mount point (or position) is added so each keeps
//! its own S.M.A.R.T. result. Disks without a volume are listed on their own.
//!
//! A reading the box didn't send is unavailable, not zero. S.M.A.R.T. entries are kept only
//! when there's a verdict ("passed" or "failed"), as for Glances.

use std::collections::HashSet;

use serde_json::Value;

use super::util::text;
use crate::integrations::*;
use crate::widgets::kinds::healthmonitoring::{names_match, without_dev};

pub fn register(r: &mut Registry) {
    r.test.insert("recasaos", |c| {
        Box::pin(async move { summary(&c).await.map(|_| ()) })
    });
    r.health_system.insert("recasaos", |c| {
        Box::pin(async move { map(&summary(&c).await?) })
    });
}

async fn summary(c: &Ctx) -> R<Value> {
    let req = c
        .authed(reqwest::Method::GET, "/v2/mcp/summary")?
        .timeout(std::time::Duration::from_secs(10));
    let v: Value = c.json(req).await?;
    if v["schema"] != 1 {
        return Err(Error::Parse("not a ReCasaOS schema 1 summary".into()));
    }
    Ok(v)
}

/// A number that's there and not negative.
fn non_negative(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| *n >= 0.0)
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// The disk's S.M.A.R.T. reading under `device_name`, when it has a verdict.
fn smart_reading(disk: &Value, device_name: &str) -> Option<SmartDisk> {
    let overall_status = disk["smart"].as_str().unwrap_or("").trim().to_string();
    let healthy = match overall_status.to_lowercase().as_str() {
        "passed" => disk["healthy"].as_bool()?,
        "failed" => false,
        _ => return None,
    };
    Some(SmartDisk {
        device_name: device_name.to_string(),
        temperature: disk["temperature"].as_f64(),
        overall_status,
        healthy: Some(healthy),
    })
}

struct Volume {
    name: String,
    disk: String,
    mount_point: Option<String>,
    size: f64,
    used: f64,
    available: f64,
}

fn map_storage(v: &Value) -> (Vec<FileSystem>, Vec<SmartDisk>) {
    let disks: Vec<&Value> = list(&v["disks"])
        .iter()
        .filter(|d| d["name"].as_str().is_some_and(|n| !n.is_empty()))
        .collect();
    let disk_named = |name: &str| {
        disks
            .iter()
            .find(|d| without_dev(d["name"].as_str().unwrap_or("")) == name)
    };
    // Volumes without sizes aren't shown.
    let volumes: Vec<Volume> = list(&v["volumes"])
        .iter()
        .filter_map(|vol| {
            Some(Volume {
                name: vol["name"].as_str()?.to_string(),
                disk: without_dev(vol["disk"].as_str().unwrap_or("")).to_string(),
                mount_point: vol["mount_point"]
                    .as_str()
                    .filter(|m| !m.is_empty())
                    .map(str::to_string),
                size: non_negative(&vol["size"])?,
                used: non_negative(&vol["used"])?,
                available: non_negative(&vol["available"])?,
            })
        })
        .collect();
    let mounted: HashSet<&str> = volumes.iter().map(|v| v.disk.as_str()).collect();
    let standalone: Vec<&str> = disks
        .iter()
        .map(|d| d["name"].as_str().unwrap_or(""))
        .filter(|n| !mounted.contains(without_dev(n)))
        .collect();
    let mut reserved: HashSet<String> = volumes
        .iter()
        .map(|v| v.name.as_str())
        .chain(standalone.iter().copied())
        .map(|n| without_dev(n).to_string())
        .collect();
    let mut smart = Vec::new();
    let mut file_system = Vec::new();
    for (index, volume) in volumes.iter().enumerate() {
        let ambiguous = volumes.iter().enumerate().any(|(j, other)| {
            j != index
                && (other.name == volume.name
                    || (other.disk != volume.disk && names_match(&other.name, &volume.name)))
        });
        let mut device_name = volume.name.clone();
        if ambiguous || standalone.iter().any(|d| names_match(d, &volume.name)) {
            let place = volume
                .mount_point
                .clone()
                .unwrap_or_else(|| (index + 1).to_string());
            let base = format!("{} ({place})", volume.name);
            device_name = base.clone();
            let mut suffix = 2;
            while reserved.contains(without_dev(&device_name)) {
                device_name = format!("{base} {suffix}");
                suffix += 1;
            }
            reserved.insert(without_dev(&device_name).to_string());
        }
        if let Some(disk) = disk_named(&volume.disk) {
            smart.extend(smart_reading(disk, &device_name));
        }
        file_system.push(FileSystem {
            device_name,
            used: volume.used.to_string(),
            available: volume.available.to_string(),
            percentage: if volume.size > 0.0 {
                volume.used / volume.size * 100.0
            } else {
                0.0
            },
        });
    }
    for name in standalone {
        if let Some(disk) = disks.iter().find(|d| d["name"] == name) {
            smart.extend(smart_reading(disk, name));
        }
    }
    (file_system, smart)
}

fn map(v: &Value) -> R<SystemHealthMonitoring> {
    let cpu = &v["cpu"];
    let memory = &v["memory"];
    let load = &v["load"];
    let (used, total) = (
        non_negative(&memory["used"]),
        non_negative(&memory["total"]),
    );
    let (file_system, smart) = map_storage(v);
    Ok(SystemHealthMonitoring {
        version: text(&v["version"]),
        cpu_model_name: text(&cpu["model"]),
        cpu_utilization: cpu["percent"]
            .as_f64()
            .filter(|p| (0.0..=100.0).contains(p)),
        mem_used_in_bytes: used,
        mem_available_in_bytes: total.zip(used).map(|(t, u)| (t - u).max(0.0)),
        mem_total_in_bytes: None,
        uptime: non_negative(&v["uptime_seconds"]),
        load_average: match (
            non_negative(&load["1"]),
            non_negative(&load["5"]),
            non_negative(&load["15"]),
        ) {
            (None, None, None) => None,
            (one, five, fifteen) => Some(LoadAverage { one, five, fifteen }),
        },
        reboot_required: v["reboot_required"].as_bool(),
        // ReCasaOS reports whether an update exists, not a package count.
        available_pkg_updates: v["update"]["available"].as_bool().map(u64::from),
        cpu_temp: cpu["temperature"].as_f64(),
        file_system,
        smart,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Real replies from a ReCasaOS box, from Homarr's full-summary.fixture.ts.
    fn full() -> Value {
        json!({
            "schema": 1,
            "version": "0.4.95",
            "update": { "available": true, "latest": "0.5.282" },
            "uptime_seconds": 15822,
            "reboot_required": false,
            "load": { "1": 2.04, "5": 4.71, "15": 4.57 },
            "cpu": {
                "model": "AMD Ryzen 9 5900X 12-Core Processor",
                "percent": 0.3,
                "cores": [1.1, 0, 0.2, 0, 0.7, 0.2, 0.7, 0, 0, 0.2, 0.2, 0, 0.5, 0, 0.9, 0.2, 0.2, 0, 0.7, 0.2, 0.2, 0.2, 0, 0.5],
                "temperature": null
            },
            "memory": { "total": 67378257920u64, "used": 2427498496u64, "available": 64323436544u64 },
            "network": { "up": 0, "down": 0 },
            "gpu": [],
            "volumes": [
                { "name": "System", "mount_point": "/", "disk": "vda", "size": 10737418240u64, "used": 1073741824u64, "available": 9663676416u64 }
            ],
            "disks": [
                { "name": "vda", "model": "System", "temperature": null, "smart": "unavailable", "healthy": true },
                { "name": "vdb", "model": null, "temperature": null, "smart": "unavailable", "healthy": true }
            ],
            "errors": []
        })
    }

    fn with(overrides: Value) -> Value {
        let mut v = full();
        for (k, val) in overrides.as_object().unwrap() {
            v[k] = val.clone();
        }
        v
    }

    fn names(s: &SystemHealthMonitoring) -> Vec<&str> {
        s.file_system
            .iter()
            .map(|f| f.device_name.as_str())
            .collect()
    }

    /// The S.M.A.R.T. verdict the widget would show for each volume.
    fn smart_shown(s: &SystemHealthMonitoring) -> Vec<(&str, Option<bool>)> {
        s.file_system
            .iter()
            .map(|f| {
                let healthy = s
                    .smart
                    .iter()
                    .find(|d| names_match(&d.device_name, &f.device_name))
                    .and_then(|d| d.healthy);
                (f.device_name.as_str(), healthy)
            })
            .collect()
    }

    #[test]
    fn maps_a_full_summary() {
        let s = map(&full()).unwrap();
        assert_eq!(s.version, "0.4.95");
        assert_eq!(s.cpu_model_name, "AMD Ryzen 9 5900X 12-Core Processor");
        assert_eq!(s.cpu_utilization, Some(0.3));
        assert_eq!(s.mem_used_in_bytes, Some(2427498496.0));
        assert_eq!(s.mem_available_in_bytes, Some(64950759424.0));
        assert_eq!(s.uptime, Some(15822.0));
        let l = s.load_average.as_ref().unwrap();
        assert_eq!(
            (l.one, l.five, l.fifteen),
            (Some(2.04), Some(4.71), Some(4.57))
        );
        assert_eq!(s.reboot_required, Some(false));
        assert_eq!(s.available_pkg_updates, Some(1));
        assert_eq!(s.cpu_temp, None);
        assert_eq!(names(&s), ["System"]);
        assert_eq!(s.file_system[0].used, "1073741824");
        assert_eq!(s.file_system[0].available, "9663676416");
        assert_eq!(s.file_system[0].percentage, 10.0);
        // "unavailable" is no verdict.
        assert!(s.smart.is_empty());
    }

    #[test]
    fn never_reports_negative_available_memory() {
        let s = map(&with(
            json!({ "memory": { "total": 100, "used": 150, "available": 0 } }),
        ))
        .unwrap();
        assert_eq!(s.mem_available_in_bytes, Some(0.0));
    }

    #[test]
    fn an_unhealthy_disk_makes_its_volume_unhealthy() {
        let s = map(&with(json!({ "disks": [{ "name": "vda", "temperature": 61, "smart": "failed", "healthy": false }] })))
            .unwrap();
        assert_eq!(s.smart.len(), 1);
        assert_eq!(s.smart[0].device_name, "System");
        assert_eq!(s.smart[0].temperature, Some(61.0));
        assert_eq!(s.smart[0].overall_status, "failed");
        assert_eq!(s.smart[0].healthy, Some(false));
    }

    #[test]
    fn a_volume_without_a_matching_disk_leaves_drives_separate() {
        let disks = json!([
            { "name": "vda", "smart": "passed", "healthy": true },
            { "name": "vdb", "smart": "passed", "healthy": true }
        ]);
        let volume = json!({ "name": "System", "mount_point": "/", "disk": "sdz", "size": 10, "used": 1, "available": 9 });
        let s = map(&with(json!({ "volumes": [volume], "disks": disks }))).unwrap();
        let smart: Vec<_> = s.smart.iter().map(|d| d.device_name.as_str()).collect();
        assert_eq!(smart, ["vda", "vdb"]);
    }

    #[test]
    fn two_volumes_with_the_same_name_keep_their_own_smart_status() {
        let volume = |mount: &str, disk: &str| json!({ "name": "Backup", "size": 100, "used": 10, "available": 90, "mount_point": mount, "disk": disk });
        let s = map(&with(json!({
            "volumes": [volume("/media/first", "vda"), volume("/media/second", "vdb")],
            "disks": [
                { "name": "vda", "temperature": 30, "smart": "passed", "healthy": true },
                { "name": "vdb", "temperature": 61, "smart": "failed", "healthy": false }
            ]
        })))
        .unwrap();
        assert_eq!(
            names(&s),
            ["Backup (/media/first)", "Backup (/media/second)"]
        );
        assert_eq!(
            smart_shown(&s),
            [
                ("Backup (/media/first)", Some(true)),
                ("Backup (/media/second)", Some(false))
            ]
        );
    }

    #[test]
    fn partition_names_on_different_disks_show_their_own_result() {
        let s = map(&with(json!({
            "volumes": [
                { "name": "sda1", "mount_point": "/media/a", "disk": "sdb", "size": 100, "used": 10, "available": 90 },
                { "name": "sda2", "mount_point": "/media/b", "disk": "sdc", "size": 100, "used": 10, "available": 90 }
            ],
            "disks": [
                { "name": "sdb", "temperature": 30, "smart": "passed", "healthy": true },
                { "name": "sdc", "temperature": 61, "smart": "failed", "healthy": false }
            ]
        })))
        .unwrap();
        assert_eq!(
            smart_shown(&s),
            [
                ("sda1 (/media/a)", Some(true)),
                ("sda2 (/media/b)", Some(false))
            ]
        );
    }

    #[test]
    fn partitions_of_one_disk_share_its_result() {
        let s = map(&with(json!({
            "volumes": [
                { "name": "sda1", "mount_point": "/media/a", "disk": "sda", "size": 100, "used": 10, "available": 90 },
                { "name": "sda2", "mount_point": "/media/b", "disk": "sda", "size": 100, "used": 10, "available": 90 },
                { "name": "nvme0n1p1", "mount_point": "/media/c", "disk": "nvme0n1", "size": 100, "used": 10, "available": 90 }
            ],
            "disks": [
                { "name": "sda", "temperature": 61, "smart": "failed", "healthy": false },
                { "name": "nvme0n1", "temperature": 40, "smart": "passed", "healthy": true }
            ]
        })))
        .unwrap();
        assert_eq!(
            smart_shown(&s),
            [
                ("sda1", Some(false)),
                ("sda2", Some(false)),
                ("nvme0n1p1", Some(true))
            ]
        );
    }

    #[test]
    fn a_generated_name_never_takes_another_volumes_name() {
        let disks: Vec<Value> = ["vda", "vdb", "vdc"]
            .iter()
            .enumerate()
            .map(|(i, n)| json!({ "name": n, "temperature": 30 + i, "smart": "passed", "healthy": true }))
            .collect();
        let vol = |name: &str, mount: Value, disk: &str| json!({ "name": name, "mount_point": mount, "disk": disk, "size": 100, "used": 10, "available": 90 });
        let cases = [
            (
                vec![
                    vol("Backup", json!("/a"), "vda"),
                    vol("Backup", json!("/b"), "vdb"),
                    vol("Backup (/a)", json!("/c"), "vdc"),
                ],
                ["Backup (/a) 2", "Backup (/b)", "Backup (/a)"],
            ),
            (
                vec![
                    vol("Backup", Value::Null, "vda"),
                    vol("Backup", json!("/b"), "vdb"),
                    vol("Backup (1)", json!("/c"), "vdc"),
                ],
                ["Backup (1) 2", "Backup (/b)", "Backup (1)"],
            ),
        ];
        for (volumes, expected) in cases {
            let s = map(&with(json!({ "volumes": volumes, "disks": disks }))).unwrap();
            assert_eq!(names(&s), expected);
            let smart: Vec<_> = s
                .smart
                .iter()
                .map(|d| (d.device_name.as_str(), d.temperature))
                .collect();
            assert_eq!(
                smart,
                [
                    (expected[0], Some(30.0)),
                    (expected[1], Some(31.0)),
                    (expected[2], Some(32.0))
                ]
            );
        }
    }

    #[test]
    fn keeps_a_partial_summary() {
        let s = map(&with(
            json!({ "volumes": [], "disks": [], "errors": ["disks", "storage"] }),
        ))
        .unwrap();
        assert!(s.file_system.is_empty() && s.smart.is_empty());
        let s = map(&with(
            json!({ "cpu": null, "memory": null, "errors": ["utilization"] }),
        ))
        .unwrap();
        // Not sent: unavailable, not 0.
        assert_eq!((s.cpu_utilization, s.mem_used_in_bytes), (None, None));
        assert_eq!(s.mem_available_in_bytes, None);
        assert_eq!(names(&s), ["System"]);
        assert_eq!(s.file_system[0].percentage, 10.0);
    }

    #[test]
    fn reads_missing_parts_as_empty() {
        assert_eq!(map(&with(json!({ "version": null }))).unwrap().version, "");
        assert_eq!(
            map(&with(json!({ "update": null })))
                .unwrap()
                .available_pkg_updates,
            None
        );
        let s = map(&with(
            json!({ "uptime_seconds": null, "reboot_required": null, "load": { "1": 1.5 } }),
        ))
        .unwrap();
        assert_eq!((s.uptime, s.reboot_required), (None, None));
        let l = s.load_average.unwrap();
        assert_eq!((l.one, l.five, l.fifteen), (Some(1.5), None, None));
        assert_eq!(
            map(&with(
                json!({ "update": { "available": false, "latest": null } })
            ))
            .unwrap()
            .available_pkg_updates,
            Some(0)
        );
        assert!(
            map(&with(json!({ "load": null })))
                .unwrap()
                .load_average
                .is_none()
        );
        let mut cpu = full()["cpu"].clone();
        cpu["temperature"] = json!(41);
        cpu["model"] = Value::Null;
        let s = map(&with(json!({ "cpu": cpu }))).unwrap();
        assert_eq!(s.cpu_temp, Some(41.0));
        assert_eq!(s.cpu_model_name, "");
    }

    #[test]
    fn gives_zero_percent_for_an_empty_volume() {
        let s = map(&with(json!({ "volumes": [{ "name": "System", "mount_point": "/", "disk": "vda", "size": 0, "used": 0, "available": 0 }] })))
            .unwrap();
        assert_eq!(s.file_system[0].percentage, 0.0);
    }
}
