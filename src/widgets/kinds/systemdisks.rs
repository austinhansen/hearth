//! The "systemDisks" widget: how full each disk is, from health-monitoring integrations or,
//! when none is attached, on the machine Hearth runs on (a Hearth extra).
//! Ported from Homarr's widgets/src/system-disks.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::healthmonitoring::system_view;
use crate::integrations::REGISTRY;
use crate::system::DiskInfo;
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

/// Homarr's widget-integration-map entry for systemDisks.
const KINDS: &[&str] = &[
    "dashDot",
    "openmediavault",
    "truenas",
    "unraid",
    "synology",
    "recasaos",
    "mock",
];

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("systemDisks", "System disks", "disk")
            .describe("How full each disk is on a server or NAS, or on the machine Hearth runs on. In Docker, mount a drive to see it.")
            .integrations(KINDS)
            .optional_integrations()
            .size(2, 2)
            .refresh_interval(10)
            .opt(Opt::switch("showTemperatureIfAvailable", "Show temperature if available", true))
            .opt(Opt::select(
                "displayMode",
                "Display",
                "percentage",
                &[("percentage", "Percentage"), ("absolute", "Absolute"), ("free", "Free")],
            ))
            .opt(Opt::switch("showBackgroundBar", "Show background bar", true))
            .opt(
                Opt::multi_text("visibleStorageVolumes", "Visible storage volumes")
                    .help("Device names to show, such as /dev/sda or nvme0n1, optionally as <integration id>:<name>. Leave empty to show every volume."),
            ),
    );
    r.data.insert("systemDisks", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    if c.integrations.is_empty() {
        let disks: Vec<Value> = c.st.machine.disks().into_iter().map(local_disk).collect();
        return Ok(json!([{ "integration": null, "data": disks }]));
    }
    let visible: Vec<String> = c.options["visibleStorageVolumes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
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
            .map(|p| {
                let id = p.integration.id.clone();
                let disks = p.data.map(|d| {
                    let v = system_view(d, &visible, &id);
                    v["disks"]
                        .as_array()
                        .map(|a| a.iter().map(health_disk).collect::<Vec<_>>())
                        .unwrap_or_default()
                });
                json!({ "integration": p.integration, "data": disks, "error": p.error })
            })
            .collect(),
    ))
}

/// Parses a byte count the integrations report as text.
fn num(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        .unwrap_or(0.0)
}

/// One of the Health monitoring widget's matched disks, in this renderer's shape.
fn health_disk(d: &Value) -> Value {
    let used = num(&d["used"]);
    json!({
        "name": d["deviceName"],
        "used": used,
        "total": used + num(&d["available"]),
        "percentage": d["percentage"],
        "temperature": d["temperature"],
    })
}

fn local_disk(d: DiskInfo) -> Value {
    let pct = if d.total > 0 {
        d.used as f64 / d.total as f64 * 100.0
    } else {
        0.0
    };
    json!({
        "name": d.mount,
        "title": format!("{} ({})", d.name, d.fs),
        "used": d.used,
        "total": d.total,
        "percentage": pct,
        "temperature": null,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_health_disks() {
        let d = health_disk(&json!({
            "deviceName": "/dev/sda", "used": "25", "available": "75", "percentage": 25.0, "temperature": 31.0,
        }));
        assert_eq!(d["used"], 25.0);
        assert_eq!(d["total"], 100.0);
        assert_eq!(d["temperature"], 31.0);
        assert_eq!(d["name"], "/dev/sda");
    }

    #[test]
    fn maps_local_disks() {
        let d = local_disk(DiskInfo {
            name: "sda1".into(),
            mount: "/".into(),
            fs: "ext4".into(),
            total: 200,
            used: 50,
        });
        assert_eq!(d["percentage"], 25.0);
        assert_eq!(d["temperature"], Value::Null);
        let empty = local_disk(DiskInfo {
            name: "x".into(),
            mount: "/x".into(),
            fs: "tmpfs".into(),
            total: 0,
            used: 0,
        });
        assert_eq!(empty["percentage"], 0.0);
    }
}
