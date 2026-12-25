//! The "beszelSystemStats" widget: charts of one Beszel system's CPU, memory, disk, network,
//! GPU and Docker containers over a chosen period.
//! Ported from Homarr's widgets/src/beszel-system-stats and beszel/_shared (chart.tsx,
//! stats-view.tsx). The series are built here so the renderer only draws them.
//!
//! Homarr's "Live" period streams one-second samples over SSE; Hearth polls the latest
//! one-minute records instead.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::{self, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

use super::beszelsystemgrid::systems;

const MIB: f64 = 1024.0 * 1024.0;
const GIB: f64 = 1024.0 * MIB;

pub const PERIODS: [(&str, &str); 6] = [
    ("1m", "Live"),
    ("1h", "1 hour"),
    ("12h", "12 hours"),
    ("24h", "24 hours"),
    ("1w", "1 week"),
    ("30d", "30 days"),
];

/// Chart switches: option key, label, chart key.
const CHARTS: [(&str, &str, &str); 11] = [
    ("showCpu", "Show CPU chart", "cpu"),
    ("showMemory", "Show memory chart", "memory"),
    ("showDisk", "Show disk chart", "disk"),
    ("showDiskIO", "Show disk I/O chart", "diskIO"),
    ("showNetwork", "Show network chart", "network"),
    ("showGpuUsage", "Show GPU usage chart", "gpuUsage"),
    ("showGpuMemory", "Show GPU memory chart", "gpuMemory"),
    ("showGpuPower", "Show GPU power chart", "gpuPower"),
    ("showDockerCpu", "Show Docker CPU chart", "dockerCpu"),
    (
        "showDockerMemory",
        "Show Docker memory chart",
        "dockerMemory",
    ),
    (
        "showDockerNetwork",
        "Show Docker network chart",
        "dockerNetwork",
    ),
];

pub fn register(r: &mut Registry) {
    let mut def = WidgetDef::new("beszelSystemStats", "Beszel system stats", "stats")
        .describe("Charts of one system's CPU, memory, disk, network, GPU and Docker containers over time.")
        .integrations(&["beszel"])
        .size(1, 1)
        .refresh(10)
        .opt(Opt::text("systemId", "System", "").help("The system's name or ID in Beszel. With a system here, the widget shows its name and lets you switch systems. Leave empty to show the first system, without its name."))
        .opt(Opt::select("timePeriod", "Time period", "1h", &PERIODS));
    for (key, label, _) in CHARTS {
        def = def.opt(Opt::switch(key, label, true));
    }
    r.add(def);
    r.data.insert("beszelSystemStats", |c| Box::pin(data(c)));
    r.actions
        .insert("beszelSystemStats", |c, p| Box::pin(chart_action(c, p)));
}

// --- chart building ----------------------------------------------------------------------------

/// Which charts to build, by chart key.
pub type Visibility = HashMap<&'static str, bool>;

pub fn all_visible() -> Visibility {
    CHARTS.iter().map(|(_, _, k)| (*k, true)).collect()
}

fn visibility_from_options(o: &Value) -> Visibility {
    CHARTS
        .iter()
        .map(|(opt, _, k)| (*k, o[*opt].as_bool().unwrap_or(true)))
        .collect()
}

/// Bytes per second from the newer byte field, else the legacy MiB/s one.
fn rate(bytes: &Value, legacy_mib: &Value) -> f64 {
    bytes
        .as_f64()
        .unwrap_or_else(|| legacy_mib.as_f64().unwrap_or(0.0) * MIB)
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

struct Chart {
    key: &'static str,
    title: &'static str,
    subtitle: &'static str,
    /// percent, bytes, rate or watts
    unit: &'static str,
    stacked: bool,
    series: Vec<(String, String)>,
    rows: Vec<Vec<Option<f64>>>,
}

impl Chart {
    fn new(
        key: &'static str,
        title: &'static str,
        subtitle: &'static str,
        unit: &'static str,
        stacked: bool,
    ) -> Self {
        Chart {
            key,
            title,
            subtitle,
            unit,
            stacked,
            series: Vec::new(),
            rows: Vec::new(),
        }
    }
    fn series(mut self, s: Vec<(String, String)>) -> Self {
        self.series = s;
        self
    }
    fn json(self, times: &[String]) -> Value {
        json!({
            "key": self.key, "title": self.title, "subtitle": self.subtitle, "unit": self.unit,
            "stacked": self.stacked,
            "series": self.series.iter().map(|(n, c)| json!({ "name": n, "color": c })).collect::<Vec<_>>(),
            "times": times, "values": self.rows,
        })
    }
}

const CPU: &str = "hsl(220 70% 50%)";
const MEMORY: &str = "hsl(160 60% 45%)";
const CACHE: &str = "hsl(160 60% 45% / 0.5)";
const DISK: &str = "hsl(280 65% 60%)";
const WRITE: &str = "hsl(30 80% 55%)";
const SENT: &str = "hsl(340 75% 55%)";

fn container_color(rank: usize, count: usize) -> String {
    format!("hsl({} 65% 55%)", rank * 360 / count.max(1))
}

/// Records oldest first (the API sends newest first).
fn chronological(records: &[Value]) -> Vec<&Value> {
    let mut r: Vec<&Value> = records.iter().collect();
    r.sort_by(|a, b| {
        a["created"]
            .as_str()
            .unwrap_or("")
            .cmp(b["created"].as_str().unwrap_or(""))
    });
    r
}

fn s(n: &str) -> String {
    n.to_string()
}

/// Every chart Homarr's stats view would draw for these records, in its order, skipping
/// hidden ones and ones without data.
pub fn build_charts(
    system_stats: &[Value],
    container_stats: &[Value],
    vis: &Visibility,
) -> Vec<Value> {
    let on = |k: &str| vis.get(k).copied().unwrap_or(false);
    let mut out = Vec::new();
    let sys = chronological(system_stats);
    let times: Vec<String> = sys
        .iter()
        .map(|r| r["created"].as_str().unwrap_or("").to_string())
        .collect();
    let st = |r: &&Value| r["stats"].clone();

    if !sys.is_empty() {
        if on("cpu") {
            let mut c = Chart::new(
                "cpu",
                "CPU usage",
                "Average system-wide CPU utilization",
                "percent",
                false,
            )
            .series(vec![(s("CPU"), s(CPU))]);
            c.rows = sys.iter().map(|r| vec![Some(f(&st(r)["cpu"]))]).collect();
            out.push(c.json(&times));
        }
        if on("memory") {
            let mut c = Chart::new(
                "memory",
                "Memory usage",
                "Precise utilization at the recorded time",
                "bytes",
                true,
            )
            .series(vec![(s("Used"), s(MEMORY)), (s("Cache/Buffers"), s(CACHE))]);
            c.rows = sys
                .iter()
                .map(|r| {
                    let x = st(r);
                    vec![Some(f(&x["mu"]) * GIB), Some(f(&x["mb"]) * GIB)]
                })
                .collect();
            out.push(c.json(&times));
        }
        let mut efs: Vec<String> = Vec::new();
        for r in &sys {
            for k in r["stats"]["efs"]
                .as_object()
                .into_iter()
                .flat_map(|m| m.keys())
            {
                if !efs.contains(k) {
                    efs.push(k.clone());
                }
            }
        }
        if on("disk") {
            let mut series = vec![(s("Root"), s(DISK))];
            series.extend(efs.iter().map(|p| (p.clone(), s(DISK))));
            let mut c = Chart::new("disk", "Disk usage", "Usage by filesystem", "bytes", true)
                .series(series);
            c.rows = sys
                .iter()
                .map(|r| {
                    let x = st(r);
                    let mut row = vec![Some(f(&x["du"]) * GIB)];
                    row.extend(efs.iter().map(|p| Some(f(&x["efs"][p]["du"]) * GIB)));
                    row
                })
                .collect();
            out.push(c.json(&times));
        }
        if on("diskIO") {
            let mut series = vec![(s("Root Write"), s(WRITE)), (s("Root Read"), s(CPU))];
            for p in &efs {
                series.push((format!("{p} Write"), s(WRITE)));
                series.push((format!("{p} Read"), s(CPU)));
            }
            let mut c = Chart::new(
                "diskIO",
                "Disk I/O",
                "Throughput by filesystem",
                "rate",
                false,
            )
            .series(series);
            c.rows = sys
                .iter()
                .map(|r| {
                    let x = st(r);
                    let mut row = vec![
                        Some(rate(&x["dio"][1], &x["dw"])),
                        Some(rate(&x["dio"][0], &x["dr"])),
                    ];
                    for p in &efs {
                        let e = &x["efs"][p];
                        row.push(Some(rate(&e["wb"], &e["w"])));
                        row.push(Some(rate(&e["rb"], &e["r"])));
                    }
                    row
                })
                .collect();
            out.push(c.json(&times));
        }
        if on("network") {
            let mut c = Chart::new(
                "network",
                "Bandwidth",
                "Network traffic of public interfaces",
                "rate",
                false,
            )
            .series(vec![(s("Sent"), s(SENT)), (s("Received"), s(MEMORY))]);
            c.rows = sys
                .iter()
                .map(|r| {
                    let x = st(r);
                    vec![
                        Some(rate(&x["b"][0], &x["ns"])),
                        Some(rate(&x["b"][1], &x["nr"])),
                    ]
                })
                .collect();
            out.push(c.json(&times));
        }
        // GPUs, sorted by id and named "model (id)".
        let mut gpus: Vec<(String, String)> = Vec::new();
        for r in &sys {
            for (id, g) in r["stats"]["g"].as_object().into_iter().flatten() {
                if !gpus.iter().any(|(i, _)| i == id) {
                    gpus.push((
                        id.clone(),
                        format!("{} ({id})", g["n"].as_str().unwrap_or("")),
                    ));
                }
            }
        }
        gpus.sort_by(|a, b| a.0.cmp(&b.0));
        let has = |field: &str| {
            sys.iter().any(|r| {
                r["stats"]["g"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .any(|(_, g)| !g[field].is_null())
            })
        };
        let gpu_rows = |field: &str, scale: f64| -> Vec<Vec<Option<f64>>> {
            sys.iter()
                .map(|r| {
                    gpus.iter()
                        .map(|(id, _)| Some(f(&r["stats"]["g"][id][field]) * scale))
                        .collect()
                })
                .collect()
        };
        if !gpus.is_empty() {
            if on("gpuUsage") {
                let mut c = Chart::new(
                    "gpuUsage",
                    "GPU usage",
                    "Utilization by GPU",
                    "percent",
                    false,
                )
                .series(gpus.iter().map(|(_, n)| (n.clone(), s(CPU))).collect());
                c.rows = gpu_rows("u", 1.0);
                out.push(c.json(&times));
            }
            if on("gpuMemory") && has("mu") {
                let mut c = Chart::new(
                    "gpuMemory",
                    "GPU memory",
                    "VRAM used by GPU",
                    "bytes",
                    false,
                )
                .series(gpus.iter().map(|(_, n)| (n.clone(), s(MEMORY))).collect());
                c.rows = gpu_rows("mu", MIB);
                out.push(c.json(&times));
            }
            if on("gpuPower") && has("p") {
                // Series ordered by total power, highest first; the columns follow that order.
                let mut order: Vec<usize> = (0..gpus.len()).collect();
                let total = |i: usize| {
                    sys.iter()
                        .map(|r| f(&r["stats"]["g"][&gpus[i].0]["p"]))
                        .sum::<f64>()
                };
                order.sort_by(|a, b| total(*b).total_cmp(&total(*a)));
                let n = gpus.len();
                let series = order
                    .iter()
                    .enumerate()
                    .map(|(rank, i)| {
                        (
                            gpus[*i].1.clone(),
                            format!("hsl({} 65% 52%)", 226 + rank * 360 / n),
                        )
                    })
                    .collect();
                let mut c =
                    Chart::new("gpuPower", "GPU power", "Power draw by GPU", "watts", false)
                        .series(series);
                c.rows = sys
                    .iter()
                    .map(|r| {
                        order
                            .iter()
                            .map(|i| Some(f(&r["stats"]["g"][&gpus[*i].0]["p"])))
                            .collect()
                    })
                    .collect();
                out.push(c.json(&times));
            }
        }
    }

    // Docker containers: names in order of first appearance, series by total, largest first.
    let cont = chronological(container_stats);
    if cont.is_empty() {
        return out;
    }
    let ctimes: Vec<String> = cont
        .iter()
        .map(|r| r["created"].as_str().unwrap_or("").to_string())
        .collect();
    let mut names: Vec<String> = Vec::new();
    for r in &cont {
        for c in r["stats"].as_array().into_iter().flatten() {
            let n = c["n"].as_str().unwrap_or("").to_string();
            if !names.contains(&n) {
                names.push(n);
            }
        }
    }
    let docker: [(
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        fn(&Value) -> f64,
    ); 3] = [
        (
            "dockerCpu",
            "Docker CPU usage",
            "Average CPU utilization of containers",
            "percent",
            |c| f(&c["c"]),
        ),
        (
            "dockerMemory",
            "Docker memory usage",
            "Memory usage of docker containers",
            "bytes",
            |c| f(&c["m"]) * MIB,
        ),
        (
            "dockerNetwork",
            "Docker network I/O",
            "Network traffic of docker containers",
            "rate",
            |c| rate(&c["b"][0], &c["ns"]) + rate(&c["b"][1], &c["nr"]),
        ),
    ];
    for (key, title, subtitle, unit, extract) in docker {
        if !on(key) || names.is_empty() {
            continue;
        }
        let mut totals: Vec<(String, f64)> = names.iter().map(|n| (n.clone(), 0.0)).collect();
        for r in &cont {
            for c in r["stats"].as_array().into_iter().flatten() {
                if let Some(t) = totals.iter_mut().find(|(n, _)| c["n"] == n.as_str()) {
                    t.1 += extract(c);
                }
            }
        }
        totals.sort_by(|a, b| b.1.total_cmp(&a.1));
        let count = totals.len();
        let series: Vec<(String, String)> = totals
            .iter()
            .enumerate()
            .map(|(i, (n, _))| (n.clone(), container_color(i, count)))
            .collect();
        let rows = cont
            .iter()
            .map(|r| {
                let list = r["stats"].as_array().cloned().unwrap_or_default();
                totals
                    .iter()
                    .map(|(n, _)| list.iter().find(|c| c["n"] == n.as_str()).map(extract))
                    .collect()
            })
            .collect();
        let mut c = Chart::new(key, title, subtitle, unit, true).series(series);
        c.rows = rows;
        out.push(c.json(&ctimes));
    }
    out
}

// --- loading -----------------------------------------------------------------------------------

/// A system people can pick: `integrationId:systemId`.
fn choices(results: &Value) -> Vec<Value> {
    let list = results.as_array().cloned().unwrap_or_default();
    let several = list.len() > 1;
    list.iter()
        .flat_map(|r| {
            let (iid, iname) = (
                r["integration"]["id"].as_str().unwrap_or("").to_string(),
                r["integration"]["name"].as_str().unwrap_or("").to_string(),
            );
            r["data"].as_array().cloned().unwrap_or_default().into_iter().map(move |s| {
                let name = s["name"].as_str().unwrap_or("").to_string();
                json!({
                    "value": format!("{iid}:{}", s["id"].as_str().unwrap_or("")),
                    "label": if several { format!("{iname} · {name}") } else { name.clone() },
                    "integrationId": iid, "systemId": s["id"], "name": name, "status": s["status"],
                })
            })
        })
        .collect()
}

/// Homarr's `resolveBeszelSystemChoice`, also accepting a system's name.
fn resolve<'a>(choices: &'a [Value], stored: &str) -> Option<&'a Value> {
    let stored = stored.trim();
    if stored.is_empty() {
        return choices.first();
    }
    if let Some(c) = choices.iter().find(|c| c["value"] == stored) {
        return Some(c);
    }
    let by = |field: &str| {
        let m: Vec<&Value> = choices
            .iter()
            .filter(|c| {
                c[field]
                    .as_str()
                    .is_some_and(|v| v.eq_ignore_ascii_case(stored))
            })
            .collect();
        if m.len() == 1 { Some(m[0]) } else { None }
    };
    by("systemId").or_else(|| by("name"))
}

/// Charts for one system: `{ systems, selected, timePeriod, charts, results }`.
async fn load(
    c: &WidgetCtx,
    stored: &str,
    period: &str,
    vis: &Visibility,
) -> Result<Value, String> {
    let results = crate::widgets::to_value(systems(c).await)?;
    let choices = choices(&results);
    let errors: Vec<Value> = results
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| json!({ "integration": r["integration"], "error": r["error"] }))
        .collect();
    let period = if PERIODS.iter().any(|(p, _)| *p == period) {
        period
    } else {
        "1h"
    };
    let Some(selected) = resolve(&choices, stored).cloned() else {
        let note = if choices.is_empty() {
            "No systems found."
        } else {
            "That system wasn't found. Choose a different system."
        };
        return Ok(
            json!({ "systems": choices, "selected": null, "timePeriod": period, "charts": [], "note": note, "results": errors }),
        );
    };
    let iid = selected["integrationId"].as_str().unwrap_or("");
    let a = c
        .integrations
        .iter()
        .find(|a| a.id == iid)
        .ok_or("That integration isn't part of this widget.")?;
    let f = REGISTRY
        .extra
        .get(&("beszel", "systemStats"))
        .ok_or("Beszel stats aren't available.")?;
    let docker = ["dockerCpu", "dockerMemory", "dockerNetwork"]
        .iter()
        .any(|k| vis.get(k).copied().unwrap_or(false));
    let args =
        json!({ "systemId": selected["systemId"], "timePeriod": period, "includeDocker": docker });
    let key = format!(
        "{iid}:beszel:stats:{}:{period}:{docker}",
        selected["systemId"].as_str().unwrap_or("")
    );
    let stats: Value = integrations::cached(key, Duration::from_secs(4), f(a.ctx.clone(), args))
        .await
        .map_err(|e| e.to_string())?;
    let arr = |k: &str| stats[k].as_array().cloned().unwrap_or_default();
    let charts = build_charts(&arr("systemStats"), &arr("containerStats"), vis);
    Ok(
        json!({ "systems": choices, "selected": selected, "timePeriod": period, "charts": charts, "results": errors }),
    )
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let vis = visibility_from_options(&c.options);
    load(&c, c.opt_str("systemId"), c.opt_str("timePeriod"), &vis).await
}

/// Charts for a system someone picked in a widget: `{ system, timePeriod }`. Reading only, so
/// anyone who can see the widget may ask; the system must belong to an attached integration.
pub async fn chart_action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    let system = p["system"].as_str().ok_or("Say which system.")?;
    let period = p["timePeriod"].as_str().unwrap_or("1h");
    let vis = if c.options.get("showCpu").is_some() && c.options.get("showDiskIO").is_some() {
        visibility_from_options(&c.options)
    } else {
        all_visible()
    };
    load(&c, system, period, &vis).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Homarr's beszel formatTemp (via formatTemperatureFromCelsius): °F to one decimal, °C to
    /// two, no "-0.00 °C" for a reading that rounds to zero, and "—" for non-numbers.
    #[test]
    fn renderer_formats_temperatures_like_homarr() {
        let js = include_str!("../../../static/widgets/beszelsystemstats.js");
        assert!(js.contains("if (typeof c !== \"number\" || !Number.isFinite(c)) return \"—\";"));
        assert!(js.contains("const digits = f ? 1 : 2;"));
        assert!(js.contains("Number(text) === 0 ? (0).toFixed(digits) : text"));
    }

    fn sample() -> (Vec<Value>, Vec<Value>) {
        let sys = vec![
            json!({ "created": "2026-01-01 00:02:00.000Z", "stats": {
                "cpu": 20.0, "mu": 2.0, "mb": 1.0, "du": 10.0, "dio": [100.0, 200.0], "b": [5.0, 6.0],
                "efs": { "/mnt/data": { "du": 3.0, "r": 1.0, "w": 2.0 } },
                "g": { "0": { "n": "RTX", "u": 50.0, "mu": 512.0, "p": 80.0 } } } }),
            json!({ "created": "2026-01-01 00:01:00.000Z", "stats": {
                "cpu": 10.0, "mu": 1.0, "mb": 0.5, "du": 9.0, "dr": 1.0, "dw": 2.0, "ns": 1.0, "nr": 2.0 } }),
        ];
        let cont = vec![
            json!({ "created": "2026-01-01 00:01:00.000Z", "stats": [ { "n": "web", "c": 1.0, "m": 10.0 } ] }),
            json!({ "created": "2026-01-01 00:02:00.000Z", "stats": [ { "n": "web", "c": 2.0, "m": 10.0 }, { "n": "db", "c": 5.0, "m": 100.0, "b": [10.0, 20.0] } ] }),
        ];
        (sys, cont)
    }

    #[test]
    fn builds_charts_in_homarr_order() {
        let (sys, cont) = sample();
        let charts = build_charts(&sys, &cont, &all_visible());
        let keys: Vec<&str> = charts.iter().map(|c| c["key"].as_str().unwrap()).collect();
        assert_eq!(
            keys,
            [
                "cpu",
                "memory",
                "disk",
                "diskIO",
                "network",
                "gpuUsage",
                "gpuMemory",
                "gpuPower",
                "dockerCpu",
                "dockerMemory",
                "dockerNetwork"
            ]
        );
        // Oldest first.
        assert_eq!(charts[0]["values"], json!([[10.0], [20.0]]));
        assert_eq!(charts[1]["values"][1], json!([2.0 * GIB, 1.0 * GIB]));
        // Legacy MiB/s network on the old record, bytes on the new one.
        assert_eq!(charts[4]["values"], json!([[MIB, 2.0 * MIB], [5.0, 6.0]]));
        // Disk: root plus the extra filesystem (missing → 0).
        assert_eq!(charts[2]["series"].as_array().unwrap().len(), 2);
        assert_eq!(charts[2]["values"][0], json!([9.0 * GIB, 0.0]));
        // Disk I/O: write first, legacy MiB/s converted.
        assert_eq!(charts[3]["values"][0], json!([2.0 * MIB, MIB, 0.0, 0.0]));
        assert_eq!(
            charts[3]["values"][1],
            json!([200.0, 100.0, 2.0 * MIB, MIB])
        );
        assert_eq!(charts[5]["series"][0]["name"], "RTX (0)");
        assert_eq!(charts[6]["values"][1], json!([512.0 * MIB]));
        // Docker: db has the larger total, so comes first; web's absence isn't zero.
        assert_eq!(charts[8]["series"][0]["name"], "db");
        assert_eq!(charts[8]["values"], json!([[null, 1.0], [5.0, 2.0]]));
        assert_eq!(charts[10]["values"][1], json!([30.0, 0.0]));
    }

    #[test]
    fn respects_visibility_and_missing_data() {
        let (sys, _) = sample();
        let mut vis = all_visible();
        vis.insert("cpu", false);
        let charts = build_charts(&sys, &[], &vis);
        assert!(
            charts
                .iter()
                .all(|c| c["key"] != "cpu" && !c["key"].as_str().unwrap().starts_with("docker"))
        );
        assert!(build_charts(&[], &[], &all_visible()).is_empty());
    }

    #[test]
    fn resolves_systems() {
        let results = json!([{ "integration": { "id": "i1", "name": "Home" }, "data": [
            { "id": "a", "name": "web", "status": "up" }, { "id": "b", "name": "db", "status": "up" } ] }]);
        let c = choices(&results);
        assert_eq!(c[0]["label"], "web");
        assert_eq!(resolve(&c, "").unwrap()["systemId"], "a");
        assert_eq!(resolve(&c, "i1:b").unwrap()["name"], "db");
        assert_eq!(resolve(&c, "b").unwrap()["name"], "db");
        assert_eq!(resolve(&c, "DB").unwrap()["systemId"], "b");
        assert!(resolve(&c, "nope").is_none());
    }
}
