//! The "healthMonitoring" widget: CPU, memory, temperature and disks of NAS and servers
//! (system health), and Proxmox nodes, VMs, containers and storage (cluster health).
//! Ported from Homarr's widgets/src/health-monitoring and api/router/widgets/health-monitoring.ts.
//!
//! Each system is projected with the shared system model (systeminfo.rs), named, sorted and
//! sent with its recent history (healthhistory.rs); each cluster with its capacity and
//! section counts (healthcluster.rs). The renderer picks a view for the item's size.

use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Map, Value, json};

use super::systeminfo::{self, LoadUnit, Snapshot, Thresholds, percentage, reading};
use super::{beszelsystemtable, healthcluster, healthhistory};
use crate::integrations::{REGISTRY, SmartDisk, SystemHealthMonitoring};
use crate::widgets::{IntegrationRef, Opt, Registry, WidgetCtx, WidgetDef, refresh_interval};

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

/// The readings a system tile, row or table can show, in Homarr's default order. Homarr also
/// has network and GPU; Hearth's integrations don't report those for system health.
pub const METRICS: &[(&str, &str)] = &[
    ("cpu", "CPU"),
    ("memory", "Memory"),
    ("storage", "Storage"),
    ("temperature", "CPU temperature"),
];

const PRESENTATIONS: &[(&str, &str)] = &[
    ("adaptive", "Automatic"),
    ("list", "List"),
    ("table", "Table"),
    ("cards", "Cards"),
    ("history", "History chart"),
];
const SORTS: &[(&str, &str)] = &[
    ("configured", "Integration order"),
    ("name", "Name (A–Z)"),
    ("attention", "Needs attention first"),
    ("cpu", "Highest CPU usage"),
    ("memory", "Highest memory usage"),
    ("storage", "Fullest storage"),
    ("provider", "Integration type"),
];
const THRESHOLDS: [&str; 3] = ["cpuThreshold", "memoryThreshold", "storageThreshold"];

pub fn register(r: &mut Registry) {
    let threshold = |key, label| {
        Opt::number(key, label, 90.0, 1.0, 100.0)
            .help("At or above this percentage, a system needs attention.")
    };
    r.add(
        WidgetDef::new("healthMonitoring", "System health monitoring", "server")
            .describe("Displays information showing the health and status of your system(s).")
            .integrations(KINDS)
            .size(1, 1)
            .refresh_interval(10)
            .migrate(migrate)
            .opt(
                Opt::select("presentation", "System layout", "adaptive", PRESENTATIONS).help(
                    "Automatic shows one system as a tile and several as a list. History charts show the readings Hearth has received in the last 15 minutes.",
                ),
            )
            .opt(Opt::select(
                "healthFilter",
                "Show systems",
                "all",
                &[("all", "All systems"), ("attention", "Only those that need attention")],
            ))
            .opt(Opt::select("systemSort", "System order", "configured", SORTS))
            .opt(Opt::select(
                "density",
                "System density",
                "auto",
                &[("auto", "Automatic"), ("compact", "Compact"), ("comfortable", "Comfortable")],
            ))
            .opt(
                Opt::ordered_multi_select("metricOrder", "Dashboard metrics", &[], METRICS).help(
                    "The readings to show, in order. Leave them all unticked to follow the CPU, memory and filesystem switches below.",
                ),
            )
            .opt(Opt::switch("fahrenheit", "CPU temp in Fahrenheit", false))
            .opt(Opt::switch("showUptime", "Show uptime", true))
            .opt(Opt::select(
                "historyWindow",
                "Default history window",
                "5m",
                &[("5m", "5 minutes"), ("15m", "15 minutes")],
            ))
            .opt(threshold("cpuThreshold", "CPU attention threshold (%)"))
            .opt(threshold("memoryThreshold", "Memory attention threshold (%)"))
            .opt(threshold("storageThreshold", "Storage attention threshold (%)"))
            .opt(Opt::switch("cpu", "Show CPU info", true))
            .opt(Opt::switch("memory", "Show memory info", true))
            // Kept for boards from Homarr: no system health integration reports a GPU here.
            .opt(Opt::switch("gpu", "Show GPU info", true).hidden())
            .opt(Opt::switch("fileSystem", "Show filesystem info", true))
            .opt(
                Opt::multi_text("visibleStorageVolumes", "Visible storage volumes")
                    .help("OpenMediaVault and Synology volumes to show, such as /dev/sda or volume_1. Leave empty to show every volume. Other providers always show every volume they report."),
            )
            .opts(Opt::table_layout())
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

/// Options saved before the rebuild (or by Homarr) keep working: an unknown metric (Homarr's
/// network and GPU) is dropped from the order, repeats go, a threshold is a whole number from
/// 1 to 100, and a choice that isn't one falls back to the default.
fn migrate(o: &mut Map<String, Value>) {
    match o.get("metricOrder") {
        Some(Value::Array(list)) => {
            let mut order: Vec<&str> = Vec::new();
            for m in list.iter().filter_map(Value::as_str) {
                if let Some((k, _)) = METRICS.iter().find(|(k, _)| *k == m)
                    && !order.contains(k)
                {
                    order.push(k);
                }
            }
            o.insert("metricOrder".into(), json!(order));
        }
        Some(_) => {
            o.remove("metricOrder");
        }
        None => {}
    }
    for key in THRESHOLDS {
        let n = match o.get(key) {
            Some(Value::Number(n)) => n.as_f64(),
            Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
            _ => continue,
        };
        match n.filter(|n| n.is_finite()) {
            Some(n) => o.insert(key.into(), json!(n.round().clamp(1.0, 100.0) as i64)),
            None => o.remove(key),
        };
    }
    let choices: [(&str, &[&str]); 5] = [
        (
            "presentation",
            &["adaptive", "list", "table", "cards", "history"],
        ),
        ("healthFilter", &["all", "attention"]),
        (
            "systemSort",
            &[
                "configured",
                "name",
                "attention",
                "cpu",
                "memory",
                "storage",
                "provider",
            ],
        ),
        ("density", &["auto", "compact", "comfortable"]),
        ("historyWindow", &["5m", "15m"]),
    ];
    for (key, allowed) in choices {
        if o.get(key)
            .is_some_and(|v| !v.as_str().is_some_and(|s| allowed.contains(&s)))
        {
            o.remove(key);
        }
    }
}

/// Homarr's `getHealthMetricOrder`: the chosen metrics, or, with none chosen (boards saved
/// before the order existed), the ones the CPU, memory and filesystem switches allow.
pub fn metric_order(o: &Value) -> Vec<&'static str> {
    let explicit: Vec<&'static str> = o["metricOrder"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| METRICS.iter().find(|(k, _)| Some(*k) == m.as_str()))
        .map(|(k, _)| *k)
        .fold(Vec::new(), |mut acc, k| {
            if !acc.contains(&k) {
                acc.push(k);
            }
            acc
        });
    if !explicit.is_empty() {
        return explicit;
    }
    let on = |key: &str| o[key].as_bool() != Some(false);
    let mut out = Vec::new();
    if on("cpu") {
        out.push("cpu");
    }
    if on("memory") {
        out.push("memory");
    }
    if on("fileSystem") {
        out.push("storage");
    }
    if on("cpu") {
        out.push("temperature");
    }
    out
}

fn thresholds(o: &Value) -> Thresholds {
    let read = |key: &str| {
        o[key]
            .as_f64()
            .filter(|n| n.is_finite())
            .map_or(90.0, |n| n.clamp(1.0, 100.0))
    };
    Thresholds {
        cpu: read("cpuThreshold"),
        memory: read("memoryThreshold"),
        storage: read("storageThreshold"),
    }
}

/// One system as the renderer gets it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct System {
    integration: IntegrationRef,
    /// The integration's name, or with its provider (and a number) when names repeat.
    display_name: String,
    /// The provider's name (Dash., Glances, …).
    provider: String,
    snapshot: Snapshot,
    info: Value,
    history: Vec<healthhistory::Sample>,
    /// When the reading shown was received (ms).
    updated_at: Option<i64>,
    /// The reading shown is an earlier one: this refresh failed.
    stale: bool,
    /// Homarr's `needsAttention`: unavailable, stale, or with an alert.
    attention: bool,
    error: Option<String>,
    /// The row for the table layout (System info's row), only when that layout is chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    row: Option<Value>,
}

fn provider_name(kind: &str) -> String {
    crate::integrations::def(kind).map_or_else(|| kind.to_string(), |d| d.name.to_string())
}

/// Homarr's `createSystemNameFormatter`: a name shared by several systems gets the
/// provider's name ("Glances · nas"), and one still shared after that a number, given in
/// integration id order so it doesn't change with sorting.
fn display_names(systems: &[(&str, &str, &str)]) -> Vec<String> {
    let count = |name: &str| systems.iter().filter(|(_, n, _)| *n == name).count();
    let mut used: Vec<String> = systems.iter().map(|(_, n, _)| n.to_string()).collect();
    let mut labels: Vec<(String, Vec<&str>)> = Vec::new();
    for (id, name, kind) in systems {
        if count(name) == 1 {
            continue;
        }
        let label = format!("{} · {name}", provider_name(kind));
        match labels.iter_mut().find(|(l, _)| *l == label) {
            Some((_, ids)) => ids.push(id),
            None => labels.push((label, vec![id])),
        }
    }
    let mut named: Vec<(&str, String)> = Vec::new();
    for (label, mut ids) in labels {
        ids.sort();
        let mut ordinal = 0;
        for id in &ids {
            let mut shown = label.clone();
            if ids.len() > 1 || used.contains(&label) {
                loop {
                    ordinal += 1;
                    shown = format!("#{ordinal} {label}");
                    if !used.contains(&shown) {
                        break;
                    }
                }
            }
            used.push(shown.clone());
            named.push((id, shown));
        }
    }
    systems
        .iter()
        .map(|(id, name, _)| {
            named
                .iter()
                .find(|(i, _)| i == id)
                .map_or_else(|| name.to_string(), |(_, n)| n.clone())
        })
        .collect()
}

/// Homarr's system order. Unknown readings sort last; ties keep the integration order.
fn sort(systems: &mut [System], by: &str) {
    let key = |v: Option<f64>| v.unwrap_or(-1.0);
    let desc = |a: f64, b: f64| b.partial_cmp(&a).unwrap_or(std::cmp::Ordering::Equal);
    match by {
        "name" => systems.sort_by_key(|s| s.integration.name.to_lowercase()),
        "provider" => systems.sort_by(|a, b| {
            a.provider
                .to_lowercase()
                .cmp(&b.provider.to_lowercase())
                .then_with(|| {
                    a.integration
                        .name
                        .to_lowercase()
                        .cmp(&b.integration.name.to_lowercase())
                })
        }),
        "cpu" => {
            systems.sort_by(|a, b| desc(key(a.snapshot.cpu_percent), key(b.snapshot.cpu_percent)))
        }
        "memory" => systems.sort_by(|a, b| {
            let m = |s: &System| key(s.snapshot.memory.as_ref().map(|m| m.percent));
            desc(m(a), m(b))
        }),
        "storage" => systems.sort_by(|a, b| {
            let f = |s: &System| key(s.snapshot.fullest_volume.as_ref().and_then(|v| v.percent));
            desc(f(a), f(b))
        }),
        "attention" => systems.sort_by_key(|s| !s.attention),
        _ => {}
    }
}

/// The details the system's sheet lists: processor, version, uptime, load and updates.
fn info(health: Option<&SystemHealthMonitoring>, snap: &Snapshot) -> Value {
    let Some(h) = health else {
        return Value::Null;
    };
    let unit = snap.capabilities.load_unit;
    let load = h
        .load_average
        .as_ref()
        .filter(|_| unit != LoadUnit::None)
        .map(|l| {
            [l.one, l.five, l.fifteen].map(|v| match unit {
                LoadUnit::Percent => percentage(v),
                _ => reading(v),
            })
        })
        .filter(|v| v.iter().any(Option::is_some));
    json!({
        "cpuModelName": h.cpu_model_name,
        "version": h.version,
        "uptime": reading(h.uptime),
        "loadAverage": load,
        "rebootRequired": h.reboot_required,
        "availablePkgUpdates": h.available_pkg_updates,
        "memoryTotal": reading(h.mem_total_in_bytes).filter(|t| *t > 0.0)
            .or(snap.memory.as_ref().map(|m| m.total)),
    })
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
    let o = &c.options;
    let visible: Vec<String> = string_list(&o["visibleStorageVolumes"]);
    let limits = thresholds(o);
    let now = chrono::Utc::now().timestamp_millis();
    let cache_ms = c.cache_ttl(ttl).as_millis() as i64;
    let refresh = refresh_interval(o).map_or(10, |d| d.as_secs());
    let table = o["presentation"] == "table";

    let mut systems: Vec<System> = Vec::new();
    for p in system {
        let kind = p.integration.kind.as_str();
        if !REGISTRY.health_system.contains_key(kind) {
            continue;
        }
        let seen =
            healthhistory::observe(&p.integration.id, p.data.as_ref(), now, cache_ms, refresh);
        let health = seen.health.as_ref();
        let snapshot = systeminfo::project(kind, &p.integration.id, health, &visible, limits);
        let attention = !snapshot.available || seen.stale || !snapshot.alerts.is_empty();
        let row = table.then(|| {
            let mut row = beszelsystemtable::health_row(&p.integration, health);
            // The widget's own volume choice and thresholds, as in the tiles.
            let fullest = snapshot.fullest_volume.as_ref();
            row["disk"] = json!(fullest.and_then(|v| v.percent));
            row["diskName"] = json!(fullest.map(|v| v.name.as_str()));
            if seen.stale {
                row["staleSince"] = json!(seen.updated_at);
            }
            row
        });
        systems.push(System {
            provider: provider_name(kind),
            display_name: String::new(),
            info: info(health, &snapshot),
            snapshot,
            history: seen.history,
            updated_at: seen.updated_at,
            stale: seen.stale,
            attention,
            error: p.error,
            row,
            integration: p.integration,
        });
    }
    let keys: Vec<(&str, &str, &str)> = systems
        .iter()
        .map(|s| {
            (
                s.integration.id.as_str(),
                s.integration.name.as_str(),
                s.integration.kind.as_str(),
            )
        })
        .collect();
    let names = display_names(&keys);
    for (s, name) in systems.iter_mut().zip(names) {
        if let Some(row) = s.row.as_mut() {
            row["name"] = json!(name);
        }
        s.display_name = name;
    }
    sort(
        &mut systems,
        o["systemSort"].as_str().unwrap_or("configured"),
    );

    let sections = string_list(&o["visibleClusterSections"]);
    let any = o["sectionIndicatorRequirement"] == "any";
    let clusters: Vec<Value> = cluster
        .into_iter()
        .filter(|p| {
            REGISTRY
                .health_cluster
                .contains_key(p.integration.kind.as_str())
        })
        .map(|p| {
            let data = p
                .data
                .as_ref()
                .map(|d| healthcluster::view(d, &sections, any));
            json!({ "integration": p.integration, "data": data, "error": p.error })
        })
        .collect();

    Ok(json!({
        "systems": systems,
        "clusters": clusters,
        "metrics": metric_order(o),
        "now": now,
    }))
}

fn string_list(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect()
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
    use crate::widgets::kinds;

    /// Homarr's health-monitoring temperature(): one decimal, °F converted by 1.8 + 32, and a
    /// reading that rounds to zero without a minus sign ("0.0°C", not "-0.0°C").
    #[test]
    fn renderer_formats_temperatures_without_negative_zero() {
        let js = include_str!("../../../static/widgets/healthmonitoring.js");
        assert!(js.contains("const s = (f ? c * 1.8 + 32 : c).toFixed(1);"));
        assert!(js.contains("Number(s) === 0 ? \"0.0\" : s"));
    }

    fn def() -> WidgetDef {
        let mut r = Registry::default();
        kinds::healthmonitoring::register(&mut r);
        r.defs.remove(0)
    }

    #[test]
    fn options_saved_before_the_rebuild_keep_their_metrics() {
        // An older board: no new keys, the memory switch off.
        let o = def().resolve_options(&json!({ "cpu": true, "memory": false, "fileSystem": true }));
        assert_eq!(o["presentation"], "adaptive");
        assert_eq!(o["cpuThreshold"], 90.0);
        assert_eq!(o["metricOrder"], json!([]));
        assert_eq!(metric_order(&o), ["cpu", "storage", "temperature"]);
        // Every switch on (the defaults) gives Homarr's automatic order.
        let o = def().resolve_options(&json!({}));
        assert_eq!(
            metric_order(&o),
            ["cpu", "memory", "storage", "temperature"]
        );
        let o =
            def().resolve_options(&json!({ "cpu": false, "memory": false, "fileSystem": false }));
        assert!(metric_order(&o).is_empty());
    }

    #[test]
    fn chosen_metric_order_wins_and_is_cleaned() {
        let o = def().resolve_options(&json!({
            "metricOrder": ["network", "temperature", "cpu", "temperature", 4, "gpu"],
            "cpu": false,
        }));
        assert_eq!(o["metricOrder"], json!(["temperature", "cpu"]));
        assert_eq!(metric_order(&o), ["temperature", "cpu"]);
        // Only unknown metrics: back to the switches.
        let o = def().resolve_options(&json!({ "metricOrder": ["network"] }));
        assert_eq!(metric_order(&o).len(), 4);
        let o = def().resolve_options(&json!({ "metricOrder": "cpu" }));
        assert_eq!(o["metricOrder"], json!([]));
    }

    #[test]
    fn thresholds_and_choices_are_checked() {
        let o = def().resolve_options(&json!({
            "cpuThreshold": 250,
            "memoryThreshold": "75.4",
            "storageThreshold": "lots",
            "presentation": "carousel",
            "systemSort": "cpu",
            "historyWindow": 15,
        }));
        assert_eq!(o["cpuThreshold"], 100);
        assert_eq!(o["memoryThreshold"], 75);
        assert_eq!(o["storageThreshold"], 90.0);
        assert_eq!(o["presentation"], "adaptive");
        assert_eq!(o["systemSort"], "cpu");
        assert_eq!(o["historyWindow"], "5m");
        let t = thresholds(&o);
        assert_eq!((t.cpu, t.memory, t.storage), (100.0, 75.0, 90.0));
        // Homarr's other options are still there for its boards.
        for key in [
            "gpu",
            "columnOrder",
            "visibleClusterSections",
            "tabOrder",
            "refreshInterval",
        ] {
            assert!(o.get(key).is_some(), "{key}");
        }
    }

    #[test]
    fn repeated_names_say_where_they_are_from() {
        let names = display_names(&[
            ("b", "nas", "glances"),
            ("a", "nas", "glances"),
            ("c", "nas", "dashDot"),
            ("d", "pi", "dashDot"),
        ]);
        assert_eq!(
            names,
            ["#2 Glances · nas", "#1 Glances · nas", "Dash. · nas", "pi"]
        );
        // A provider label that is already someone's name gets a number.
        let names = display_names(&[
            ("a", "Glances · x", "dashDot"),
            ("b", "x", "glances"),
            ("c", "x", "dashDot"),
        ]);
        assert_eq!(names, ["Glances · x", "#1 Glances · x", "Dash. · x"]);
    }

    fn system(name: &str, kind: &str, cpu: Option<f64>, health: bool) -> System {
        let h = SystemHealthMonitoring {
            cpu_utilization: cpu,
            ..Default::default()
        };
        let snapshot =
            systeminfo::project(kind, name, health.then_some(&h), &[], Thresholds::default());
        System {
            integration: IntegrationRef {
                id: name.into(),
                name: name.into(),
                kind: kind.into(),
                interact: false,
            },
            display_name: name.into(),
            provider: provider_name(kind),
            attention: !snapshot.available || !snapshot.alerts.is_empty(),
            snapshot,
            info: Value::Null,
            history: Vec::new(),
            updated_at: None,
            stale: false,
            error: None,
            row: None,
        }
    }

    #[test]
    fn systems_sort_with_unknown_readings_last() {
        let order = |by: &str| {
            let mut v = vec![
                system("b", "glances", Some(20.0), true),
                system("a", "dashDot", None, true),
                system("c", "glances", Some(95.0), true),
                system("d", "glances", None, false),
            ];
            sort(&mut v, by);
            v.iter()
                .map(|s| s.integration.name.clone())
                .collect::<Vec<_>>()
                .join("")
        };
        assert_eq!(order("configured"), "bacd");
        assert_eq!(order("name"), "abcd");
        assert_eq!(order("cpu"), "cbad");
        assert_eq!(order("provider"), "abcd");
        // High CPU and unavailable first, the rest in their order.
        assert_eq!(order("attention"), "cdba");
    }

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
