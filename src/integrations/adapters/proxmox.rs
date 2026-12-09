//! Proxmox VE: cluster nodes, VMs, containers and storage for the health monitoring widget.
//! Ported from Homarr's proxmox/proxmox-integration.ts.
//!
//! Authenticates with an API token: `PVEAPIToken=<user>@<realm>!<tokenId>=<secret>`.

use serde_json::{Value, json};

use super::util::{expect_array, num, text};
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

fn opt_num(v: &Value) -> Value {
    if v.is_number() {
        v.clone()
    } else {
        Value::Null
    }
}

fn compute(r: &Value) -> Value {
    let kind = text(&r["type"]);
    let status = match r["status"].as_str() {
        Some(s) => s.to_string(),
        None if kind == "node" => "offline".into(),
        None => "stopped".into(),
    };
    json!({
        "type": kind,
        "id": text(&r["id"]),
        "cpu": { "utilization": num(&r["cpu"]), "cores": num(&r["maxcpu"]) },
        "memory": { "used": num(&r["mem"]), "total": num(&r["maxmem"]) },
        "storage": {
            "used": num(&r["disk"]),
            "total": num(&r["maxdisk"]),
            "read": opt_num(&r["diskread"]),
            "write": opt_num(&r["diskwrite"]),
        },
        "network": { "in": opt_num(&r["netin"]), "out": opt_num(&r["netout"]) },
        "haState": r["hastate"].as_str(),
        "isRunning": status == "running" || status == "online",
        "name": text(&r["name"]),
        "node": text(&r["node"]),
        "status": status,
        "uptime": num(&r["uptime"]),
    })
}

fn node(r: &Value) -> Value {
    let mut v = compute(r);
    v["name"] = json!(text(&r["node"]));
    v
}

fn vm(r: &Value) -> Value {
    let mut v = compute(r);
    v["vmId"] = json!(num(&r["vmid"]));
    v
}

fn storage(r: &Value) -> Value {
    json!({
        "id": text(&r["id"]),
        "type": "storage",
        "name": text(&r["storage"]),
        "node": text(&r["node"]),
        "isRunning": r["status"] == "available",
        "status": r["status"].as_str().unwrap_or("offline"),
        "storagePlugin": text(&r["storage"]),
        "total": num(&r["maxdisk"]),
        "used": num(&r["disk"]),
        "isShared": r["shared"] == 1,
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
              "disk": 50, "maxdisk": 200, "shared": 0 },
            { "id": "pool/x", "type": "pool" }
        ]);
        let v = map_cluster(resources.as_array().unwrap());
        assert_eq!(v["nodes"][0]["name"], "pve");
        assert_eq!(v["nodes"][0]["isRunning"], true);
        assert_eq!(v["nodes"][0]["storage"]["read"], Value::Null);
        assert_eq!(v["vms"][0]["vmId"], 100.0);
        assert_eq!(v["vms"][0]["network"]["out"], 6);
        assert_eq!(v["vms"][0]["haState"], "started");
        assert_eq!(v["lxcs"][0]["isRunning"], false);
        assert_eq!(v["lxcs"][0]["haState"], Value::Null);
        assert_eq!(v["storages"][0]["name"], "local");
        assert_eq!(v["storages"][0]["isRunning"], true);
        assert_eq!(v["storages"][0]["isShared"], false);
    }
}
