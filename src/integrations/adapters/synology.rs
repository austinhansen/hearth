//! Synology DiskStation: system health over DSM's Web API.
//! Ported from Homarr's synology/ (client, integration, types).
//!
//! Each API's CGI path and highest version come from `SYNO.API.Info` (cached per
//! integration). `SYNO.API.Auth` logs in with `format=cookie`; the cookies are kept per
//! integration and the login is repeated when DSM answers with a session error
//! (106 timeout, 107 duplicate login, 119 invalid sid).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use serde_json::Value;

use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("synology", AdapterAuth::Dynamic(http_auth));
    r.test.insert("synology", |c| Box::pin(test(c)));
    r.health_system
        .insert("synology", |c| Box::pin(system_info(c)));
    r.stats.insert("synology", |c| {
        Box::pin(async move { Ok(super::util::system_stats(&system_info(c).await?)) })
    });
}

const AUTH_API: &str = "SYNO.API.Auth";
const SESSION_ERROR_CODES: [i64; 3] = [106, 107, 119];

/// Cookie headers by integration id.
static SESSIONS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
/// (cgi path, max version) by "integration id:api name".
static APIS: LazyLock<Mutex<HashMap<String, (String, i64)>>> = LazyLock::new(Default::default);

enum CallError {
    Session,
    Other(Error),
}

impl From<Error> for CallError {
    fn from(e: Error) -> Self {
        CallError::Other(e)
    }
}

impl From<reqwest::Error> for CallError {
    fn from(e: reqwest::Error) -> Self {
        CallError::Other(e.into())
    }
}

async fn api_definition(c: &Ctx, api: &str) -> R<(String, i64)> {
    let key = format!("{}:{api}", c.integ.id);
    if let Some(d) = APIS.lock().unwrap().get(&key) {
        return Ok(d.clone());
    }
    let v: Value = c
        .json(
            c.get("/webapi/query.cgi")
                .header("User-Agent", "Hearth")
                .query(&[
                    ("api", "SYNO.API.Info"),
                    ("version", "1"),
                    ("method", "query"),
                    ("query", api),
                ]),
        )
        .await?;
    let d = &v["data"][api];
    let (Some(path), Some(max)) = (d["path"].as_str(), d["maxVersion"].as_i64()) else {
        return Err(Error::Parse(format!("DSM doesn't offer {api}")));
    };
    if v["success"] != true {
        return Err(Error::Status(502));
    }
    let def = (path.to_string(), max);
    APIS.lock().unwrap().insert(key, def.clone());
    Ok(def)
}

async fn login(c: &Ctx) -> R<String> {
    let (path, version) = api_definition(c, AUTH_API).await?;
    let version = version.to_string();
    let res = c
        .post(&format!("/webapi/{path}"))
        .header("User-Agent", "Hearth")
        .form(&[
            ("api", AUTH_API),
            ("version", version.as_str()),
            ("method", "login"),
            ("account", c.secret("username")?),
            ("passwd", c.secret("password")?),
            ("format", "cookie"),
        ])
        .send()
        .await?;
    if !res.status().is_success() {
        return Err(Error::from_status(res.status()));
    }
    let cookies: Vec<String> = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .filter_map(|c| c.split(';').next().map(|s| s.trim().to_string()))
        .collect();
    let v: Value = res.json().await?;
    // Accounts with two-factor authentication fail here too; Homarr doesn't support them either.
    if v["success"] != true || cookies.is_empty() {
        return Err(Error::Unauthorized);
    }
    Ok(cookies.join("; "))
}

async fn call_once(
    c: &Ctx,
    cookie: &str,
    api: &str,
    method: &str,
    extra: &[(&str, &str)],
) -> Result<Value, CallError> {
    let (path, version) = api_definition(c, api).await?;
    let version = version.to_string();
    let mut query = vec![
        ("api", api),
        ("version", version.as_str()),
        ("method", method),
    ];
    query.extend_from_slice(extra);
    let res = c
        .get(&format!("/webapi/{path}"))
        .header("User-Agent", "Hearth")
        .header("Cookie", cookie)
        .query(&query)
        .send()
        .await?;
    if !res.status().is_success() {
        return Err(Error::from_status(res.status()).into());
    }
    let v: Value = res.json().await?;
    if v["success"] != true {
        let code = v["error"]["code"].as_i64();
        if code.is_some_and(|c| SESSION_ERROR_CODES.contains(&c)) {
            return Err(CallError::Session);
        }
        return Err(Error::Status(502).into());
    }
    Ok(v["data"].clone())
}

/// Call an API method with the stored session, logging in again if it expired.
async fn call(c: &Ctx, api: &str, method: &str, extra: &[(&str, &str)]) -> R<Value> {
    let stored = SESSIONS.lock().unwrap().get(&c.integ.id).cloned();
    if let Some(cookie) = stored {
        match call_once(c, &cookie, api, method, extra).await {
            Ok(v) => return Ok(v),
            Err(CallError::Other(e)) => return Err(e),
            Err(CallError::Session) => {
                SESSIONS.lock().unwrap().remove(&c.integ.id);
            }
        }
    }
    let cookie = login(c).await?;
    SESSIONS
        .lock()
        .unwrap()
        .insert(c.integ.id.clone(), cookie.clone());
    match call_once(c, &cookie, api, method, extra).await {
        Ok(v) => Ok(v),
        Err(CallError::Session) => Err(Error::Unauthorized),
        Err(CallError::Other(e)) => Err(e),
    }
}

async fn test(c: Ctx) -> R<()> {
    call(&c, "SYNO.Core.System", "info", &[]).await.map(|_| ())
}

async fn volumes(c: &Ctx) -> R<Vec<Volume>> {
    if let Ok(v2) = call(c, "SYNO.Core.System", "info", &[("type", "storage_v2")]).await {
        let from_v2 = storage_v2_volumes(&v2);
        if !from_v2.is_empty() {
            return Ok(from_v2);
        }
        let legacy = legacy_volumes(&v2["vol_info"]);
        if !legacy.is_empty() {
            return Ok(legacy);
        }
    }
    let legacy = call(c, "SYNO.Core.System", "info", &[("type", "storage")]).await?;
    Ok(legacy_volumes(&legacy["vol_info"]))
}

async fn system_info(c: Ctx) -> R<SystemHealthMonitoring> {
    let (info, util, vols) = tokio::try_join!(
        call(&c, "SYNO.Core.System", "info", &[]),
        call(&c, "SYNO.Core.System.Utilization", "get", &[]),
        volumes(&c),
    )?;
    // Optional: older DSM releases or limited accounts may not offer these.
    let (load, smart, status, upgrade, check) = tokio::join!(
        call(&c, "SYNO.Storage.CGI.Storage", "load_info", &[]),
        call(&c, "SYNO.Storage.CGI.Smart", "get_smart_info", &[]),
        call(&c, "SYNO.Core.System.Status", "get", &[]),
        call(&c, "SYNO.Core.Upgrade", "status", &[]),
        call(&c, "SYNO.Core.Upgrade.Server", "check", &[]),
    );
    let disks = merge_disks(
        load.as_ref().map(disks_from_load_info).unwrap_or_default(),
        smart
            .as_ref()
            .map(disks_from_smart_info)
            .unwrap_or_default(),
    );
    Ok(map_system(
        &info,
        &util,
        &vols,
        &disks,
        status.ok().as_ref(),
        upgrade.ok().as_ref(),
        check.ok().as_ref(),
    ))
}

// --- mapping -------------------------------------------------------------------------------

/// A number DSM may send as a number or a numeric string.
fn syno_num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Volume {
    name: String,
    used: f64,
    total: f64,
    status: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Disk {
    id: String,
    status: Option<String>,
    temperature: Option<f64>,
    volume: Option<String>,
}

fn opt_str(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

fn volume(name: String, used: &Value, total: &Value, status: &Value) -> Option<Volume> {
    let (used, total) = (syno_num(used)?, syno_num(total)?);
    (total > 0.0).then(|| Volume {
        name,
        used,
        total,
        status: opt_str(status),
    })
}

fn legacy_volumes(vol_info: &Value) -> Vec<Volume> {
    vol_info
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            volume(
                opt_str(&v["name"])?,
                &v["used_size"],
                &v["total_size"],
                &v["status"],
            )
        })
        .collect()
}

fn storage_v2_volumes(data: &Value) -> Vec<Volume> {
    data["volumes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let name = opt_str(&v["id"])
                .or_else(|| opt_str(&v["vol_path"]))
                .or_else(|| opt_str(&v["display_name"]))?;
            volume(name, &v["size"]["used"], &v["size"]["total"], &v["status"])
        })
        .collect()
}

fn first_str(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| opt_str(&v[*k]))
}

fn temp(d: &Value) -> Option<f64> {
    syno_num(if d["temp"].is_null() {
        &d["temperature"]
    } else {
        &d["temp"]
    })
}

fn disks_from_load_info(data: &Value) -> Vec<Disk> {
    data["disks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|d| Disk {
            id: first_str(d, &["id", "name", "display_name"])
                .unwrap_or_else(|| "unknown-disk".into()),
            status: first_str(d, &["smart_status", "status"]),
            temperature: temp(d),
            volume: first_str(d, &["volume_id", "vol_path"]),
        })
        .collect()
}

fn disks_from_smart_info(data: &Value) -> Vec<Disk> {
    let list = if data["disks"].is_array() {
        &data["disks"]
    } else {
        &data["items"]
    };
    list.as_array()
        .into_iter()
        .flatten()
        .map(|d| Disk {
            id: first_str(d, &["disk_id", "id", "name"]).unwrap_or_else(|| "unknown-disk".into()),
            status: first_str(d, &["overall_status", "status"]),
            temperature: temp(d),
            volume: None,
        })
        .collect()
}

/// Disks from both sources by id; SMART's status and temperature win.
fn merge_disks(load: Vec<Disk>, smart: Vec<Disk>) -> Vec<Disk> {
    let mut out: Vec<Disk> = load;
    for d in smart {
        match out.iter_mut().find(|e| e.id == d.id) {
            Some(e) => {
                e.status = d.status.or(e.status.take());
                e.temperature = d.temperature.or(e.temperature);
                e.volume = e.volume.take().or(d.volume);
            }
            None => out.push(d),
        }
    }
    out
}

fn belongs(disk: &Disk, volume: &str) -> bool {
    disk.volume
        .as_deref()
        .is_some_and(|v| !v.is_empty() && volume_key(v) == volume_key(volume))
}

/// DSM can name the same volume volume_1 or /volume1.
fn volume_key(name: &str) -> String {
    let name = name.trim().to_lowercase();
    let name = name.trim_matches('/');
    match name.strip_prefix("volume_") {
        Some(n) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => format!("volume{n}"),
        _ => name.to_string(),
    }
}

const UNHEALTHY: [&str; 8] = [
    "critical",
    "error",
    "crash",
    "failed",
    "fail",
    "degraded",
    "warning",
    "attention",
];

fn severity(status: &str) -> usize {
    let s = status.to_lowercase();
    UNHEALTHY
        .iter()
        .position(|t| s.contains(t))
        .unwrap_or(UNHEALTHY.len())
}

fn worst_status(disks: &[&Disk]) -> Option<String> {
    disks
        .iter()
        .filter_map(|d| d.status.as_deref().filter(|s| !s.is_empty()))
        .reduce(|worst, cur| {
            if severity(cur) < severity(worst) {
                cur
            } else {
                worst
            }
        })
        .map(str::to_string)
}

/// A verdict only for statuses DSM is known to use; anything else is no verdict.
fn healthy(status: &str) -> Option<bool> {
    let s = status.to_lowercase();
    if ["normal", "healthy", "good", "ok"].contains(&s.as_str()) {
        return Some(true);
    }
    UNHEALTHY.iter().any(|t| s.contains(t)).then_some(false)
}

fn uptime(info: &Value) -> Option<f64> {
    if let Some(n) = info["uptime"].as_f64() {
        return Some(n);
    }
    let s = info["up_time"].as_str()?;
    let parts: Vec<Option<f64>> = s
        .split(':')
        .map(|p| p.trim().parse::<i64>().ok().map(|n| n as f64))
        .collect();
    match parts.as_slice() {
        [Some(h), Some(m), Some(s)] => Some(h * 3600.0 + m * 60.0 + s),
        _ => None,
    }
}

/// Used and available memory in bytes, when DSM reports enough to know them.
fn memory(util: &Value) -> Option<(f64, f64)> {
    let m = &util["memory"];
    // DSM reports memory in KiB.
    let total_kib = syno_num(&m["total_real"])?;
    if let Some(pct) = syno_num(&m["real_usage"]) {
        let total = total_kib * 1024.0;
        let used = (total * pct / 100.0).round();
        return Some((used, (total - used).max(0.0)));
    }
    let avail = syno_num(&m["avail_real"])?;
    Some(((total_kib - avail).max(0.0) * 1024.0, avail * 1024.0))
}

fn map_system(
    info: &Value,
    util: &Value,
    volumes: &[Volume],
    disks: &[Disk],
    status: Option<&Value>,
    upgrade: Option<&Value>,
    check: Option<&Value>,
) -> SystemHealthMonitoring {
    let version = opt_str(&info["version_string"])
        .or_else(|| opt_str(&info["firmware_ver"]))
        .or_else(|| match &info["version"] {
            Value::Null => None,
            Value::String(s) => Some(s.clone()),
            v => Some(v.to_string()),
        })
        .unwrap_or_else(|| "Unknown".into());
    let cpu = &util["cpu"];
    let cpu_load = syno_num(&cpu["user_load"])
        .zip(syno_num(&cpu["system_load"]))
        .map(|(user, system)| (user + system).min(100.0));
    // SYNO.Core.System.Utilization reports load averages in hundredths.
    let load = |key: &str| syno_num(&cpu[key]).map(|hundredths| hundredths / 100.0);
    let loads = [load("1min_load"), load("5min_load"), load("15min_load")];
    let load_average = loads.iter().any(Option::is_some).then(|| LoadAverage {
        one: loads[0],
        five: loads[1],
        fifteen: loads[2],
    });
    let memory = memory(util);
    let reboot = status
        .and_then(|s| s["reboot_required"].as_bool())
        .or_else(|| upgrade.and_then(|u| u["reboot_required"].as_bool()));
    let updates = check.and_then(|c| {
        c["update_count"]
            .as_f64()
            .map(|n| n.max(0.0) as u64)
            .or_else(|| c["available"].as_bool().map(u64::from))
    });
    let cpu_temp = syno_num(if info["sys_temp"].is_null() {
        &info["temperature"]
    } else {
        &info["sys_temp"]
    });
    SystemHealthMonitoring {
        version,
        cpu_model_name: opt_str(&info["model"]).unwrap_or_else(|| "Unknown CPU".into()),
        cpu_utilization: cpu_load,
        mem_used_in_bytes: memory.map(|(used, _)| used),
        mem_available_in_bytes: memory.map(|(_, available)| available),
        mem_total_in_bytes: None,
        uptime: uptime(info),
        load_average,
        reboot_required: reboot,
        available_pkg_updates: updates,
        cpu_temp,
        file_system: volumes
            .iter()
            .map(|v| FileSystem {
                device_name: v.name.clone(),
                used: format!("{}", v.used),
                available: format!("{}", (v.total - v.used).max(0.0)),
                percentage: v.used / v.total * 100.0,
            })
            .collect(),
        smart: volumes
            .iter()
            .map(|v| {
                let mine: Vec<&Disk> = disks.iter().filter(|d| belongs(d, &v.name)).collect();
                let temps = mine.iter().filter_map(|d| d.temperature);
                let status = v.status.clone().or_else(|| worst_status(&mine));
                SmartDisk {
                    device_name: v.name.clone(),
                    temperature: temps.reduce(f64::max),
                    healthy: status.as_deref().and_then(healthy),
                    overall_status: status.unwrap_or_else(|| "unknown".into()),
                }
            })
            .collect(),
    }
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move {
        let cookie = login(&c).await?;
        SESSIONS
            .lock()
            .unwrap()
            .insert(c.integ.id.clone(), cookie.clone());
        Ok(req.header("User-Agent", "Hearth").header("Cookie", cookie))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_health_like_homarrs_spec() {
        let info = json!({ "up_time": "48:30:15", "version_string": "DSM 7.3-12345", "model": "DS920+", "sys_temp": 42 });
        let util = json!({
            "cpu": { "user_load": 12, "system_load": 8, "1min_load": 10, "5min_load": 14, "15min_load": 9 },
            "memory": { "real_usage": 35, "total_real": 8 * 1024 * 1024, "avail_real": 5452595, "cached": 900000 },
            "network": [{ "device": "total", "rx": 4096, "tx": 8192 }]
        });
        let v2 = json!({ "volumes": [
            { "id": "volume_1", "display_name": "Data Volume 1", "size": { "total": 10_000_000_000u64, "used": 4_000_000_000u64 }, "status": "normal" },
            { "id": "volume_2", "display_name": "Data Volume 2", "size": { "total": 20_000_000_000u64, "used": "5000000000" }, "status": "degraded" }
        ]});
        let load = json!({ "disks": [
            { "id": "sda", "display_name": "Drive 1", "temp": 38, "status": "normal", "volume_id": "volume_1" },
            { "id": "sdb", "display_name": "Drive 2", "temp": 44, "status": "normal", "volume_id": "volume_2" }
        ]});
        let smart = json!({ "disks": [{ "disk_id": "sda", "name": "Drive 1", "overall_status": "normal", "temp": 39 }] });
        let vols = storage_v2_volumes(&v2);
        let disks = merge_disks(disks_from_load_info(&load), disks_from_smart_info(&smart));
        let h = map_system(
            &info,
            &util,
            &vols,
            &disks,
            Some(&json!({ "reboot_required": true })),
            Some(&json!({ "reboot_required": false })),
            Some(&json!({ "available": true, "update_count": 2 })),
        );
        let total: f64 = 8.0 * 1024.0 * 1024.0 * 1024.0;
        assert_eq!(h.version, "DSM 7.3-12345");
        assert_eq!(h.cpu_model_name, "DS920+");
        assert_eq!(h.cpu_utilization, Some(20.0));
        assert_eq!(h.mem_used_in_bytes, Some((total * 35.0 / 100.0).round()));
        assert_eq!(
            h.mem_available_in_bytes,
            Some(total - (total * 35.0 / 100.0).round())
        );
        assert_eq!(h.uptime, Some(48.0 * 3600.0 + 30.0 * 60.0 + 15.0));
        assert_eq!(h.cpu_temp, Some(42.0));
        let l = h.load_average.unwrap();
        assert_eq!(
            (l.one, l.five, l.fifteen),
            (Some(0.1), Some(0.14), Some(0.09))
        );
        assert_eq!(h.reboot_required, Some(true));
        assert_eq!(h.available_pkg_updates, Some(2));
        assert_eq!(h.file_system[0].device_name, "volume_1");
        assert_eq!(h.file_system[0].used, "4000000000");
        assert_eq!(h.file_system[0].available, "6000000000");
        assert_eq!(h.file_system[0].percentage, 40.0);
        assert_eq!(
            (h.smart[0].temperature, h.smart[0].healthy),
            (Some(39.0), Some(true))
        );
        assert_eq!(
            (
                h.smart[1].temperature,
                h.smart[1].healthy,
                h.smart[1].overall_status.as_str()
            ),
            (Some(44.0), Some(false), "degraded")
        );
    }

    #[test]
    fn worst_disk_status_without_volume_status() {
        let vols = storage_v2_volumes(
            &json!({ "volumes": [{ "id": "volume_1", "size": { "total": 10, "used": 4 } }] }),
        );
        let disks = disks_from_load_info(&json!({ "disks": [
            { "id": "sda", "temp": 38, "status": "normal", "volume_id": "volume_1" },
            { "id": "sdb", "temp": 40, "status": "degraded", "volume_id": "volume_1" }
        ]}));
        let h = map_system(&json!({}), &json!({}), &vols, &disks, None, None, None);
        assert_eq!(h.smart[0].overall_status, "degraded");
        assert_eq!(h.smart[0].healthy, Some(false));
        assert_eq!(h.smart[0].temperature, Some(40.0));
        // Optional calls failing: reboot, updates and temperature are unknown, not "none".
        assert_eq!(h.reboot_required, None);
        assert_eq!(h.available_pkg_updates, None);
        assert_eq!(h.cpu_temp, None);
        assert_eq!(h.version, "Unknown");
        assert!(h.load_average.is_none());
        // No utilization: CPU, memory and uptime are unavailable.
        assert_eq!(h.cpu_utilization, None);
        assert_eq!(
            (h.mem_used_in_bytes, h.mem_available_in_bytes),
            (None, None)
        );
        assert_eq!(h.uptime, None);
    }

    #[test]
    fn disk_statuses_without_a_verdict() {
        // No status anywhere: no verdict rather than healthy.
        let vols = storage_v2_volumes(
            &json!({ "volumes": [{ "id": "volume_1", "size": { "total": 10, "used": 4 } }] }),
        );
        let h = map_system(&json!({}), &json!({}), &vols, &[], None, None, None);
        assert_eq!(h.smart[0].healthy, None);
        assert_eq!(h.smart[0].overall_status, "unknown");
        assert_eq!(healthy("Normal"), Some(true));
        assert_eq!(healthy("attention"), Some(false));
        assert_eq!(healthy("initializing"), None);
        // An update check that only says whether there is one, and a missing load reading.
        let h = map_system(
            &json!({}),
            &json!({ "cpu": { "user_load": 1, "system_load": 2, "1min_load": 5 } }),
            &[],
            &[],
            None,
            None,
            Some(&json!({ "available": false })),
        );
        assert_eq!(h.available_pkg_updates, Some(0));
        let l = h.load_average.unwrap();
        assert_eq!((l.one, l.five, l.fifteen), (Some(0.05), None, None));
    }

    #[test]
    fn matches_disks_to_volumes_by_normalized_name() {
        let disk = |v: &str| Disk {
            id: "sda".into(),
            status: None,
            temperature: None,
            volume: Some(v.into()),
        };
        assert!(belongs(&disk("/volume1"), "volume_1"));
        assert!(belongs(&disk("Volume_2/"), "/volume2"));
        // Not a prefix match: volume1 isn't volume10.
        assert!(!belongs(&disk("volume_1"), "volume_10"));
        assert!(!belongs(&disk(""), ""));
    }

    #[test]
    fn legacy_volumes_and_memory_fallback() {
        let vols = legacy_volumes(&json!([
            { "name": "volume_1", "used_size": "100", "total_size": "400", "status": "normal" },
            { "name": "broken", "used_size": "1", "total_size": "0" }
        ]));
        assert_eq!(vols.len(), 1);
        assert_eq!(vols[0].total, 400.0);
        let m = memory(&json!({ "memory": { "total_real": 1500, "avail_real": 1000 } }));
        assert_eq!(m, Some((500.0 * 1024.0, 1000.0 * 1024.0)));
        // Without the total, used memory isn't known.
        assert_eq!(
            memory(&json!({ "memory": { "avail_real": 1000, "cached": 500 } })),
            None
        );
        let h = map_system(
            &json!({}),
            &json!({ "cpu": { "user_load": 80, "system_load": "40" } }),
            &[],
            &[],
            None,
            None,
            None,
        );
        assert_eq!(h.cpu_utilization, Some(100.0));
        assert_eq!(uptime(&json!({ "uptime": 12 })), Some(12.0));
        assert_eq!(uptime(&json!({ "up_time": "1:2" })), None);
    }
}
