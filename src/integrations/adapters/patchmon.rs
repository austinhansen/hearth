//! PatchMon: host patch status (hosts needing updates, security updates, OS spread).
//! Ported from Homarr's patchmon/patchmon-integration.ts and patchmon-types.ts.
//!
//! Basic auth with the API key as the user and the API secret as the password.

use reqwest::Method;
use serde_json::{Value, json};

use super::util::{num, opt_text, text, thousands};
use crate::integrations::*;

const STATS: &str = "/api/v1/gethomepage/stats";

pub fn register(r: &mut Registry) {
    r.test.insert("patchmon", |c| Box::pin(test(c)));
    r.extra
        .insert(("patchmon", "stats"), |c, _| Box::pin(stats_json(c)));
    r.stats.insert("patchmon", |c| Box::pin(stats(c)));
}

async fn fetch(c: &Ctx) -> R<Value> {
    let req = c
        .authed(Method::GET, STATS)?
        .timeout(std::time::Duration::from_secs(10));
    let v: Value = c.json(req).await?;
    map_stats(&v)
}

async fn test(c: Ctx) -> R<()> {
    fetch(&c).await.map(|_| ())
}

const NUMBERS: &[(&str, &str)] = &[
    ("total_hosts", "totalHosts"),
    ("hosts_needing_updates", "hostsNeedingUpdates"),
    ("security_updates", "securityUpdates"),
    ("up_to_date_hosts", "upToDateHosts"),
    ("hosts_with_security_updates", "hostsWithSecurityUpdates"),
    ("recent_updates_24h", "recentUpdates24h"),
    ("total_outdated_packages", "totalOutdatedPackages"),
    ("total_repos", "totalRepos"),
];

/// PatchMon's snake_case stats to Homarr's `PatchMonStats`, OS distribution largest first.
pub fn map_stats(v: &Value) -> R<Value> {
    let mut out = serde_json::Map::new();
    for (from, to) in NUMBERS {
        let n = v[*from]
            .as_f64()
            .ok_or_else(|| Error::Parse("Invalid PatchMon stats response".into()))?;
        out.insert(to.to_string(), json!(n));
    }
    if !v["last_updated"].is_string() {
        return Err(Error::Parse("Invalid PatchMon stats response".into()));
    }
    out.insert("lastUpdated".into(), json!(text(&v["last_updated"])));
    let mut os: Vec<Value> = v["os_distribution"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| {
            json!({
                "name": text(&e["name"]),
                "count": num(&e["count"]),
                "osType": opt_text(&e["os_type"]),
                "osVersion": opt_text(&e["os_version"]),
            })
        })
        .collect();
    os.sort_by(|a, b| num(&b["count"]).total_cmp(&num(&a["count"])));
    out.insert("osDistribution".into(), Value::Array(os));
    Ok(Value::Object(out))
}

async fn stats_json(c: Ctx) -> R<Value> {
    fetch(&c).await
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let s = fetch(&c).await?;
    let n = |k: &str| thousands(num(&s[k]));
    Ok(vec![
        stat("Hosts", n("totalHosts")),
        stat("Hosts needing updates", n("hostsNeedingUpdates")),
        stat("Security updates", n("securityUpdates")),
        stat("Outdated packages", n("totalOutdatedPackages")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_stats() {
        let v = json!({
            "total_hosts": 12, "hosts_needing_updates": 4, "security_updates": 7, "up_to_date_hosts": 8,
            "hosts_with_security_updates": 2, "recent_updates_24h": 15, "total_outdated_packages": 42,
            "total_repos": 6, "last_updated": "2025-01-15T10:30:00.000Z",
            "os_distribution": [
                { "name": "Debian", "count": 3, "os_type": "debian", "os_version": "12" },
                { "name": "Ubuntu", "count": 9, "os_type": "ubuntu" }
            ]
        });
        let s = map_stats(&v).unwrap();
        assert_eq!(s["totalHosts"], 12.0);
        assert_eq!(s["hostsWithSecurityUpdates"], 2.0);
        assert_eq!(s["lastUpdated"], "2025-01-15T10:30:00.000Z");
        assert_eq!(s["osDistribution"][0]["name"], "Ubuntu");
        assert_eq!(s["osDistribution"][0]["osVersion"], Value::Null);
        assert_eq!(s["osDistribution"][1]["osVersion"], "12");
    }

    #[test]
    fn rejects_other_json() {
        assert!(map_stats(&json!({ "hello": "world" })).is_err());
    }

    #[test]
    fn os_distribution_defaults_to_empty() {
        let mut v = json!({ "last_updated": "x" });
        for (k, _) in NUMBERS {
            v[*k] = json!(0);
        }
        assert_eq!(map_stats(&v).unwrap()["osDistribution"], json!([]));
    }
}
