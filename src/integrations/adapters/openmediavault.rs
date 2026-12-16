//! OpenMediaVault: system health over the RPC API (`/rpc.php`).
//! Ported from Homarr's openmediavault/ (integration, types, TOTP).
//!
//! Logging in (`session.login`) answers with a session id in the body (OMV 7+, sent back as
//! the `X-OPENMEDIAVAULT-SESSIONID` header) or as cookies (older releases). Accounts with
//! two-factor authentication answer with a TOTP challenge, completed with `session.verify`
//! and a code generated from the optional `totpSecret`. Sessions are kept per integration
//! and renewed when a call answers 401.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use reqwest::{RequestBuilder, Response, StatusCode};
use serde_json::{Value, json};

use super::util::{num, opt_num, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("openmediavault", AdapterAuth::Dynamic(http_auth));
    r.test.insert("openmediavault", |c| Box::pin(test(c)));
    r.health_system
        .insert("openmediavault", |c| Box::pin(system_info(c)));
    r.stats.insert("openmediavault", |c| {
        Box::pin(async move { Ok(super::util::system_stats(&system_info(c).await?)) })
    });
}

#[derive(Clone, Debug, PartialEq)]
enum Session {
    Header(String),
    /// A ready `Cookie` header value.
    Cookie(String),
}

impl Session {
    fn apply(&self, req: RequestBuilder) -> RequestBuilder {
        match self {
            Session::Header(id) => req.header("X-OPENMEDIAVAULT-SESSIONID", id),
            Session::Cookie(c) => req.header("Cookie", c),
        }
    }
}

static SESSIONS: LazyLock<Mutex<HashMap<String, Session>>> = LazyLock::new(Default::default);

const TOTP_REQUIRED: &str =
    "Add the Base32 TOTP secret, or use a separate OpenMediaVault admin account without TOTP.";
const TOTP_INVALID: &str =
    "Use the Base32 shared secret from OpenMediaVault two-factor enrollment, not a 6-digit code.";
const TOTP_FAILED: &str =
    "OpenMediaVault rejected the TOTP code. Check the secret and sync both servers' clocks.";
const TOTP_UNSUPPORTED: &str = "Hearth only supports OpenMediaVault TOTP challenges.";

fn rpc(c: &Ctx, service: &str, method: &str, params: Value) -> RequestBuilder {
    c.post("/rpc.php")
        .header("User-Agent", "Hearth")
        .json(&json!({ "service": service, "method": method, "params": params }))
}

fn cookies(res: &Response) -> Vec<String> {
    res.headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .filter_map(|c| c.split(';').next().map(|s| s.trim().to_string()))
        .collect()
}

/// The `response` object of an RPC answer, or an empty object.
fn auth_response(v: &Value) -> Value {
    if v["response"].is_object() {
        v["response"].clone()
    } else {
        json!({})
    }
}

fn totp_code(c: &Ctx) -> R<String> {
    let secret = c
        .secret("totpSecret")
        .map_err(|_| Error::Other(TOTP_REQUIRED.into()))?;
    totp::generate(secret, chrono::Utc::now().timestamp_millis() as u64)
        .ok_or_else(|| Error::Other(TOTP_INVALID.into()))
}

async fn login(c: &Ctx) -> R<Session> {
    if c.has_secret("totpSecret") {
        totp_code(c)?; // fail early on a malformed secret
    }
    let res = rpc(
        c,
        "session",
        "login",
        json!({ "username": c.secret("username")?, "password": c.secret("password")? }),
    )
    .send()
    .await?;
    if !res.status().is_success() {
        return Err(Error::from_status(res.status()));
    }
    let set = cookies(&res);
    let body: Value = res.json().await.unwrap_or(Value::Null);
    let data = auth_response(&body);

    if data["status"] == "challengeRequired" || data["challenge"].is_object() {
        if let Some(kind) = data["challenge"].get("kind").filter(|k| !k.is_null())
            && kind != "totp"
        {
            return Err(Error::Other(TOTP_UNSUPPORTED.into()));
        }
        let code = totp_code(c)?;
        if set.is_empty() {
            return Err(Error::Other(TOTP_FAILED.into()));
        }
        let verified = rpc(c, "session", "verify", json!({ "code": code }))
            .header("Cookie", set.join("; "))
            .send()
            .await?;
        if !verified.status().is_success() {
            return Err(Error::Other(TOTP_FAILED.into()));
        }
        let v: Value = verified.json().await.unwrap_or(Value::Null);
        return match auth_response(&v)["sessionid"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            Some(id) => Ok(Session::Header(id.into())),
            None => Err(Error::Other(TOTP_FAILED.into())),
        };
    }
    session_from_login(&data, &set).ok_or(Error::Unauthorized)
}

/// A session from a successful login: the body's session id, else the login and session cookies.
fn session_from_login(data: &Value, set_cookies: &[String]) -> Option<Session> {
    if let Some(id) = data["sessionid"].as_str().filter(|s| !s.is_empty()) {
        return Some(Session::Header(id.into()));
    }
    let find = |name: &str| set_cookies.iter().find(|c| c.contains(name)).cloned();
    let session = find("OPENMEDIAVAULT-SESSIONID")?;
    let login = find("OPENMEDIAVAULT-LOGIN")?;
    Some(Session::Cookie(format!("{login}; {session}")))
}

/// An RPC call with the stored session, logging in again if it expired.
async fn call(c: &Ctx, service: &str, method: &str, params: Value) -> R<Value> {
    let stored = SESSIONS.lock().unwrap().get(&c.integ.id).cloned();
    if let Some(s) = stored {
        let res = s
            .apply(rpc(c, service, method, params.clone()))
            .send()
            .await?;
        if res.status() != StatusCode::UNAUTHORIZED {
            return read(res).await;
        }
    }
    let s = login(c).await?;
    SESSIONS
        .lock()
        .unwrap()
        .insert(c.integ.id.clone(), s.clone());
    read(s.apply(rpc(c, service, method, params)).send().await?).await
}

async fn read(res: Response) -> R<Value> {
    if !res.status().is_success() {
        return Err(Error::from_status(res.status()));
    }
    Ok(res.json().await?)
}

async fn test(c: Ctx) -> R<()> {
    let s = login(&c).await?;
    SESSIONS.lock().unwrap().insert(c.integ.id.clone(), s);
    Ok(())
}

async fn system_info(c: Ctx) -> R<SystemHealthMonitoring> {
    let system = call(&c, "system", "getInformation", json!({})).await?;
    let fs = call(
        &c,
        "filesystemmgmt",
        "enumerateMountedFilesystems",
        json!({ "includeroot": true }),
    )
    .await?;
    let smart = call(&c, "smart", "enumerateDevices", json!({})).await?;
    // The cputemp plugin is optional; without it there's simply no temperature.
    let temp = call(&c, "cputemp", "get", json!({}))
        .await
        .unwrap_or(Value::Null);
    map_system(&system, &fs, &smart, &temp)
}

fn map_system(
    system: &Value,
    fs: &Value,
    smart: &Value,
    temp: &Value,
) -> R<SystemHealthMonitoring> {
    let s = &system["response"];
    if !s.is_object() || !s["version"].is_string() {
        return Err(Error::Parse("invalid system information response".into()));
    }
    let file_system = fs["response"]
        .as_array()
        .ok_or_else(|| Error::Parse("invalid file system response".into()))?
        .iter()
        .map(|f| FileSystem {
            device_name: text(&f["devicename"]),
            used: text(&f["used"]),
            available: text(&f["available"]),
            percentage: num(&f["percentage"]),
        })
        .collect();
    let smart = smart["response"]
        .as_array()
        .ok_or_else(|| Error::Parse("invalid SMART information response".into()))?
        .iter()
        .map(|d| {
            let status = text(&d["overallstatus"]);
            SmartDisk {
                device_name: text(&d["devicename"]),
                temperature: match &d["temperature"] {
                    Value::Number(n) => n.as_f64(),
                    Value::String(t) => t.trim().parse().ok(),
                    _ => None,
                },
                // No status, no verdict (rather than failing).
                healthy: (!status.trim().is_empty()).then(|| status == "GOOD"),
                overall_status: status,
            }
        })
        .collect();
    let load = &s["loadAverage"];
    Ok(SystemHealthMonitoring {
        version: text(&s["version"]),
        cpu_model_name: s["cpuModelName"]
            .as_str()
            .unwrap_or("Unknown CPU")
            .to_string(),
        cpu_utilization: opt_num(&s["cpuUtilization"]),
        mem_used_in_bytes: opt_num(&s["memUsed"]),
        mem_available_in_bytes: opt_num(&s["memAvailable"]),
        mem_total_in_bytes: None,
        uptime: opt_num(&s["uptime"]),
        load_average: load.is_object().then(|| LoadAverage {
            one: opt_num(&load["1min"]),
            five: opt_num(&load["5min"]),
            fifteen: opt_num(&load["15min"]),
        }),
        reboot_required: s["rebootRequired"].as_bool(),
        available_pkg_updates: opt_num(&s["availablePkgUpdates"])
            .filter(|n| *n >= 0.0)
            .map(|n| n as u64),
        cpu_temp: temp["response"]["cputemp"].as_f64(),
        file_system,
        smart,
    })
}

/// RFC 6238 time-based one-time passwords (SHA-1, 30 s, 6 digits), as Homarr's totp.ts.
mod totp {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

    pub fn decode_base32(secret: &str) -> Option<Vec<u8>> {
        let enc: String = secret
            .trim()
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect::<String>()
            .trim_end_matches('=')
            .to_uppercase();
        if enc.len() < 16 || !enc.bytes().all(|b| ALPHABET.contains(&b)) {
            return None;
        }
        let (mut bits, mut value, mut out) = (0u32, 0u32, Vec::new());
        for b in enc.bytes() {
            value = (value << 5) | ALPHABET.iter().position(|a| *a == b)? as u32;
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                out.push(((value >> bits) & 0xff) as u8);
                value &= (1 << bits) - 1;
            }
        }
        if value != 0 || ![0, 2, 4, 5, 7].contains(&(enc.len() % 8)) {
            return None;
        }
        Some(out)
    }

    pub fn generate(secret: &str, timestamp_ms: u64) -> Option<String> {
        let key = decode_base32(secret)?;
        let counter = (timestamp_ms / 30_000).to_be_bytes();
        let digest = hmac_sha1(&key, &counter);
        let offset = (digest[19] & 0x0f) as usize;
        let code = u32::from_be_bytes([
            digest[offset],
            digest[offset + 1],
            digest[offset + 2],
            digest[offset + 3],
        ]) & 0x7fff_ffff;
        Some(format!("{:06}", code % 1_000_000))
    }

    fn hmac_sha1(key: &[u8], msg: &[u8]) -> [u8; 20] {
        let mut k = [0u8; 64];
        if key.len() > 64 {
            k[..20].copy_from_slice(&sha1(key));
        } else {
            k[..key.len()].copy_from_slice(key);
        }
        let mut inner: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
        inner.extend_from_slice(msg);
        let mut outer: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
        outer.extend_from_slice(&sha1(&inner));
        sha1(&outer)
    }

    pub fn sha1(data: &[u8]) -> [u8; 20] {
        let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
        let mut msg = data.to_vec();
        let bit_len = (data.len() as u64).wrapping_mul(8);
        msg.push(0x80);
        while msg.len() % 64 != 56 {
            msg.push(0);
        }
        msg.extend_from_slice(&bit_len.to_be_bytes());
        for chunk in msg.chunks(64) {
            let mut w = [0u32; 80];
            for (i, word) in chunk.chunks(4).enumerate() {
                w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
            }
            for i in 16..80 {
                w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
            }
            let [mut a, mut b, mut c, mut d, mut e] = h;
            for (i, wi) in w.iter().enumerate() {
                let (f, k) = match i {
                    0..=19 => ((b & c) | (!b & d), 0x5A827999),
                    20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                    40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                    _ => (b ^ c ^ d, 0xCA62C1D6),
                };
                let t = a
                    .rotate_left(5)
                    .wrapping_add(f)
                    .wrapping_add(e)
                    .wrapping_add(k)
                    .wrapping_add(*wi);
                e = d;
                d = c;
                c = b.rotate_left(30);
                b = a;
                a = t;
            }
            for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
                *x = x.wrapping_add(y);
            }
        }
        let mut out = [0u8; 20];
        for (i, x) in h.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&x.to_be_bytes());
        }
        out
    }
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move {
        let s = login(&c).await?;
        SESSIONS
            .lock()
            .unwrap()
            .insert(c.integ.id.clone(), s.clone());
        Ok(s.apply(req))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totp_matches_rfc_6238() {
        let hex = |b: [u8; 20]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        assert_eq!(
            hex(totp::sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        // RFC 6238 SHA-1 secret "12345678901234567890"; 8-digit codes 94287082 and 07081804.
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        assert_eq!(totp::generate(secret, 59_000).unwrap(), "287082");
        assert_eq!(totp::generate(secret, 1_111_111_109_000).unwrap(), "081804");
        assert!(totp::generate("123456", 0).is_none());
        assert!(totp::generate("GEZDGNBVGY3TQOJ1", 0).is_none());
    }

    #[test]
    fn session_from_login_body_or_cookies() {
        assert_eq!(
            session_from_login(&json!({ "sessionid": "abc" }), &[]),
            Some(Session::Header("abc".into()))
        );
        let set = vec![
            "X-OPENMEDIAVAULT-SESSIONID=s1".to_string(),
            "X-OPENMEDIAVAULT-LOGIN=l1".to_string(),
        ];
        assert_eq!(
            session_from_login(&json!({ "authenticated": true }), &set),
            Some(Session::Cookie(
                "X-OPENMEDIAVAULT-LOGIN=l1; X-OPENMEDIAVAULT-SESSIONID=s1".into()
            ))
        );
        assert_eq!(session_from_login(&json!({}), &[]), None);
    }

    #[test]
    fn maps_system_information() {
        let system = json!({ "response": {
            "version": "7.4.2-1 (Sandworm)", "cpuModelName": null, "cpuUtilization": 4.5,
            "memUsed": "1073741824", "memAvailable": "3221225472", "uptime": 86400,
            "loadAverage": { "1min": 0.1, "5min": 0.2, "15min": 0.3 },
            "rebootRequired": true, "availablePkgUpdates": 3
        }});
        let fs = json!({ "response": [
            { "devicename": "sda1", "used": "10 GiB", "available": 53687091200u64, "percentage": 17 }
        ]});
        let smart = json!({ "response": [
            { "devicename": "sda", "temperature": "34", "overallstatus": "GOOD" },
            { "devicename": "sdb", "temperature": "", "overallstatus": "BAD_SECTOR" }
        ]});
        let temp = json!({ "response": { "cputemp": 41.0 } });
        let h = map_system(&system, &fs, &smart, &temp).unwrap();
        assert_eq!(h.cpu_model_name, "Unknown CPU");
        assert_eq!(h.mem_used_in_bytes, Some(1073741824.0));
        assert_eq!(h.load_average.unwrap().fifteen, Some(0.3));
        assert_eq!(h.reboot_required, Some(true));
        assert_eq!(h.available_pkg_updates, Some(3));
        assert_eq!(h.cpu_temp, Some(41.0));
        assert_eq!(h.file_system[0].available, "53687091200");
        assert_eq!(h.smart[0].temperature, Some(34.0));
        assert_eq!(h.smart[0].healthy, Some(true));
        assert_eq!(h.smart[1].temperature, None);
        assert_eq!(h.smart[1].healthy, Some(false));
        // A disk without a SMART status has no verdict.
        let no_status = json!({ "response": [
            { "devicename": "sdc", "overallstatus": "" },
            { "devicename": "sdd" }
        ]});
        let h2 = map_system(&system, &fs, &no_status, &temp).unwrap();
        assert_eq!((h2.smart[0].healthy, h2.smart[1].healthy), (None, None));
        // Without the cputemp plugin there's no temperature.
        assert_eq!(
            map_system(&system, &fs, &smart, &Value::Null)
                .unwrap()
                .cpu_temp,
            None
        );
        assert!(map_system(&json!({}), &fs, &smart, &temp).is_err());
        // Readings OpenMediaVault leaves out are unavailable, not 0.
        let bare = json!({ "response": { "version": "7.4.2-1" } });
        let h = map_system(&bare, &fs, &smart, &temp).unwrap();
        assert_eq!(h.cpu_utilization, None);
        assert_eq!(
            (h.mem_used_in_bytes, h.mem_available_in_bytes),
            (None, None)
        );
        assert_eq!(h.uptime, None);
        assert!(h.load_average.is_none());
        assert_eq!((h.reboot_required, h.available_pkg_updates), (None, None));
    }
}
