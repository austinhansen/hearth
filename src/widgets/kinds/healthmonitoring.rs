//! The "healthMonitoring" widget: CPU, memory, temperature and disks of NAS and servers
//! (system health), and Proxmox nodes, VMs, containers and storage (cluster health).
//! Ported from Homarr's widgets/src/health-monitoring and api/router/widgets/health-monitoring.ts.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::{REGISTRY, SmartDisk, SystemHealthMonitoring};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

/// Homarr's healthMonitoringGeneralIntegrationKinds plus the cluster kinds.
const KINDS: &[&str] = &[
    "openmediavault",
    "dashDot",
    "truenas",
    "unraid",
    "glances",
    "synology",
    "proxmox",
    "recasaos",
    "mock",
];

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("healthMonitoring", "System health monitoring", "server")
            .describe("Displays information showing the health and status of your system(s).")
            .integrations(KINDS)
            .size(1, 1)
            .refresh_interval(10)
            .opt(Opt::switch("fahrenheit", "CPU temp in Fahrenheit", false))
            .opt(Opt::switch("cpu", "Show CPU info", true))
            .opt(Opt::switch("memory", "Show memory info", true))
            .opt(Opt::switch("gpu", "Show GPU info", true))
            .opt(Opt::switch("showUptime", "Show uptime (cluster)", true))
            .opt(Opt::switch("fileSystem", "Show filesystem info", true))
            .opt(
                Opt::multi_text("visibleStorageVolumes", "Visible storage volumes")
                    .help("Device names to show, such as /dev/sda or nvme0n1. Leave empty to show every volume."),
            )
            .opt(Opt::multi_select(
                "visibleClusterSections",
                "Visible cluster sections",
                &["node", "qemu", "lxc", "storage"],
                &[("node", "Nodes"), ("qemu", "VMs"), ("lxc", "LXCs"), ("storage", "Storage")],
            ))
            .opt(Opt::select("defaultTab", "Default tab", "system", &[("system", "System"), ("cluster", "Cluster")]))
            .opt(Opt::select(
                "tabOrder",
                "Tab order",
                "system-first",
                &[("system-first", "System then cluster"), ("cluster-first", "Cluster then system")],
            ))
            .opt(Opt::select(
                "sectionIndicatorRequirement",
                "Section indicator requirement",
                "all",
                &[("all", "All active"), ("any", "Any active")],
            )),
    );
    r.data.insert("healthMonitoring", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let ttl = Duration::from_secs(8);
    let (system, cluster) = tokio::join!(
        c.each(&REGISTRY.health_system, "health:system", ttl, |f, ctx| f(
            ctx
        )),
        c.each(&REGISTRY.health_cluster, "health:cluster", ttl, |f, ctx| f(
            ctx
        )),
    );
    let visible: Vec<String> = c.options["visibleStorageVolumes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    let mut out = Vec::new();
    for p in system {
        if !REGISTRY
            .health_system
            .contains_key(p.integration.kind.as_str())
        {
            continue;
        }
        let data = p.data.map(|d| system_view(d, &visible, &p.integration.id));
        out.push(json!({ "view": "system", "integration": p.integration, "data": data, "error": p.error }));
    }
    for p in cluster {
        if !REGISTRY
            .health_cluster
            .contains_key(p.integration.kind.as_str())
        {
            continue;
        }
        out.push(json!({ "view": "cluster", "integration": p.integration, "data": p.data, "error": p.error }));
    }
    Ok(Value::Array(out))
}

/// The system health with file systems matched to their S.M.A.R.T. data, as `disks`.
pub(crate) fn system_view(
    d: SystemHealthMonitoring,
    visible: &[String],
    integration_id: &str,
) -> Value {
    let shown = |name: &str| {
        visible.is_empty()
            || visible
                .iter()
                .any(|v| visible_matches(v, integration_id, name))
    };
    let smart: Vec<&SmartDisk> = d.smart.iter().filter(|s| shown(&s.device_name)).collect();
    let mut disks: Vec<Value> = d
        .file_system
        .iter()
        .filter(|f| shown(&f.device_name))
        .map(|f| {
            let s = smart
                .iter()
                .find(|s| names_match(&s.device_name, &f.device_name));
            let same = s.is_some_and(|s| same_device(&s.device_name, &f.device_name));
            json!({
                "deviceName": if same { &s.unwrap().device_name } else { &f.device_name },
                "used": f.used,
                "available": f.available,
                "percentage": f.percentage,
                "temperature": s.and_then(|s| s.temperature),
                "overallStatus": s.map(|s| s.overall_status.as_str()).unwrap_or(""),
                "healthy": s.and_then(|s| s.healthy),
            })
        })
        .collect();
    disks.sort_by(|a, b| {
        a["deviceName"]
            .as_str()
            .unwrap_or("")
            .cmp(b["deviceName"].as_str().unwrap_or(""))
    });
    let mut v = serde_json::to_value(&d).unwrap_or(Value::Null);
    v["disks"] = Value::Array(disks);
    v
}

// --- device name matching (Homarr's filter-storage-volumes.ts) ------------------------------

/// The whole disk a partition belongs to: /dev/sda1 → /dev/sda, nvme0n1p2 → nvme0n1.
fn base_device(name: &str) -> &str {
    let (prefix, rest) = match name.strip_prefix("/dev/") {
        Some(r) => ("/dev/", r),
        None => ("", name),
    };
    let base = |len: usize| &name[..prefix.len() + len];
    for p in ["sd", "vd", "hd", "xvd"] {
        // hd and xvd only with the /dev/ prefix, as in Homarr.
        if (p == "hd" || p == "xvd") && prefix.is_empty() {
            continue;
        }
        if let Some(tail) = rest.strip_prefix(p) {
            let letters = tail.chars().take_while(char::is_ascii_lowercase).count();
            let digits = &tail[letters..];
            if letters > 0 && !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                return base(p.len() + letters);
            }
        }
    }
    // nvme0n1p2 and mmcblk0p1: strip the trailing "p<digits>".
    let partitioned = |head: &str| -> Option<usize> {
        let at = rest.rfind('p')?;
        let (disk, part) = (&rest[..at], &rest[at + 1..]);
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let tail = disk.strip_prefix(head)?;
        let ok = if head == "nvme" {
            tail.split_once('n').is_some_and(|(a, b)| {
                !a.is_empty()
                    && !b.is_empty()
                    && a.chars().all(|c| c.is_ascii_digit())
                    && b.chars().all(|c| c.is_ascii_digit())
            })
        } else {
            !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit())
        };
        ok.then_some(at)
    };
    for head in ["nvme", "mmcblk"] {
        if let Some(at) = partitioned(head) {
            return base(at);
        }
    }
    name
}

pub(crate) fn without_dev(name: &str) -> &str {
    name.strip_prefix("/dev/").unwrap_or(name)
}

pub(crate) fn same_device(a: &str, b: &str) -> bool {
    a == b || without_dev(base_device(a)) == without_dev(base_device(b))
}

/// "nvme0" for any namespace or partition under that controller.
fn nvme_controller(name: &str) -> Option<&str> {
    let n = without_dev(name);
    let digits = n.strip_prefix("nvme")?;
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    (end > 0).then(|| &n[..4 + end])
}

fn is_controller_of(controller: &str, device: &str) -> bool {
    let c = without_dev(controller);
    let is_controller = c
        .strip_prefix("nvme")
        .is_some_and(|d| !d.is_empty() && d.chars().all(|x| x.is_ascii_digit()));
    let d = without_dev(device);
    is_controller
        && d.len() > c.len()
        && d.as_bytes()[c.len()] == b'n'
        && nvme_controller(d) == Some(c)
}

/// Homarr's `storageDeviceNamesMatch`: the same disk under any name form, or an NVMe
/// controller and a namespace or partition under it.
pub(crate) fn names_match(a: &str, b: &str) -> bool {
    same_device(a, b) || is_controller_of(a, b) || is_controller_of(b, a)
}

/// A visible-volume entry is a device name, optionally scoped to one integration as `<id>:<name>`.
pub(crate) fn visible_matches(entry: &str, integration_id: &str, device: &str) -> bool {
    match entry.split_once(':') {
        Some((id, name)) => id == integration_id && names_match(name, device),
        None => names_match(entry, device),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrations::FileSystem;

    #[test]
    fn normalizes_device_names() {
        assert_eq!(base_device("/dev/sda1"), "/dev/sda");
        assert_eq!(base_device("sdb12"), "sdb");
        assert_eq!(base_device("/dev/nvme0n1p2"), "/dev/nvme0n1");
        assert_eq!(base_device("nvme0n1p2"), "nvme0n1");
        assert_eq!(base_device("mmcblk0p1"), "mmcblk0");
        assert_eq!(base_device("/dev/sda"), "/dev/sda");
        assert_eq!(base_device("disk1"), "disk1");
        assert!(same_device("/dev/sda1", "sda"));
        assert!(names_match("nvme0", "/dev/nvme0n1p3"));
        assert!(!names_match("nvme0n1", "nvme0n2"));
    }

    #[test]
    fn matches_disks_to_smart_and_filters() {
        let d = SystemHealthMonitoring {
            file_system: vec![
                FileSystem {
                    device_name: "/dev/sdb1".into(),
                    used: "1".into(),
                    available: "3".into(),
                    percentage: 25.0,
                },
                FileSystem {
                    device_name: "/dev/sda1".into(),
                    used: "2".into(),
                    available: "2".into(),
                    percentage: 50.0,
                },
                FileSystem {
                    device_name: "/dev/nvme0n1p1".into(),
                    used: "0".into(),
                    available: "1".into(),
                    percentage: 0.0,
                },
            ],
            smart: vec![
                SmartDisk {
                    device_name: "/dev/sda".into(),
                    temperature: Some(30.0),
                    overall_status: "PASSED".into(),
                    healthy: Some(true),
                },
                SmartDisk {
                    device_name: "/dev/nvme0".into(),
                    temperature: None,
                    overall_status: "FAILED".into(),
                    healthy: Some(false),
                },
            ],
            ..Default::default()
        };
        let v = system_view(d.clone(), &[], "i1");
        let disks = v["disks"].as_array().unwrap();
        let names: Vec<_> = disks
            .iter()
            .map(|d| d["deviceName"].as_str().unwrap())
            .collect();
        // sda1 takes the SMART name; the NVMe namespace keeps its own name under the controller's data.
        assert_eq!(names, ["/dev/nvme0n1p1", "/dev/sda", "/dev/sdb1"]);
        assert_eq!(disks[0]["healthy"], false);
        assert_eq!(disks[1]["temperature"], 30.0);
        assert_eq!(disks[2]["healthy"], Value::Null);

        let v = system_view(d, &["sda".into()], "i1");
        assert_eq!(v["disks"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn missing_readings_reach_the_renderer_as_null() {
        let d = SystemHealthMonitoring {
            cpu_utilization: Some(0.0),
            smart: vec![SmartDisk {
                device_name: "/dev/sda".into(),
                temperature: None,
                overall_status: "unknown".into(),
                healthy: None,
            }],
            file_system: vec![FileSystem {
                device_name: "/dev/sda1".into(),
                used: "1".into(),
                available: "1".into(),
                percentage: 50.0,
            }],
            ..Default::default()
        };
        let v = system_view(d, &[], "i1");
        // A real 0 stays 0; what wasn't received is null.
        assert_eq!(v["cpuUtilization"], 0.0);
        for key in [
            "memUsedInBytes",
            "memAvailableInBytes",
            "uptime",
            "rebootRequired",
            "availablePkgUpdates",
            "loadAverage",
        ] {
            assert_eq!(v[key], Value::Null, "{key}");
        }
        assert_eq!(v["disks"][0]["healthy"], Value::Null);
    }
}
