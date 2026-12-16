//! A Proxmox cluster as the Health monitoring widget shows it: each resource's CPU, memory
//! and storage use in percent, the cluster's capacity, and how many resources of each
//! section are running. Ported from Homarr's health-monitoring/cluster/resource-data.ts and
//! cluster-health.tsx (`useClusterHealth`). Not a widget.

use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    Cpu,
    Memory,
    Storage,
}

/// The four sections, with the key the adapter files them under.
pub const SECTIONS: [(&str, &str); 4] = [
    ("node", "nodes"),
    ("qemu", "vms"),
    ("lxc", "lxcs"),
    ("storage", "storages"),
];

fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}

fn running(r: &Value) -> bool {
    r["isRunning"].as_bool() == Some(true)
}

/// Homarr's `resourceCapacity`: used and total of a metric, or `None` when either isn't
/// known. A stopped guest or node has no CPU or memory use (its storage still counts).
pub fn capacity(r: &Value, metric: Metric) -> Option<(f64, f64)> {
    if !running(r) && metric != Metric::Storage {
        return None;
    }
    let storage = r["type"] == "storage";
    let (used, total) = match metric {
        Metric::Cpu if !storage => {
            let cores = num(&r["cpu"]["cores"])?;
            (cores * num(&r["cpu"]["utilization"])?, cores)
        }
        Metric::Memory if !storage => (num(&r["memory"]["used"])?, num(&r["memory"]["total"])?),
        Metric::Storage if storage => (num(&r["used"])?, num(&r["total"])?),
        Metric::Storage => (num(&r["storage"]["used"])?, num(&r["storage"]["total"])?),
        _ => return None,
    };
    (used >= 0.0 && total > 0.0).then_some((used, total))
}

/// Homarr's `resourcePercentage`.
pub fn percent(r: &Value, metric: Metric) -> Option<f64> {
    if metric == Metric::Cpu {
        if !running(r) || r["type"] == "storage" {
            return None;
        }
        return num(&r["cpu"]["utilization"])
            .filter(|u| *u >= 0.0)
            .map(|u| u * 100.0);
    }
    capacity(r, metric).map(|(used, total)| used / total * 100.0)
}

/// Homarr's `clusterCapacity`: the sum over running nodes, or `None` if any of them didn't
/// report it, rather than a partial sum passed off as the whole cluster's.
pub fn cluster_capacity(nodes: &[Value], metric: Metric) -> Option<(f64, f64)> {
    let (mut used, mut total) = (0.0, 0.0);
    for n in nodes.iter().filter(|n| running(n)) {
        let (u, t) = capacity(n, metric)?;
        used += u;
        total += t;
    }
    (total > 0.0).then_some((used, total))
}

/// The cluster as the widget shows it. `sections` are the visible ones, in order;
/// `any_active` is the "any active" indicator requirement.
pub fn view(data: &Value, sections: &[String], any_active: bool) -> Value {
    let list = |key: &str| data[key].as_array().cloned().unwrap_or_default();
    let mut out = serde_json::Map::new();
    for (_, key) in SECTIONS {
        let rows: Vec<Value> = list(key)
            .into_iter()
            .map(|mut r| {
                r["percent"] = json!({
                    "cpu": percent(&r, Metric::Cpu),
                    "memory": percent(&r, Metric::Memory),
                    "storage": percent(&r, Metric::Storage),
                });
                r
            })
            .collect();
        out.insert(key.into(), Value::Array(rows));
    }
    let nodes = list("nodes");
    let pair =
        |c: Option<(f64, f64)>| c.map(|(used, total)| json!({ "used": used, "total": total }));
    let longest_uptime = nodes
        .iter()
        .filter(|n| running(n))
        .filter_map(|n| num(&n["uptime"]))
        .filter(|u| *u >= 0.0)
        .reduce(f64::max);
    let mut summaries: Vec<Value> = Vec::new();
    for s in sections {
        let Some((key, list_key)) = SECTIONS.iter().find(|(k, _)| k == s) else {
            continue;
        };
        if summaries.iter().any(|x| x["key"] == *key) {
            continue;
        }
        let rows = list(list_key);
        let active = rows.iter().filter(|r| running(r)).count();
        let state = if rows.is_empty() {
            "unknown"
        } else if active == rows.len() || (any_active && active > 0) {
            "healthy"
        } else {
            "attention"
        };
        summaries
            .push(json!({ "key": key, "active": active, "total": rows.len(), "state": state }));
    }
    let attention = summaries.iter().any(|s| s["state"] == "attention");
    out.insert(
        "capacity".into(),
        json!({
            "cpu": pair(cluster_capacity(&nodes, Metric::Cpu)),
            "memory": pair(cluster_capacity(&nodes, Metric::Memory)),
        }),
    );
    out.insert(
        "nodesActive".into(),
        json!(nodes.iter().filter(|n| running(n)).count()),
    );
    out.insert("longestUptime".into(), json!(longest_uptime));
    out.insert("sections".into(), Value::Array(summaries));
    out.insert("attention".into(), json!(attention));
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, running: bool, cpu: Value, cores: Value, mem: (Value, Value)) -> Value {
        json!({
            "type": "node", "id": format!("node/{name}"), "name": name, "node": name,
            "isRunning": running, "status": if running { "online" } else { "offline" },
            "cpu": { "utilization": cpu, "cores": cores },
            "memory": { "used": mem.0, "total": mem.1 },
            "storage": { "used": 50, "total": 200 },
            "uptime": if running { json!(3600) } else { Value::Null },
        })
    }

    #[test]
    fn resource_percentages() {
        let n = node("a", true, json!(0.25), json!(8), (json!(2), json!(8)));
        assert_eq!(percent(&n, Metric::Cpu), Some(25.0));
        assert_eq!(percent(&n, Metric::Memory), Some(25.0));
        assert_eq!(percent(&n, Metric::Storage), Some(25.0));
        // A stopped resource has no CPU or memory use, but its storage still counts.
        let off = node("b", false, json!(0.5), json!(8), (json!(2), json!(8)));
        assert_eq!(percent(&off, Metric::Cpu), None);
        assert_eq!(percent(&off, Metric::Memory), None);
        assert_eq!(percent(&off, Metric::Storage), Some(25.0));
        // Missing readings stay unknown, never zero.
        let blank = node("c", true, Value::Null, Value::Null, (Value::Null, json!(8)));
        assert_eq!(percent(&blank, Metric::Cpu), None);
        assert_eq!(percent(&blank, Metric::Memory), None);
        let st = json!({ "type": "storage", "isRunning": true, "used": 30, "total": 0 });
        assert_eq!(percent(&st, Metric::Storage), None);
        assert_eq!(percent(&st, Metric::Cpu), None);
    }

    #[test]
    fn cluster_capacity_is_never_a_partial_sum() {
        let a = node("a", true, json!(0.5), json!(4), (json!(1), json!(4)));
        let b = node("b", true, json!(0.25), json!(4), (json!(3), json!(4)));
        let off = node(
            "c",
            false,
            Value::Null,
            Value::Null,
            (Value::Null, Value::Null),
        );
        assert_eq!(
            cluster_capacity(&[a.clone(), b.clone(), off.clone()], Metric::Cpu),
            Some((3.0, 8.0))
        );
        assert_eq!(
            cluster_capacity(&[a.clone(), b, off], Metric::Memory),
            Some((4.0, 8.0))
        );
        let blank = node("d", true, Value::Null, json!(4), (json!(1), json!(4)));
        assert_eq!(cluster_capacity(&[a, blank], Metric::Cpu), None);
        assert_eq!(cluster_capacity(&[], Metric::Cpu), None);
    }

    #[test]
    fn view_summarises_sections() {
        let data = json!({
            "nodes": [
                node("a", true, json!(0.5), json!(4), (json!(1), json!(4))),
                node("b", false, Value::Null, Value::Null, (Value::Null, Value::Null)),
            ],
            "vms": [{ "type": "qemu", "isRunning": true }, { "type": "qemu", "isRunning": false }],
            "lxcs": [],
            "storages": [{ "type": "storage", "isRunning": true, "used": 1, "total": 4 }],
        });
        let sections: Vec<String> = ["node", "qemu", "lxc", "storage", "node", "bogus"]
            .map(String::from)
            .to_vec();
        let v = view(&data, &sections, false);
        let states: Vec<_> = v["sections"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| {
                (
                    s["key"].as_str().unwrap(),
                    s["active"].as_u64().unwrap(),
                    s["state"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            states,
            [
                ("node", 1, "attention"),
                ("qemu", 1, "attention"),
                ("lxc", 0, "unknown"),
                ("storage", 1, "healthy")
            ]
        );
        assert_eq!(v["attention"], true);
        assert_eq!(v["nodesActive"], 1);
        assert_eq!(v["longestUptime"], 3600.0);
        assert_eq!(v["capacity"]["cpu"], json!({ "used": 2.0, "total": 4.0 }));
        assert_eq!(v["storages"][0]["percent"]["storage"], 25.0);
        assert_eq!(v["nodes"][1]["percent"]["cpu"], Value::Null);
        // "Any active" is satisfied by one running resource.
        let v = view(&data, &sections, true);
        assert_eq!(v["attention"], false);
    }
}
