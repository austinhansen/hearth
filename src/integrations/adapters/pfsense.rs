//! pfSense: version, CPU, memory and interface traffic for the firewall widget, through the
//! pfREST v2 API (https://pfrest.org). Ported from Homarr's pfsense/pfsense-integration.ts
//! and pfsense-types.ts.
//!
//! Every call sends the API key in the `x-api-key` header. pfREST reports memory only as a
//! percentage. Interface counters are kept for the last two calls so the widget can turn
//! them into rates, as for OPNsense.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use chrono::Utc;
use reqwest::Method;
use serde_json::{Value, json};

use crate::integrations::*;

const VERSION: &str = "/api/v2/system/version";
const SYSTEM: &str = "/api/v2/status/system";
const INTERFACES: &str = "/api/v2/status/interfaces";

pub fn register(r: &mut Registry) {
    r.test.insert("pfsense", |c| Box::pin(test(c)));
    r.firewall.insert("pfsense", |c| Box::pin(firewall(c)));
    r.stats.insert("pfsense", |c| Box::pin(stats(c)));
}

async fn get(c: &Ctx, path: &str) -> R<Value> {
    c.json(c.authed(Method::GET, path)?).await
}

async fn get_within(c: &Ctx, path: &str, limit: Duration) -> R<Value> {
    c.json(c.authed(Method::GET, path)?.timeout(limit)).await
}

/// Calls all three endpoints, as Homarr does, with a 10 second limit.
async fn test(c: Ctx) -> R<()> {
    let limit = Duration::from_secs(10);
    let (v, s, i) = tokio::join!(
        get_within(&c, VERSION, limit),
        get_within(&c, SYSTEM, limit),
        get_within(&c, INTERFACES, limit),
    );
    map_version(&v?)?;
    map_usage(&s?)?;
    map_interfaces(&i?)?;
    Ok(())
}

fn data(v: &Value) -> R<&Value> {
    v.get("data")
        .ok_or_else(|| Error::Parse("pfREST response without data".into()))
}

fn map_version(v: &Value) -> R<String> {
    data(v)?["version"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| Error::Parse("version without a version string".into()))
}

/// A number that may be missing or null, but nothing else.
fn nullish_num(v: &Value, field: &str) -> R<Option<f64>> {
    match v.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => Ok(n.as_f64()),
        Some(_) => Err(Error::Parse(format!("{field} is not a number"))),
    }
}

/// `(cpu, memory)`: `{ total }` and `{ used, total: 100, percent }`, each null if missing.
fn map_usage(v: &Value) -> R<(Value, Value)> {
    let d = data(v)?;
    let cpu = nullish_num(d, "cpu_usage")?;
    let mem = nullish_num(d, "mem_usage")?;
    Ok((
        cpu.map_or(Value::Null, |c| json!({ "total": c })),
        mem.map_or(
            Value::Null,
            |m| json!({ "used": m, "total": 100, "percent": m }),
        ),
    ))
}

/// `[{ name, receive, transmit }]` in bytes, labelled `descr || name`. Interfaces without
/// counters (a stopped VPN, say) are skipped.
fn map_interfaces(v: &Value) -> R<Vec<Value>> {
    let list = data(v)?
        .as_array()
        .ok_or_else(|| Error::Parse("expected a list of interfaces".into()))?;
    let mut out = Vec::new();
    for i in list {
        let label = [&i["descr"], &i["name"]]
            .into_iter()
            .filter_map(Value::as_str)
            .find(|s| !s.is_empty());
        let rx = nullish_num(i, "inbytes")?;
        let tx = nullish_num(i, "outbytes")?;
        if let (Some(name), Some(rx), Some(tx)) = (label, rx, tx) {
            out.push(json!({ "name": name, "receive": rx, "transmit": tx }));
        }
    }
    Ok(out)
}

/// The last two interface samples per integration, newest first, as Homarr reads them.
static SAMPLES: LazyLock<Mutex<HashMap<String, VecDeque<Value>>>> = LazyLock::new(Default::default);

async fn interfaces(c: &Ctx) -> R<Value> {
    let data = map_interfaces(&get(c, INTERFACES).await?)?;
    let mut all = SAMPLES.lock().unwrap();
    let samples = all.entry(c.integ.id.clone()).or_default();
    samples.push_front(json!({ "data": data, "timestamp": Utc::now() }));
    samples.truncate(2);
    Ok(Value::Array(samples.iter().cloned().collect()))
}

/// `{ version, cpu, memory, interfaces, errors }`, the shape the OPNsense adapter returns.
/// Each part may be null if its call failed (the error is listed); it fails outright only
/// when every call fails.
async fn firewall(c: Ctx) -> R<Value> {
    let (v, usage, ifs) = tokio::join!(get(&c, VERSION), get(&c, SYSTEM), interfaces(&c));
    let mut errors = Vec::new();
    let version = match v.and_then(|v| map_version(&v)) {
        Ok(v) => Value::String(v),
        Err(e) => {
            errors.push(e);
            Value::Null
        }
    };
    let (cpu, memory) = match usage.and_then(|u| map_usage(&u)) {
        Ok(u) => u,
        Err(e) => {
            errors.push(e);
            (Value::Null, Value::Null)
        }
    };
    let interfaces = match ifs {
        Ok(i) => i,
        Err(e) => {
            errors.push(e);
            Value::Null
        }
    };
    if errors.len() == 3 {
        return Err(errors.remove(0));
    }
    let messages: Vec<String> = errors.iter().map(ToString::to_string).collect();
    Ok(json!({
        "version": version,
        "cpu": cpu,
        "memory": memory,
        "interfaces": interfaces,
        "errors": messages,
    }))
}

/// One metric, CPU, as in Homarr's stats provider; nothing when pfREST doesn't report it.
async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let (cpu, _) = map_usage(&get(&c, SYSTEM).await?)?;
    Ok(cpu["total"]
        .as_f64()
        .map(|t| stat("CPU", format!("{t:.1}%")))
        .into_iter()
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_version() {
        let v = json!({ "code": 200, "status": "ok", "data": { "version": "2.7.2-RELEASE", "base": "2.7" } });
        assert_eq!(map_version(&v).unwrap(), "2.7.2-RELEASE");
        assert!(map_version(&json!({ "data": {} })).is_err());
        assert!(map_version(&json!({})).is_err());
    }

    #[test]
    fn keeps_whatever_usage_is_available() {
        let (cpu, mem) =
            map_usage(&json!({ "data": { "cpu_usage": 0, "mem_usage": null } })).unwrap();
        assert_eq!(cpu, json!({ "total": 0.0 }));
        assert_eq!(mem, Value::Null);

        let (cpu, mem) =
            map_usage(&json!({ "data": { "cpu_usage": null, "mem_usage": 23 } })).unwrap();
        assert_eq!(cpu, Value::Null);
        assert_eq!(mem, json!({ "used": 23.0, "total": 100, "percent": 23.0 }));

        let (cpu, mem) = map_usage(&json!({ "data": {} })).unwrap();
        assert_eq!((cpu, mem), (Value::Null, Value::Null));

        assert!(map_usage(&json!({ "data": { "cpu_usage": true, "mem_usage": 23 } })).is_err());
    }

    #[test]
    fn maps_interfaces() {
        let v = json!({ "data": [
            { "name": "igb0", "descr": "WAN", "inbytes": 1000, "outbytes": 2000 },
            { "name": "igb1", "descr": "", "inbytes": 30, "outbytes": 40 },
            { "name": "ovpnc1", "descr": "VPN", "inbytes": null, "outbytes": null },
            { "name": null, "descr": null, "inbytes": 1, "outbytes": 1 }
        ] });
        let i = map_interfaces(&v).unwrap();
        assert_eq!(i.len(), 2);
        assert_eq!(
            i[0],
            json!({ "name": "WAN", "receive": 1000.0, "transmit": 2000.0 })
        );
        assert_eq!(i[1]["name"], "igb1");
        assert!(map_interfaces(&json!({ "data": {} })).is_err());
    }
}
