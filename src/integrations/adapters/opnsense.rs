//! OPNsense: version, CPU, memory and interface traffic for the firewall widget.
//! Ported from Homarr's opnsense/opnsense-integration.ts and opnsense-types.ts.
//!
//! Every call uses basic auth with the API key and secret. CPU usage only comes as a
//! server-sent event stream, so it reads a couple of events and stops. Interface counters
//! are kept for the last two calls so the widget can turn them into rates.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};

use chrono::Utc;
use reqwest::Method;
use serde_json::{Value, json};

use super::util::num;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("opnsense", |c| Box::pin(test(c)));
    r.firewall.insert("opnsense", |c| Box::pin(firewall(c)));
    r.stats.insert("opnsense", |c| Box::pin(stats(c)));
}

async fn get(c: &Ctx, path: &str) -> R<Value> {
    c.json(c.authed(Method::GET, path)?).await
}

async fn test(c: Ctx) -> R<()> {
    let v = get(&c, "/api/diagnostics/system/system_information").await?;
    if v.is_object() {
        Ok(())
    } else {
        Err(Error::Parse("expected an object".into()))
    }
}

fn map_version(v: &Value) -> R<String> {
    let versions = v["versions"]
        .as_array()
        .ok_or_else(|| Error::Parse("system information without versions".into()))?;
    Ok(versions
        .first()
        .and_then(Value::as_str)
        .unwrap_or("Unknown")
        .to_string())
}

/// `{ used, total, percent }`; OPNsense sends the total as a string.
fn map_memory(v: &Value) -> R<Value> {
    let m = &v["memory"];
    if !m["total"].is_string() || !m["used"].is_number() {
        return Err(Error::Parse("unexpected memory figures".into()));
    }
    let total = num(&m["total"]).trunc();
    let used = num(&m["used"]);
    Ok(
        json!({ "used": used, "total": total, "percent": if total > 0.0 { 100.0 * used / total } else { 0.0 } }),
    )
}

async fn cpu(c: &Ctx) -> R<Value> {
    let mut res = send(c.authed(Method::GET, "/api/diagnostics/cpu_usage/stream")?).await?;
    // The first event reports since boot; use one from the second chunk onwards.
    for n in 1..=10 {
        let Some(chunk) = res.chunk().await? else {
            break;
        };
        if n < 2 {
            continue;
        }
        if let Some(total) = parse_cpu_chunk(&String::from_utf8_lossy(&chunk))? {
            return Ok(json!({ "total": total }));
        }
    }
    Err(Error::Parse("no CPU figures in the stream".into()))
}

fn parse_cpu_chunk(chunk: &str) -> R<Option<f64>> {
    for line in chunk.lines() {
        if let Some(data) = line.strip_prefix("data:") {
            let v: Value = serde_json::from_str(data.trim())?;
            return v["total"]
                .as_f64()
                .map(Some)
                .ok_or_else(|| Error::Parse("CPU event without total".into()));
        }
    }
    Ok(None)
}

/// `[{ name, receive, transmit }]` in bytes since boot.
fn map_interfaces(v: &Value) -> R<Vec<Value>> {
    let list = v["interfaces"]
        .as_object()
        .ok_or_else(|| Error::Parse("expected interfaces".into()))?;
    Ok(list
        .values()
        .map(|i| {
            json!({
                "name": i["name"].as_str().unwrap_or(""),
                "receive": num(&i["bytes received"]).trunc(),
                "transmit": num(&i["bytes transmitted"]).trunc(),
            })
        })
        .collect())
}

/// The last two interface samples per integration, newest first, as Homarr keeps them.
static SAMPLES: LazyLock<Mutex<HashMap<String, VecDeque<Value>>>> = LazyLock::new(Default::default);

async fn interfaces(c: &Ctx) -> R<Value> {
    let data = map_interfaces(&get(c, "/api/diagnostics/traffic/interface").await?)?;
    let mut all = SAMPLES.lock().unwrap();
    let samples = all.entry(c.integ.id.clone()).or_default();
    samples.push_front(json!({ "data": data, "timestamp": Utc::now() }));
    samples.truncate(2);
    Ok(Value::Array(samples.iter().cloned().collect()))
}

/// `{ version, cpu, memory, interfaces, errors }`. Each part may be null if its call
/// failed (the error is listed); it fails outright only when every part fails.
async fn firewall(c: Ctx) -> R<Value> {
    let (v, cpu, mem, ifs) = tokio::join!(
        get(&c, "/api/diagnostics/system/system_information"),
        cpu(&c),
        get(&c, "/api/diagnostics/system/system_resources"),
        interfaces(&c),
    );
    let version = v.and_then(|v| map_version(&v));
    let memory = mem.and_then(|m| map_memory(&m));
    let mut errors = Vec::new();
    let mut part = |r: R<Value>| match r {
        Ok(v) => v,
        Err(e) => {
            errors.push(e);
            Value::Null
        }
    };
    let mut out = json!({
        "version": part(version.map(Value::String)),
        "cpu": part(cpu),
        "memory": part(memory),
        "interfaces": part(ifs),
    });
    if errors.len() == 4 {
        return Err(errors.remove(0));
    }
    let messages: Vec<String> = errors.iter().map(ToString::to_string).collect();
    out["errors"] = json!(messages);
    Ok(out)
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v = cpu(&c).await?;
    Ok(vec![stat("CPU", format!("{:.1}%", num(&v["total"])))])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_system_figures() {
        let info = json!({ "name": "fw.lan", "versions": ["OPNsense 24.7.5_3-amd64", "FreeBSD 14.1"], "updates": "0" });
        assert_eq!(map_version(&info).unwrap(), "OPNsense 24.7.5_3-amd64");
        assert_eq!(
            map_version(&json!({ "name": "x", "versions": [] })).unwrap(),
            "Unknown"
        );

        let m = map_memory(&json!({ "memory": { "total": "8000", "used": 2000, "arc": "0" } }))
            .unwrap();
        assert_eq!(m["percent"], 25.0);
        assert_eq!(m["total"], 8000.0);
    }

    #[test]
    fn maps_interfaces_and_cpu_events() {
        let v = json!({ "interfaces": {
            "lan": { "name": "LAN", "bytes received": "1000", "bytes transmitted": "2000" },
            "wan": { "name": "WAN", "bytes received": "30", "bytes transmitted": "40" }
        }, "time": 1700000000.5 });
        let i = map_interfaces(&v).unwrap();
        assert_eq!(i.len(), 2);
        assert_eq!(i[0]["name"], "LAN");
        assert_eq!(i[0]["receive"], 1000.0);

        let chunk = "event: message\ndata: {\"total\":12.5,\"user\":3.1,\"nice\":0,\"sys\":9,\"intr\":0.4,\"idle\":87.5}\n\n";
        assert_eq!(parse_cpu_chunk(chunk).unwrap(), Some(12.5));
        assert_eq!(parse_cpu_chunk(": keep-alive\n").unwrap(), None);
    }
}
