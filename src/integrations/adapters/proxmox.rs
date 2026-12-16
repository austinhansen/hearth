//! Proxmox VE: cluster nodes, VMs, containers and storage for the health monitoring widget.
//! Ported from Homarr's proxmox/proxmox-integration.ts.
//!
//! Authenticates with an API token: `PVEAPIToken=<user>@<realm>!<tokenId>=<secret>`.

use serde_json::{Value, json};

use super::util::{expect_array, opt_text, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("proxmox", AdapterAuth::Dynamic(http_auth));
    r.test.insert("proxmox", |c| Box::pin(test(c)));
    r.health_cluster.insert("proxmox", |c| Box::pin(cluster(c)));
    r.stats.insert("proxmox", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    Ok(cluster_stats(&cluster(c).await?))
}

/// Homarr's Proxmox stats metrics: how many nodes, VMs and LXCs the cluster has.
fn cluster_stats(cluster: &Value) -> Vec<Stat> {
    let count = |k: &str| Some(cluster[k].as_array().map_or(0, Vec::len) as f64);
    vec![
        metric("nodes", "Nodes", "count", count("nodes")),
        metric("vms", "Virtual machines", "count", count("vms")),
        metric("lxcs", "Containers", "count", count("lxcs")),
    ]
}

async fn get(c: &Ctx, path: &str) -> R<Value> {
    let token = format!(
        "PVEAPIToken={}@{}!{}={}",
        c.secret("username")?,
        c.secret("realm")?,
        c.secret("tokenId")?,
        c.secret("apiKey")?
    );
    let v: Value = c
        .json(
            c.get(&format!("/api2/json{path}"))
                .header("Authorization", token),
        )
        .await?;
    Ok(v["data"].clone())
}

async fn test(c: Ctx) -> R<()> {
    get(&c, "/nodes").await.map(|_| ())
}

async fn cluster(c: Ctx) -> R<Value> {
    let resources = expect_array(get(&c, "/cluster/resources").await?, "resources")?;
    Ok(map_cluster(&resources))
}

/// Homarr's ClusterHealthMonitoring: `{ nodes, lxcs, vms, storages }`.
fn map_cluster(resources: &[Value]) -> Value {
    let (mut nodes, mut lxcs, mut vms, mut storages) = (vec![], vec![], vec![], vec![]);
    for r in resources {
        match r["type"].as_str() {
            Some("node") => nodes.push(node(r)),
            Some("lxc") => lxcs.push(vm(r)),
            Some("qemu") => vms.push(vm(r)),
            Some("storage") => storages.push(storage(r)),
            _ => {}
        }
    }
    json!({ "nodes": nodes, "lxcs": lxcs, "vms": vms, "storages": storages })
}

/// A reading Proxmox may leave out, as null rather than 0.
fn opt_num(v: &Value) -> Value {
    if v.is_number() {
        v.clone()
    } else {
        Value::Null
    }
}

fn compute(r: &Value) -> Value {
    let status = r["status"].as_str().unwrap_or("unknown");
    json!({
        "type": text(&r["type"]),
        "id": text(&r["id"]),
        "cpu": { "utilization": opt_num(&r["cpu"]), "cores": opt_num(&r["maxcpu"]) },
        "memory": { "used": opt_num(&r["mem"]), "total": opt_num(&r["maxmem"]) },
        "storage": {
            "used": opt_num(&r["disk"]),
            "total": opt_num(&r["maxdisk"]),
            "read": opt_num(&r["diskread"]),
            "write": opt_num(&r["diskwrite"]),
        },
        "network": { "in": opt_num(&r["netin"]), "out": opt_num(&r["netout"]) },
        "haState": r["hastate"].as_str(),
        "isRunning": status == "running" || status == "online",
        "name": name(r, "name"),
        "node": text(&r["node"]),
        "status": status,
        "uptime": opt_num(&r["uptime"]),
    })
}

/// The resource's name, or its id when Proxmox doesn't send one.
fn name(r: &Value, key: &str) -> String {
    opt_text(&r[key]).unwrap_or_else(|| text(&r["id"]))
}

fn node(r: &Value) -> Value {
    let mut v = compute(r);
    v["name"] = json!(name(r, "node"));
    v
}

fn vm(r: &Value) -> Value {
    let mut v = compute(r);
    v["vmId"] = opt_num(&r["vmid"]);
    v
}

fn storage(r: &Value) -> Value {
    json!({
        "id": text(&r["id"]),
        "type": "storage",
        "name": name(r, "storage"),
        "node": text(&r["node"]),
        "isRunning": r["status"] == "available",
        "status": r["status"].as_str().unwrap_or("unknown"),
        "storagePlugin": opt_text(&r["plugintype"]),
        "total": opt_num(&r["maxdisk"]),
        "used": opt_num(&r["disk"]),
        "isShared": r["shared"].as_i64().map(|s| s == 1),
    })
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move {
        let token = format!(
            "PVEAPIToken={}@{}!{}={}",
            c.secret("username")?,
            c.secret("realm")?,
            c.secret("tokenId")?,
            c.secret("apiKey")?
        );
        Ok(req.header("Authorization", token))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_nodes_vms_and_containers() {
        let c = map_cluster(&[
            json!({ "type": "node", "id": "node/a", "node": "a" }),
            json!({ "type": "qemu", "id": "qemu/100" }),
            json!({ "type": "qemu", "id": "qemu/101" }),
            json!({ "type": "lxc", "id": "lxc/200" }),
        ]);
        let s = cluster_stats(&c);
        let got: Vec<(&str, &str, Option<f64>)> = s
            .iter()
            .map(|m| {
                (
                    m.key.as_str(),
                    m.label.as_str(),
                    m.raw.as_ref().and_then(Value::as_f64),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("nodes", "Nodes", Some(1.0)),
                ("vms", "Virtual machines", Some(2.0)),
                ("lxcs", "Containers", Some(1.0)),
            ]
        );
    }

    #[test]
    fn maps_cluster_resources() {
        let resources = json!([
            { "id": "node/pve", "type": "node", "node": "pve", "status": "online", "cpu": 0.12, "maxcpu": 8,
              "mem": 4_000_000_000u64, "maxmem": 16_000_000_000u64, "disk": 10, "maxdisk": 100, "uptime": 3600 },
            { "id": "qemu/100", "type": "qemu", "vmid": 100, "name": "web", "node": "pve", "status": "running",
              "cpu": 0.5, "maxcpu": 2, "mem": 1, "maxmem": 2, "netin": 5, "netout": 6, "diskread": 7, "diskwrite": 8, "hastate": "started" },
            { "id": "lxc/101", "type": "lxc", "vmid": 101, "name": "dns", "node": "pve", "status": "stopped" },
            { "id": "storage/pve/local", "type": "storage", "storage": "local", "node": "pve", "status": "available",
              "plugintype": "dir", "disk": 50, "maxdisk": 200, "shared": 0 },
            { "id": "pool/x", "type": "pool" }
        ]);
        let v = map_cluster(resources.as_array().unwrap());
        assert_eq!(v["nodes"][0]["name"], "pve");
        assert_eq!(v["nodes"][0]["isRunning"], true);
        assert_eq!(v["nodes"][0]["storage"]["read"], Value::Null);
        assert_eq!(v["vms"][0]["vmId"], 100);
        assert_eq!(v["vms"][0]["network"]["out"], 6);
        assert_eq!(v["vms"][0]["haState"], "started");
        assert_eq!(v["lxcs"][0]["isRunning"], false);
        assert_eq!(v["lxcs"][0]["haState"], Value::Null);
        assert_eq!(v["storages"][0]["name"], "local");
        assert_eq!(v["storages"][0]["isRunning"], true);
        assert_eq!(v["storages"][0]["isShared"], false);
        assert_eq!(v["storages"][0]["storagePlugin"], "dir");
        // Readings the stopped container doesn't report are unavailable, not 0.
        let lxc = &v["lxcs"][0];
        for path in [
            "/cpu/utilization",
            "/cpu/cores",
            "/memory/used",
            "/memory/total",
            "/storage/used",
            "/uptime",
        ] {
            assert_eq!(lxc.pointer(path), Some(&Value::Null), "{path}");
        }
        assert_eq!(v["nodes"][0]["uptime"], 3600);
    }

    #[test]
    fn names_and_statuses_fall_back() {
        let v = map_cluster(&[
            json!({ "type": "qemu", "id": "qemu/102" }),
            json!({ "type": "storage", "id": "storage/pve/nfs" }),
        ]);
        assert_eq!(v["vms"][0]["name"], "qemu/102");
        assert_eq!(v["vms"][0]["status"], "unknown");
        assert_eq!(v["vms"][0]["isRunning"], false);
        assert_eq!(v["vms"][0]["vmId"], Value::Null);
        let s = &v["storages"][0];
        assert_eq!(s["name"], "storage/pve/nfs");
        assert_eq!(
            (&s["storagePlugin"], &s["isShared"]),
            (&Value::Null, &Value::Null)
        );
        assert_eq!((&s["total"], &s["used"]), (&Value::Null, &Value::Null));
    }
}
