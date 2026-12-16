//! The "beszelSystemTable" widget, shown as "System info (table)": every Beszel system, and
//! each system health integration (Dash., Glances, OpenMediaVault, Synology, TrueNAS, Unraid,
//! ReCasaOS) as a system of its own, in one sortable table. Beszel rows open the system's
//! charts. Ported from Homarr's widgets/src/beszel-system-table (model.ts for the rows).
//!
//! The kind keeps its old id, options and column keys, so saved tables keep working.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::beszelsystemgrid::{METRIC_OPTIONS, status_filter, systems};
use super::systeminfo::{self, LoadUnit, SYSTEM_KINDS, Thresholds, percentage, reading};
use crate::integrations::{REGISTRY, SystemHealthMonitoring};
use crate::widgets::{
    IntegrationRef, Opt, PerIntegration, Registry, WidgetCtx, WidgetDef, to_value,
};

pub fn register(r: &mut Registry) {
    let columns: Vec<&str> = METRIC_OPTIONS.iter().map(|(k, _)| *k).collect();
    let kinds: Vec<&'static str> = std::iter::once("beszel")
        .chain(SYSTEM_KINDS.iter().copied())
        .collect();
    r.add(
        WidgetDef::new("beszelSystemTable", "System info (table)", "server")
            .describe(
                "Systems from Beszel and system health integrations in one sortable table, with status at a glance.",
            )
            .integrations(&kinds)
            .size(4, 3)
            .refresh(30)
            .migrate(migrate)
            .opt(Opt::multi_select(
                "columns",
                "Columns",
                &columns,
                &[
                    ("showCpu", "CPU"),
                    ("showMemory", "Memory"),
                    ("showDisk", "Disk"),
                    ("showGpu", "GPU"),
                    ("showLoadAvg", "Load average"),
                    ("showNet", "Network"),
                    ("showTemp", "Temperature"),
                    ("showBattery", "Battery"),
                    ("showServices", "Services"),
                    ("showUptime", "Uptime"),
                    ("showAgent", "Agent version"),
                ],
            ))
            .opt(status_filter())
            .opt(Opt::switch(
                "fahrenheit",
                "Temperature in Fahrenheit",
                false,
            ))
            .opt(Opt::select(
                "sortBy",
                "Sort by",
                "name",
                &[
                    ("name", "System"),
                    ("cpu", "CPU"),
                    ("memory", "Memory"),
                    ("disk", "Disk"),
                    ("gpu", "GPU"),
                    ("loadAvg", "Load average"),
                    ("netBytes", "Network"),
                    ("temp", "Temperature"),
                    ("services", "Services"),
                    ("uptime", "Uptime"),
                    ("agentVersion", "Agent version"),
                ],
            ))
            .opt(Opt::select(
                "sortDirection",
                "Sort direction",
                "asc",
                &[("asc", "Ascending"), ("desc", "Descending")],
            ))
            .opts(Opt::table_layout()),
    );
    r.data.insert("beszelSystemTable", |c| Box::pin(data(c)));
    r.actions.insert("beszelSystemTable", |c, p| {
        Box::pin(super::beszelsystemstats::chart_action(c, p))
    });
}

/// Older Homarr tables saved each column as its own switch (`showGpu: false`, …); those
/// become the `columns` list (Homarr's `normalizeBeszelTableOptions`). A saved list keeps its
/// columns, without repeats or keys that aren't columns.
fn migrate(o: &mut Map<String, Value>) {
    let keys = METRIC_OPTIONS.map(|(k, _)| k);
    let columns: Vec<&str> = match o.get("columns") {
        Some(Value::Array(list)) => {
            let mut out: Vec<&str> = Vec::new();
            for k in list.iter().filter_map(Value::as_str) {
                if let Some(k) = keys.iter().copied().find(|x| *x == k)
                    && !out.contains(&k)
                {
                    out.push(k);
                }
            }
            out
        }
        _ if keys
            .iter()
            .any(|k| o.get(*k).is_some_and(Value::is_boolean)) =>
        {
            keys.into_iter()
                .filter(|k| o.get(*k) != Some(&Value::Bool(false)))
                .collect()
        }
        _ => return,
    };
    o.insert("columns".into(), json!(columns));
}

/// `{ sources }`: for each attached integration, in order, `{ integration, error?, rows }`.
/// Each integration is fetched and cached on its own, so one that fails leaves the others'
/// rows in place; it gets one unavailable row of its own.
async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let (beszel, health) = tokio::join!(
        systems(&c),
        c.each(
            &REGISTRY.health_system,
            "health:system",
            Duration::from_secs(8),
            |f, ctx| f(ctx)
        ),
    );
    let sources: Vec<Value> = beszel
        .into_iter()
        .zip(health)
        .map(|(b, h)| {
            if b.integration.kind == "beszel" {
                beszel_source(b)
            } else {
                health_source(h)
            }
        })
        .collect();
    Ok(json!({ "sources": to_value(sources)? }))
}

fn source(integration: &IntegrationRef, error: Option<String>, rows: Vec<Value>) -> Value {
    json!({ "integration": integration, "error": error, "rows": rows })
}

fn beszel_source(p: PerIntegration<Value>) -> Value {
    let rows = match (&p.data, &p.error) {
        (Some(Value::Array(systems)), None) => systems
            .iter()
            .map(|s| beszel_row(&p.integration, s))
            .collect(),
        _ => vec![health_row(&p.integration, None)],
    };
    source(&p.integration, p.error, rows)
}

fn health_source(p: PerIntegration<SystemHealthMonitoring>) -> Value {
    let rows = vec![health_row(&p.integration, p.data.as_ref())];
    source(&p.integration, p.error, rows)
}

/// A Beszel reading that may be a default zero from an older summary (Homarr's
/// `beszelReading`): unavailable when Beszel says it wasn't reported, or when it doesn't say
/// and the value is zero.
fn beszel_reading(v: &Value, reported: &Value) -> Value {
    let n = v.as_f64();
    match reported.as_bool() {
        Some(false) => Value::Null,
        None if n == Some(0.0) => Value::Null,
        _ => json!(reading(n)),
    }
}

/// Homarr's `beszelSystemTableRow`: a Beszel system (as the adapter's `system_row` gives it)
/// as a table row.
pub fn beszel_row(integration: &IntegrationRef, system: &Value) -> Value {
    let mut row = system.as_object().cloned().unwrap_or_default();
    let reported = row.remove("reportedMetrics").unwrap_or(Value::Null);
    let id = system["id"].as_str().unwrap_or("");
    row.insert("rowKey".into(), json!(format!("{}:{id}", integration.id)));
    row.insert("integrationId".into(), json!(integration.id));
    row.insert("integrationKind".into(), json!(integration.kind));
    row.insert("integrationName".into(), json!(integration.name));
    row.insert("loadUnit".into(), json!(LoadUnit::Load));
    row.insert("beszel".into(), json!(true));
    for key in ["gpu", "netBytes", "services"] {
        let v = beszel_reading(&system[key], &reported[key]);
        row.insert(key.into(), v);
    }
    if reported["cores"] == json!(false) {
        row.insert("cores".into(), Value::Null);
    }
    if reported["sample"] == json!(false) {
        for key in [
            "cpu", "memory", "disk", "gpu", "loadAvg", "netBytes", "temp", "battery", "services",
            "uptime",
        ] {
            row.insert(key.into(), Value::Null);
        }
    }
    Value::Object(row)
}

/// Homarr's `healthSystemTableRow`: one system health integration as a row. With no reading
/// (the integration failed), every value is unavailable and the row is marked so.
pub fn health_row(integration: &IntegrationRef, health: Option<&SystemHealthMonitoring>) -> Value {
    let snap = systeminfo::project(
        &integration.kind,
        &integration.id,
        health,
        &[],
        Thresholds::default(),
    );
    let unit = snap.capabilities.load_unit;
    let load_avg = health
        .and_then(|h| h.load_average.as_ref())
        .filter(|_| unit != LoadUnit::None)
        .map(|l| {
            [l.one, l.five, l.fifteen].map(|v| match unit {
                LoadUnit::Percent => percentage(v),
                _ => reading(v),
            })
        })
        .filter(|values| values.iter().any(Option::is_some));
    let memory_total = health
        .and_then(|h| reading(h.mem_total_in_bytes))
        .filter(|t| *t > 0.0)
        .or(snap.memory.as_ref().map(|m| m.total));
    json!({
        "id": integration.id,
        "rowKey": integration.id,
        "integrationId": integration.id,
        "integrationKind": integration.kind,
        "integrationName": integration.name,
        "name": integration.name,
        "status": if health.is_some() { "up" } else { "down" },
        "unavailable": health.is_none(),
        "cpu": snap.cpu_percent,
        "memory": snap.memory.as_ref().map(|m| m.percent),
        "memoryTotal": memory_total,
        "disk": snap.fullest_volume.as_ref().and_then(|v| v.percent),
        "diskName": snap.fullest_volume.as_ref().map(|v| v.name.as_str()),
        "extraFilesystems": {},
        "gpu": null,
        "loadAvg": load_avg,
        "loadUnit": unit,
        "netBytes": null,
        "temp": snap.temperature,
        "battery": null,
        "services": null,
        "uptime": health.and_then(|h| reading(h.uptime)),
        "agentVersion": "",
        "hostname": "",
        "osName": "",
        "cpuModel": health.map(|h| h.cpu_model_name.as_str()).unwrap_or(""),
        "cores": null,
        "threads": null,
        "beszel": false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrations::{FileSystem, LoadAverage};

    fn integration(kind: &str) -> IntegrationRef {
        IntegrationRef {
            id: "i1".into(),
            name: "Home NAS".into(),
            kind: kind.into(),
            interact: false,
        }
    }

    #[test]
    fn defaults_show_every_column() {
        let d = crate::widgets::REGISTRY.def("beszelSystemTable").unwrap();
        assert_eq!(d.name, "System info (table)");
        let o = d.resolve_options(&json!({}));
        assert_eq!(o["columns"].as_array().unwrap().len(), 11);
        assert_eq!(o["sortBy"], "name");
        for kind in [
            "beszel",
            "dashDot",
            "glances",
            "openmediavault",
            "synology",
            "truenas",
            "unraid",
        ] {
            assert!(d.integrations.contains(&kind), "{kind}");
        }
    }

    #[test]
    fn saved_beszel_tables_keep_their_layout() {
        let d = crate::widgets::REGISTRY.def("beszelSystemTable").unwrap();
        let saved = json!({
            "columns": ["showTemp", "showCpu", "showUptime"],
            "statusFilter": "up",
            "fahrenheit": true,
            "sortBy": "temp",
            "sortDirection": "desc",
            "columnOrder": "[\"cpu\",\"name\",\"temp\",\"uptime\"]",
            "columnWidths": "{\"name\":220,\"cpu\":90}",
        });
        assert_eq!(d.resolve_options(&saved), saved);
    }

    #[test]
    fn older_column_switches_become_the_column_list() {
        let d = crate::widgets::REGISTRY.def("beszelSystemTable").unwrap();
        let o = d.resolve_options(&json!({
            "showGpu": false, "showBattery": false, "showCpu": true, "columnOrder": "[\"cpu\"]"
        }));
        let columns: Vec<&str> = o["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(columns.len(), 9);
        assert!(!columns.contains(&"showGpu") && !columns.contains(&"showBattery"));
        assert_eq!(o["columnOrder"], "[\"cpu\"]");
        assert!(o.get("showGpu").is_none());
        // A saved list wins over switches, and loses repeats and unknown keys.
        let o = d.resolve_options(&json!({
            "columns": ["showCpu", "bogus", "showCpu", 3, "showDisk"], "showDisk": false
        }));
        assert_eq!(o["columns"], json!(["showCpu", "showDisk"]));
        // An empty list stays empty.
        let o = d.resolve_options(&json!({ "columns": [] }));
        assert_eq!(o["columns"], json!([]));
    }

    #[test]
    fn beszel_rows_keep_measurements_and_drop_default_zeros() {
        let system = json!({
            "id": "s1", "name": "web", "status": "up", "cpu": 12.5, "memory": 40.0, "disk": 60.0,
            "gpu": 0.0, "netBytes": 0.0, "services": 0.0, "loadAvg": [0.5, 0.4, 0.3],
            "temp": 40.0, "uptime": 60.0, "cores": 4.0, "threads": 8.0,
            "reportedMetrics": { "sample": true, "cores": true, "gpu": true, "netBytes": false, "services": true }
        });
        let row = beszel_row(&integration("beszel"), &system);
        assert_eq!(row["rowKey"], "i1:s1");
        assert_eq!(row["integrationName"], "Home NAS");
        assert_eq!(row["beszel"], true);
        assert_eq!(row["loadUnit"], "load");
        // Reported zeros are real; an unreported one is unavailable.
        assert_eq!(row["gpu"], json!(0.0));
        assert_eq!(row["services"], json!(0.0));
        assert_eq!(row["netBytes"], Value::Null);
        assert_eq!(row["cpu"], json!(12.5));
        assert!(row.get("reportedMetrics").is_none());

        // An older summary without reportedMetrics: zero means "not reported".
        let mut old = system.clone();
        old.as_object_mut().unwrap().remove("reportedMetrics");
        let row = beszel_row(&integration("beszel"), &old);
        assert_eq!(row["gpu"], Value::Null);
        assert_eq!(row["cores"], json!(4.0));

        // A paused system's zeros aren't a sample, and an unknown core count isn't 1.
        let mut paused = system.clone();
        paused["status"] = json!("paused");
        paused["reportedMetrics"]["sample"] = json!(false);
        paused["reportedMetrics"]["cores"] = json!(false);
        let row = beszel_row(&integration("beszel"), &paused);
        for key in [
            "cpu", "memory", "disk", "loadAvg", "temp", "uptime", "gpu", "cores",
        ] {
            assert_eq!(row[key], Value::Null, "{key}");
        }
        assert_eq!(row["status"], "paused");
    }

    #[test]
    fn health_rows_follow_the_shared_model() {
        let h = SystemHealthMonitoring {
            cpu_model_name: "Celeron J4125".into(),
            cpu_utilization: Some(25.0),
            mem_used_in_bytes: Some(2.0),
            mem_available_in_bytes: Some(6.0),
            uptime: Some(3600.0),
            load_average: Some(LoadAverage {
                one: Some(0.5),
                five: None,
                fifteen: Some(-1.0),
            }),
            cpu_temp: Some(48.0),
            file_system: vec![
                FileSystem {
                    device_name: "volume_1".into(),
                    used: "40".into(),
                    available: "60".into(),
                    percentage: 40.0,
                },
                FileSystem {
                    device_name: "volume_2".into(),
                    used: "70".into(),
                    available: "30".into(),
                    percentage: 70.0,
                },
            ],
            ..Default::default()
        };
        let row = health_row(&integration("synology"), Some(&h));
        assert_eq!(row["rowKey"], "i1");
        assert_eq!(row["name"], "Home NAS");
        assert_eq!(row["status"], "up");
        assert_eq!(row["unavailable"], false);
        assert_eq!(row["cpu"], json!(25.0));
        assert_eq!(row["memory"], json!(25.0));
        assert_eq!(row["memoryTotal"], json!(8.0));
        assert_eq!(row["disk"], json!(70.0));
        assert_eq!(row["diskName"], "volume_2");
        assert_eq!(row["loadAvg"], json!([0.5, null, null]));
        assert_eq!(row["loadUnit"], "load");
        assert_eq!(row["temp"], json!(48.0));
        assert_eq!(row["uptime"], json!(3600.0));
        assert_eq!(row["cpuModel"], "Celeron J4125");
        assert_eq!(row["beszel"], false);
        for key in ["gpu", "netBytes", "battery", "services", "cores"] {
            assert_eq!(row[key], Value::Null, "{key}");
        }

        // Dash. reports its load as CPU percent (above 100 is not a reading) and its own
        // installed memory.
        let dash = SystemHealthMonitoring {
            load_average: Some(LoadAverage {
                one: Some(12.0),
                five: Some(130.0),
                fifteen: Some(10.0),
            }),
            mem_used_in_bytes: Some(2.0),
            mem_available_in_bytes: Some(6.0),
            mem_total_in_bytes: Some(16.0),
            ..Default::default()
        };
        let row = health_row(&integration("dashDot"), Some(&dash));
        assert_eq!(row["loadUnit"], "percent");
        assert_eq!(row["loadAvg"], json!([12.0, null, 10.0]));
        assert_eq!(row["memoryTotal"], json!(16.0));

        // A provider without load averages shows none, even if one is sent.
        let row = health_row(&integration("glances"), Some(&dash));
        assert_eq!(row["loadUnit"], "none");
        assert_eq!(row["loadAvg"], Value::Null);
    }

    #[test]
    fn failed_integrations_keep_a_row_of_their_own() {
        let failed = PerIntegration::<SystemHealthMonitoring> {
            integration: integration("truenas"),
            data: None,
            error: Some("Connection refused".into()),
        };
        let s = health_source(failed);
        assert_eq!(s["error"], "Connection refused");
        let row = &s["rows"][0];
        assert_eq!(row["status"], "down");
        assert_eq!(row["unavailable"], true);
        for key in ["cpu", "memory", "disk", "loadAvg", "temp", "uptime"] {
            assert_eq!(row[key], Value::Null, "{key}");
        }

        let failed = PerIntegration::<Value> {
            integration: integration("beszel"),
            data: None,
            error: Some("Unauthorised".into()),
        };
        let s = beszel_source(failed);
        assert_eq!(s["rows"].as_array().unwrap().len(), 1);
        assert_eq!(s["rows"][0]["unavailable"], true);

        let ok = PerIntegration::<Value> {
            integration: integration("beszel"),
            data: Some(
                json!([{ "id": "a", "name": "a", "status": "up" }, { "id": "b", "name": "b", "status": "down" }]),
            ),
            error: None,
        };
        let s = beszel_source(ok);
        assert_eq!(s["error"], Value::Null);
        assert_eq!(s["rows"][1]["rowKey"], "i1:b");
    }
}
