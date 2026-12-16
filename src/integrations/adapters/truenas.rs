//! TrueNAS: system health over the middleware's websocket API.
//! Ported from Homarr's truenas/ (api, client, integration).
//!
//! TrueNAS 24.10+ speaks JSON-RPC 2.0 at `/api/current`; older releases speak a DDP-style
//! protocol at `/websocket` that needs a `connect` handshake first. The REST API is
//! deprecated, so like Homarr this opens a websocket: the HTTP/1.1 upgrade goes through
//! reqwest (so TLS and timeouts behave like every other integration) and the frames are
//! read and written here. One authenticated connection is kept per integration and
//! reopened when the server drops it.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::util::text;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("truenas", |c| Box::pin(test(c)));
    r.health_system
        .insert("truenas", |c| Box::pin(system_info(c)));
    r.stats.insert("truenas", |c| {
        Box::pin(async move { Ok(super::util::system_stats(&system_info(c).await?)) })
    });
}

const TIMEOUT: Duration = Duration::from_secs(5);
#[cfg_attr(not(test), allow(dead_code))]
const NETWORK_MULTIPLIER: f64 = 1000.0 / 8.0;
const MEBIBYTE: f64 = 1024.0 * 1024.0;
/// Let Netdata finish its collection interval before asking for the latest sample.
const REPORTING_DELAY_SECONDS: i64 = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Api {
    JsonRpc,
    Legacy,
}

impl Api {
    fn path(self) -> &'static str {
        match self {
            Api::JsonRpc => "/api/current",
            Api::Legacy => "/websocket",
        }
    }

    fn request(self, id: &str, method: &str, params: &Value) -> Value {
        match self {
            Api::JsonRpc => {
                json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
            }
            Api::Legacy => json!({ "id": id, "msg": "method", "method": method, "params": params }),
        }
    }

    /// The result (or error) when `m` answers request `id`.
    fn answer(self, m: &Value, id: &str) -> Option<Result<Value, Value>> {
        if m["id"] != id {
            return None;
        }
        let ok = match self {
            Api::JsonRpc => m["jsonrpc"] == "2.0",
            Api::Legacy => m["msg"] == "result",
        };
        if !ok {
            return None;
        }
        Some(if m["error"].is_null() {
            Ok(m["result"].clone())
        } else {
            Err(m["error"].clone())
        })
    }
}

// --- websocket ---------------------------------------------------------------------------

struct Socket {
    io: reqwest::Upgraded,
    api: Api,
    next_id: u64,
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(A[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A masked client frame (RFC 6455 §5.2).
fn frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut out = vec![0x80 | opcode];
    let len = payload.len();
    if len < 126 {
        out.push(0x80 | len as u8);
    } else if len <= u16::MAX as usize {
        out.push(0x80 | 126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(0x80 | 127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(&mask);
    out.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    out
}

fn io_err(e: std::io::Error) -> Error {
    Error::Other(format!("The connection to TrueNAS failed ({e})."))
}

impl Socket {
    /// Open a websocket to `api`'s path. `Ok(None)` when the server doesn't offer it.
    async fn open(c: &Ctx, api: Api) -> R<Option<Socket>> {
        let mut key = [0u8; 16];
        getrandom::fill(&mut key).map_err(|e| Error::Other(e.to_string()))?;
        let res = c
            .get(api.path())
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header("Sec-WebSocket-Key", base64(&key))
            .timeout(TIMEOUT)
            .send()
            .await?;
        match res.status().as_u16() {
            101 => {}
            401 | 403 => return Err(Error::Unauthorized),
            _ => return Ok(None),
        }
        let io = res.upgrade().await?;
        let mut s = Socket {
            io,
            api,
            next_id: 0,
        };
        if api == Api::Legacy {
            s.send(&json!({ "msg": "connect", "version": "1", "support": ["1"] }))
                .await?;
            loop {
                let m = s.recv().await?;
                if m["msg"] == "connected" {
                    break;
                }
                if m["msg"] == "failed" {
                    return Err(Error::Other("TrueNAS refused to open a session.".into()));
                }
            }
        }
        Ok(Some(s))
    }

    async fn connect(c: &Ctx) -> R<Socket> {
        let cached = APIS.lock().unwrap().get(&c.integ.id).copied();
        if let Some(api) = cached
            && let Some(s) = Socket::open(c, api).await?
        {
            return Ok(s);
        }
        // Connection, TLS and timeout errors propagate; only a missing endpoint falls back.
        for api in [Api::JsonRpc, Api::Legacy] {
            if let Some(s) = Socket::open(c, api).await? {
                APIS.lock().unwrap().insert(c.integ.id.clone(), api);
                return Ok(s);
            }
        }
        Err(Error::NotFound)
    }

    async fn send(&mut self, v: &Value) -> R<()> {
        self.send_frame(0x1, v.to_string().as_bytes()).await
    }

    async fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> R<()> {
        let mut mask = [0u8; 4];
        getrandom::fill(&mut mask).map_err(|e| Error::Other(e.to_string()))?;
        self.io
            .write_all(&frame(opcode, payload, mask))
            .await
            .map_err(io_err)?;
        self.io.flush().await.map_err(io_err)
    }

    /// The next JSON message, answering pings along the way.
    async fn recv(&mut self) -> R<Value> {
        let mut message = Vec::new();
        loop {
            let mut head = [0u8; 2];
            self.io.read_exact(&mut head).await.map_err(io_err)?;
            let (fin, opcode, masked) = (head[0] & 0x80 != 0, head[0] & 0x0f, head[1] & 0x80 != 0);
            let mut len = u64::from(head[1] & 0x7f);
            if len == 126 {
                len = u64::from(self.io.read_u16().await.map_err(io_err)?);
            } else if len == 127 {
                len = self.io.read_u64().await.map_err(io_err)?;
            }
            if len > 64 * 1024 * 1024 {
                return Err(Error::Parse("websocket message too large".into()));
            }
            let mut mask = [0u8; 4];
            if masked {
                self.io.read_exact(&mut mask).await.map_err(io_err)?;
            }
            let mut payload = vec![0u8; len as usize];
            self.io.read_exact(&mut payload).await.map_err(io_err)?;
            if masked {
                payload
                    .iter_mut()
                    .enumerate()
                    .for_each(|(i, b)| *b ^= mask[i % 4]);
            }
            match opcode {
                0x8 => return Err(Error::Other("TrueNAS closed the connection.".into())),
                0x9 => self.send_frame(0xA, &payload).await?,
                0xA => {}
                _ => {
                    message.extend_from_slice(&payload);
                    if fin {
                        if let Ok(v) = serde_json::from_slice::<Value>(&message) {
                            return Ok(v);
                        }
                        message.clear();
                    }
                }
            }
        }
    }

    async fn call(&mut self, method: &str, params: Value) -> R<Value> {
        self.next_id += 1;
        let id = format!("hearth-{}", self.next_id);
        let api = self.api;
        self.send(&api.request(&id, method, &params)).await?;
        let wait = async {
            loop {
                let m = self.recv().await?;
                if let Some(answer) = api.answer(&m, &id) {
                    return answer.map_err(|e| {
                        let msg = e["message"]
                            .as_str()
                            .or(e["reason"].as_str())
                            .unwrap_or("unknown error");
                        let short: String = msg.chars().take(200).collect();
                        Error::Other(format!("TrueNAS couldn't run {method}: {short}"))
                    });
                }
            }
        };
        tokio::time::timeout(TIMEOUT, wait)
            .await
            .map_err(|_| Error::Timeout)?
    }

    async fn authenticate(&mut self, c: &Ctx) -> R<()> {
        let ok = if c.has_secret("apiKey") {
            self.call("auth.login_with_api_key", json!([c.secret("apiKey")?]))
                .await?
        } else {
            self.call(
                "auth.login",
                json!([c.secret("username")?, c.secret("password")?]),
            )
            .await?
        };
        if ok == true {
            Ok(())
        } else {
            Err(Error::Unauthorized)
        }
    }
}

type Shared = Arc<tokio::sync::Mutex<Option<Socket>>>;

/// Open connections and the API each server speaks, by integration id.
static SOCKETS: LazyLock<Mutex<HashMap<String, Shared>>> = LazyLock::new(Default::default);
static APIS: LazyLock<Mutex<HashMap<String, Api>>> = LazyLock::new(Default::default);

/// Run a method on the integration's connection, opening (and authenticating) one if needed.
/// A request that fails on a reused connection is retried once on a fresh one.
async fn request(c: &Ctx, method: &str, params: Value) -> R<Value> {
    let shared = SOCKETS
        .lock()
        .unwrap()
        .entry(c.integ.id.clone())
        .or_default()
        .clone();
    let mut guard = shared.lock().await;
    if let Some(s) = guard.as_mut() {
        match s.call(method, params.clone()).await {
            Err(Error::Other(m)) if m.starts_with("TrueNAS couldn't run") => {
                return Err(Error::Other(m));
            }
            Err(_) => *guard = None,
            ok => return ok,
        }
    }
    let mut s = Socket::connect(c).await?;
    s.authenticate(c).await?;
    let out = s.call(method, params).await;
    *guard = Some(s);
    out
}

async fn test(c: Ctx) -> R<()> {
    // Credentials may have changed: drop any connection and detect the API again.
    SOCKETS.lock().unwrap().remove(&c.integ.id);
    APIS.lock().unwrap().remove(&c.integ.id);
    let mut s = Socket::connect(&c).await?;
    s.authenticate(&c).await
}

async fn system_info(c: Ctx) -> R<SystemHealthMonitoring> {
    let now = chrono::Utc::now().timestamp();
    let range = |aggregate: bool| {
        let mut o = json!({ "start": now - 300, "end": now - REPORTING_DELAY_SECONDS });
        if aggregate {
            o["aggregate"] = json!(true);
        }
        o
    };
    let info = request(&c, "system.info", json!([])).await?;
    let reporting = request(
        &c,
        "reporting.get_data",
        json!([[{ "name": "cpu" }, { "name": "memory" }, { "name": "cputemp" }], range(true)]),
    )
    .await?;
    let pools = pools(&c).await?;
    let interfaces = request(&c, "interface.query", json!([[], {}])).await?;
    let graphs: Vec<Value> = interfaces
        .as_array()
        .ok_or_else(|| Error::Parse("network interfaces".into()))?
        .iter()
        .map(|i| json!({ "name": "interface", "identifier": i["id"] }))
        .collect();
    let netdata = request(
        &c,
        "reporting.netdata_get_data",
        json!([graphs, range(false)]),
    )
    .await?;
    map_system(&info, &reporting, &pools, &netdata)
}

#[derive(Debug, PartialEq)]
struct Pool {
    name: String,
    status: String,
    healthy: Option<bool>,
    /// Used and available space; None for offline or exported pools, which have no sizes.
    space: Option<(f64, f64)>,
}

/// Every pool, with the usable space of each active root dataset when TrueNAS reports it
/// (it accounts for parity and limits, like `zfs list`), else the physical pool space.
/// Offline pools still give a health verdict.
async fn pools(c: &Ctx) -> R<Vec<Pool>> {
    let v = request(
        c,
        "pool.query",
        json!([[], { "extra": { "is_upgraded": true } }]),
    )
    .await?;
    let all = all_pools(&v)?;
    let names: Vec<&str> = all
        .iter()
        .filter(|p| p.space.is_some())
        .map(|p| p.name.as_str())
        .collect();
    if names.is_empty() {
        return Ok(all);
    }
    let datasets = request(
        c,
        "pool.dataset.query",
        json!([[["id", "in", names]], { "extra": { "properties": ["used", "available"] } }]),
    )
    .await
    .unwrap_or(Value::Null);
    Ok(with_usable_space(all, &datasets))
}

fn all_pools(v: &Value) -> R<Vec<Pool>> {
    Ok(v.as_array()
        .ok_or_else(|| Error::Parse("pools".into()))?
        .iter()
        .map(|p| {
            // Offline or exported pools have no sizes.
            let space = p["size"]
                .as_f64()
                .and(p["allocated"].as_f64().zip(p["free"].as_f64()));
            Pool {
                name: text(&p["name"]),
                status: text(&p["status"]),
                healthy: p["healthy"].as_bool(),
                space,
            }
        })
        .collect())
}

fn with_usable_space(pools: Vec<Pool>, datasets: &Value) -> Vec<Pool> {
    let space: HashMap<&str, (f64, f64)> = datasets
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            Some((
                d["id"].as_str()?,
                (
                    d["used"]["parsed"].as_f64()?,
                    d["available"]["parsed"].as_f64()?,
                ),
            ))
        })
        .collect();
    pools
        .into_iter()
        .map(|mut p| {
            if p.space.is_some()
                && let Some(usable) = space.get(p.name.as_str())
            {
                p.space = Some(*usable);
            }
            p
        })
        .collect()
}

/// The latest sample of a reporting graph, by column (without `time`). The CPU temperature
/// graph is optional: without it, or for a column without a value, there's no reading.
fn latest(reporting: &Value, identifier: &str) -> R<HashMap<String, f64>> {
    let optional = identifier == "cputemp";
    let missing = || {
        Error::Parse(format!(
            "TrueNAS returned no \"{identifier}\" reporting data"
        ))
    };
    let item = reporting
        .as_array()
        .and_then(|a| a.iter().find(|r| r["identifier"] == identifier));
    let row = item.and_then(|item| {
        item["data"]
            .as_array()
            .and_then(|d| d.last())
            .and_then(Value::as_array)
            .filter(|r| !r.is_empty())
    });
    let (Some(item), Some(row)) = (item, row) else {
        return if optional {
            Ok(HashMap::new())
        } else {
            Err(missing())
        };
    };
    let legend: Vec<&str> = item["legend"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut out = HashMap::new();
    for (i, col) in legend.iter().enumerate() {
        if *col == "time" {
            continue;
        }
        let Some(v) = row.get(i).and_then(Value::as_f64) else {
            if optional {
                continue;
            }
            return Err(Error::Parse(format!(
                "no \"{identifier}.{col}\" reporting value"
            )));
        };
        if out.insert(col.to_string(), v).is_some() {
            return Err(Error::Parse(format!(
                "duplicate \"{identifier}\" reporting columns"
            )));
        }
    }
    if out.is_empty() && !optional {
        return Err(missing());
    }
    Ok(out)
}

fn map_system(
    info: &Value,
    reporting: &Value,
    pools: &[Pool],
    _netdata: &Value,
) -> R<SystemHealthMonitoring> {
    let physmem = info["physmem"]
        .as_f64()
        .filter(|m| *m > 0.0)
        .ok_or_else(|| Error::Parse("system information".into()))?;
    let cpu = latest(reporting, "cpu")?;
    let temps = latest(reporting, "cputemp")?;
    let mem = latest(reporting, "memory")?;
    if mem.values().any(|v| *v < 0.0) {
        return Err(Error::Parse(
            "TrueNAS returned negative memory reporting values".into(),
        ));
    }
    let used = if let Some(avail) = mem.get("available") {
        physmem - avail
    } else if let (Some(used), true) = (
        mem.get("used"),
        ["free", "cached", "buffers"]
            .iter()
            .all(|k| mem.contains_key(*k)),
    ) {
        used * MEBIBYTE
    } else {
        return Err(Error::Parse(
            "TrueNAS returned an unsupported memory reporting format".into(),
        ));
    };
    let mem_used = used.max(0.0).min(physmem);
    let cpu_util = cpu.get("cpu").copied().unwrap_or_else(|| {
        cpu.iter()
            .filter(|(k, _)| *k != "idle" && *k != "iowait")
            .map(|(_, v)| v)
            .sum()
    });
    Ok(SystemHealthMonitoring {
        version: text(&info["version"]),
        cpu_model_name: text(&info["model"]),
        cpu_utilization: Some(cpu_util.clamp(0.0, 100.0)),
        mem_used_in_bytes: Some(mem_used),
        mem_available_in_bytes: Some(physmem - mem_used),
        mem_total_in_bytes: None,
        uptime: info["uptime_seconds"].as_f64(),
        load_average: None,
        // TrueNAS isn't asked about updates or pending reboots.
        reboot_required: None,
        available_pkg_updates: None,
        cpu_temp: temps.values().copied().reduce(f64::max),
        file_system: pools
            .iter()
            .filter_map(|p| {
                let (used, available) = p.space?;
                let total = used + available;
                Some(FileSystem {
                    device_name: p.name.clone(),
                    used: format!("{used}"),
                    available: format!("{available}"),
                    percentage: if total > 0.0 {
                        used / total * 100.0
                    } else {
                        0.0
                    },
                })
            })
            .collect(),
        smart: pools
            .iter()
            .map(|p| SmartDisk {
                device_name: p.name.clone(),
                temperature: None,
                overall_status: p.status.clone(),
                healthy: p.healthy,
            })
            .collect(),
    })
}

/// The latest value of a column summed over every interface (kilobits per second). Homarr
/// reports it as `network` (times NETWORK_MULTIPLIER for bytes per second); Hearth's health
/// shape has no network field yet.
#[cfg_attr(not(test), allow(dead_code))]
fn network(netdata: &Value, column: &str) -> f64 {
    netdata
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            let idx = r["legend"]
                .as_array()
                .and_then(|l| l.iter().position(|c| c == column));
            let last = r["data"].as_array().and_then(|d| d.last());
            match (idx, last) {
                (Some(i), Some(row)) => row.get(i).and_then(Value::as_f64).unwrap_or(0.0),
                _ => 0.0,
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reporting(cpu: Value, memory: Value) -> Value {
        let agg = json!({ "min": {}, "mean": {}, "max": {} });
        json!([
            { "name": "cpu", "identifier": "cpu", "aggregations": agg, "start": 0, "end": 1, "legend": cpu[0], "data": cpu[1] },
            { "name": "memory", "identifier": "memory", "aggregations": agg, "start": 0, "end": 1, "legend": memory[0], "data": memory[1] },
            { "name": "cputemp", "identifier": "cputemp", "aggregations": agg, "start": 0, "end": 1, "legend": ["time", "cpu0", "cpu1"], "data": [[1000, 45, 51]] }
        ])
    }

    fn info() -> Value {
        json!({ "version": "TrueNAS-SCALE-24.10", "hostname": "nas", "physmem": 16_000_000_000u64, "model": "Intel Xeon", "uptime_seconds": 3600 })
    }

    #[test]
    fn maps_like_homarrs_spec() {
        let pools = all_pools(&json!([
            { "name": "tank", "status": "ONLINE", "healthy": true, "free": 500, "size": 1000, "allocated": 500 },
            { "name": "offline", "status": "OFFLINE", "healthy": false, "free": null, "size": null, "allocated": null }
        ]))
        .unwrap();
        assert_eq!(pools.len(), 2);
        assert_eq!(pools[1].space, None);
        let pools = with_usable_space(
            pools,
            &json!([{ "id": "tank", "used": { "parsed": 200 }, "available": { "parsed": 300 } }]),
        );
        let netdata = json!([{ "name": "interface", "identifier": "eth0", "legend": ["time", "received", "sent"], "data": [[1000, 100, 200]] }]);
        let r = reporting(
            json!([["time", "cpu"], [[1000, 12]]]),
            json!([["time", "available"], [[1000, 6_000_000_000u64]]]),
        );
        let h = map_system(&info(), &r, &pools, &netdata).unwrap();
        assert_eq!(h.version, "TrueNAS-SCALE-24.10");
        assert_eq!(h.cpu_model_name, "Intel Xeon");
        assert_eq!(h.cpu_utilization, Some(12.0));
        assert_eq!(h.cpu_temp, Some(51.0));
        assert_eq!(h.mem_used_in_bytes, Some(10_000_000_000.0));
        assert_eq!(h.mem_available_in_bytes, Some(6_000_000_000.0));
        assert_eq!(h.uptime, Some(3600.0));
        assert_eq!(h.reboot_required, None);
        assert_eq!(h.available_pkg_updates, None);
        assert!(h.load_average.is_none());
        assert_eq!(h.file_system[0].used, "200");
        assert_eq!(h.file_system[0].available, "300");
        assert_eq!(h.file_system[0].percentage, 40.0);
        assert_eq!(h.smart[0].healthy, Some(true));
        assert_eq!(h.smart[0].overall_status, "ONLINE");
        // The offline pool has no capacity to show but still reports its health.
        assert_eq!(h.file_system.len(), 1);
        assert_eq!(
            (h.smart[1].device_name.as_str(), h.smart[1].healthy),
            ("offline", Some(false))
        );
        assert_eq!(network(&netdata, "sent") * NETWORK_MULTIPLIER, 25_000.0);
    }

    #[test]
    fn physical_space_fallback_and_other_formats() {
        let pools = with_usable_space(
            all_pools(&json!([{ "name": "tank", "status": "ONLINE", "healthy": true, "free": 500, "size": 1000, "allocated": 500 }])).unwrap(),
            &Value::Null,
        );
        assert_eq!(pools[0].space, Some((500.0, 500.0)));
        // Per-mode CPU columns are summed without idle and iowait; older memory graphs are in MiB.
        let r = reporting(
            json!([
                ["time", "user", "system", "idle", "iowait"],
                [[1, 10, 5, 80, 5]]
            ]),
            json!([
                ["time", "used", "free", "cached", "buffers"],
                [[1, 1024, 1, 1, 1]]
            ]),
        );
        let h = map_system(&info(), &r, &pools, &json!([])).unwrap();
        assert_eq!(h.cpu_utilization, Some(15.0));
        assert_eq!(h.mem_used_in_bytes, Some(1024.0 * MEBIBYTE));
        let bad = reporting(
            json!([["time", "cpu"], []]),
            json!([["time", "available"], [[1, 1]]]),
        );
        assert!(map_system(&info(), &bad, &pools, &json!([])).is_err());
        let neg = reporting(
            json!([["time", "cpu"], [[1, 1]]]),
            json!([["time", "available"], [[1, -1]]]),
        );
        assert!(map_system(&info(), &neg, &pools, &json!([])).is_err());
    }

    #[test]
    fn missing_temperature_readings_are_no_temperature() {
        let pools = [];
        let mut r = reporting(
            json!([["time", "cpu"], [[1, 1]]]),
            json!([["time", "available"], [[1, 1]]]),
        );
        // A sensor without a value is skipped.
        r[2]["data"] = json!([[1000, null, 47]]);
        let h = map_system(&info(), &r, &pools, &json!([])).unwrap();
        assert_eq!(h.cpu_temp, Some(47.0));
        // No temperature graph at all.
        r[2]["data"] = json!([]);
        let h = map_system(&info(), &r, &pools, &json!([])).unwrap();
        assert_eq!(h.cpu_temp, None);
        r.as_array_mut().unwrap().pop();
        assert_eq!(
            map_system(&info(), &r, &pools, &json!([]))
                .unwrap()
                .cpu_temp,
            None
        );
        // A CPU reading without a value still fails.
        let mut bad = r.clone();
        bad[0]["data"] = json!([[1, null]]);
        assert!(map_system(&info(), &bad, &pools, &json!([])).is_err());
        // No uptime: unavailable.
        let mut i = info();
        i["uptime_seconds"] = Value::Null;
        assert_eq!(map_system(&i, &r, &pools, &json!([])).unwrap().uptime, None);
    }

    #[test]
    fn protocol_envelopes_and_frames() {
        let p = json!([1]);
        assert_eq!(
            Api::JsonRpc.request("a", "m", &p),
            json!({ "jsonrpc": "2.0", "id": "a", "method": "m", "params": [1] })
        );
        assert_eq!(Api::Legacy.request("a", "m", &p)["msg"], "method");
        assert_eq!(
            Api::JsonRpc.answer(&json!({ "jsonrpc": "2.0", "id": "a", "result": true }), "a"),
            Some(Ok(json!(true)))
        );
        assert_eq!(
            Api::JsonRpc.answer(&json!({ "jsonrpc": "2.0", "id": "b", "result": true }), "a"),
            None
        );
        assert!(matches!(
            Api::Legacy.answer(
                &json!({ "msg": "result", "id": "a", "error": { "x": 1 } }),
                "a"
            ),
            Some(Err(_))
        ));
        assert_eq!(base64(b"hello world!"), "aGVsbG8gd29ybGQh");
        assert_eq!(base64(b"ab"), "YWI=");
        let f = frame(0x1, b"Hi", [1, 2, 3, 4]);
        assert_eq!(f, vec![0x81, 0x82, 1, 2, 3, 4, b'H' ^ 1, b'i' ^ 2]);
        assert_eq!(frame(0x1, &[0; 300], [0; 4])[1..4], [0x80 | 126, 1, 44]);
    }
}
