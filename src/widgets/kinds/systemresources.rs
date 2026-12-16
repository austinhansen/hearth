//! The "systemResources" widget: CPU, memory, network and disks of a health-monitoring
//! integration, or of the machine Hearth runs on when none is attached (a Hearth extra).
//! Ported from Homarr's widgets/src/system-resources.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::{REGISTRY, SystemHealthMonitoring};
use crate::system::{DiskInfo, Resources};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

/// Homarr's healthMonitoringSystemIntegrationKinds.
const KINDS: &[&str] = &[
    "dashDot",
    "glances",
    "openmediavault",
    "synology",
    "truenas",
    "unraid",
    "recasaos",
    "mock",
];

const LAYOUTS: &[(&str, &str)] = &[
    ("vertical", "Vertical"),
    ("horizontal", "Horizontal"),
    ("grid", "Grid"),
];

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("systemResources", "System resources", "cpu")
            .describe("CPU, memory, network and disks of a server or NAS, or of the machine Hearth runs on.")
            .integrations(KINDS)
            .optional_integrations()
            .size(2, 2)
            .refresh_interval(10)
            .opt(Opt::switch("hasShadow", "Shadow", true))
            .opt(
                Opt::select("resourceLayout", "Resource layout", "vertical", LAYOUTS)
                    .help("How the resources are laid out."),
            )
            .opt(
                Opt::select("subresourceLayout", "Sub-resource layout", "grid", LAYOUTS)
                    .help("How CPU cores and disks are laid out within their resource."),
            )
            .opt(Opt::multi_select(
                "visibleCharts",
                "Show",
                &["cpu", "memory", "network"],
                &[
                    ("cpu", "CPU"),
                    ("cpuCores", "CPU cores"),
                    ("memory", "Memory"),
                    ("gpu", "GPU"),
                    ("network", "Network"),
                    ("disk", "System disks"),
                    ("swap", "Swap"),
                    ("load", "Load average"),
                ],
            ))
            .opt(Opt::select(
                "labelDisplayMode",
                "Labels",
                "textWithIcon",
                &[
                    ("textWithIcon", "Text and icon"),
                    ("text", "Text"),
                    ("icon", "Icon"),
                    ("hidden", "Hidden"),
                ],
            ))
            .opt(Opt::select(
                "diskDisplayMode",
                "Disk display",
                "percentage",
                &[
                    ("percentage", "Percentage"),
                    ("free", "Free"),
                    ("absolute", "Absolute"),
                    ("combined", "Combined"),
                ],
            )),
    );
    r.data.insert("systemResources", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    if c.integrations.is_empty() {
        let r =
            c.st.machine
                .resources()
                .ok_or_else(|| "Hearth can't read this machine's resources.".to_string())?;
        return Ok(json!([{ "integration": null, "data": from_local(r, c.st.machine.disks()) }]));
    }
    let results = c
        .each(
            &REGISTRY.health_system,
            "health:system",
            Duration::from_secs(8),
            |f, ctx| f(ctx),
        )
        .await;
    Ok(Value::Array(
        results
            .into_iter()
            .map(|p| json!({ "integration": p.integration, "data": p.data.map(from_health), "error": p.error }))
            .collect(),
    ))
}

/// Parses a byte count the integrations report as text.
pub(crate) fn num(s: &str) -> f64 {
    s.trim().parse::<f64>().unwrap_or(0.0)
}

/// The renderer's shape from an integration's system health. Integrations don't report
/// per-core load, GPU, network or swap, so those stay empty and the renderer skips them.
/// Readings the integration didn't send are null, which the renderer shows as unavailable.
fn from_health(d: SystemHealthMonitoring) -> Value {
    let memory = d.memory();
    let disks: Vec<Value> = d
        .file_system
        .iter()
        .map(|f| {
            let used = num(&f.used);
            let total = used + num(&f.available);
            json!({ "name": f.device_name, "used": used, "total": total })
        })
        .collect();
    json!({
        "cpu": d.cpu_utilization,
        "cpuCores": [],
        "cpuName": d.cpu_model_name,
        "cpuTemp": d.cpu_temp,
        "memUsed": memory.map(|(used, _)| used),
        "memTotal": memory.map(|(_, total)| total),
        "gpu": [],
        "network": null,
        "load": d.load_average.map(|l| vec![l.one, l.five, l.fifteen]),
        "uptime": d.uptime,
        "host": null,
        "disks": disks,
    })
}

fn from_local(r: Resources, disks: Vec<DiskInfo>) -> Value {
    let disks: Vec<Value> = disks
        .into_iter()
        .map(|d| json!({ "name": d.mount, "used": d.used, "total": d.total }))
        .collect();
    json!({
        "cpu": r.cpu,
        "cpuCores": r.cpu_cores,
        "cpuName": r.cpu_name,
        "cpuTemp": r.cpu_temp,
        "memUsed": r.mem_used,
        "memTotal": r.mem_total,
        "swapUsed": r.swap_used,
        "swapTotal": r.swap_total,
        "gpu": [],
        "network": { "down": r.net_down, "up": r.net_up },
        "load": r.load,
        "uptime": r.uptime,
        "host": r.host,
        "disks": disks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrations::{FileSystem, LoadAverage};

    #[test]
    fn maps_health_to_resources() {
        let d = SystemHealthMonitoring {
            cpu_utilization: Some(12.5),
            mem_used_in_bytes: Some(4.0),
            mem_available_in_bytes: Some(12.0),
            load_average: Some(LoadAverage {
                one: Some(1.0),
                five: Some(0.5),
                fifteen: Some(0.25),
            }),
            file_system: vec![FileSystem {
                device_name: "/dev/sda1".into(),
                used: "30".into(),
                available: " 70 ".into(),
                percentage: 30.0,
            }],
            ..Default::default()
        };
        let v = from_health(d);
        assert_eq!(v["cpu"], 12.5);
        assert_eq!(v["memTotal"], 16.0);
        assert_eq!(v["load"], json!([1.0, 0.5, 0.25]));
        assert_eq!(v["network"], Value::Null);
        assert_eq!(
            v["disks"][0],
            json!({ "name": "/dev/sda1", "used": 30.0, "total": 100.0 })
        );
    }

    #[test]
    fn missing_readings_stay_null() {
        let v = from_health(SystemHealthMonitoring {
            mem_used_in_bytes: Some(4.0),
            load_average: Some(LoadAverage {
                one: Some(1.0),
                five: None,
                fifteen: None,
            }),
            ..Default::default()
        });
        assert_eq!(v["cpu"], Value::Null);
        // Used memory alone isn't enough for a meter.
        assert_eq!(
            (&v["memUsed"], &v["memTotal"]),
            (&Value::Null, &Value::Null)
        );
        assert_eq!(v["uptime"], Value::Null);
        assert_eq!(v["load"], json!([1.0, null, null]));
    }

    #[test]
    fn unparseable_sizes_are_zero() {
        assert_eq!(num("n/a"), 0.0);
        assert_eq!(num("1024"), 1024.0);
    }
}
