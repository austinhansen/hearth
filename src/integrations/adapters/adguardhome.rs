//! AdGuard Home: blocking summary and protection on/off.
//! Ported from Homarr's adguard-home/adguard-home-integration.ts.
//!
//! Every call uses HTTP basic auth with the AdGuard Home username and password.

use reqwest::RequestBuilder;
use serde_json::{Value, json};

use super::util::{num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("adGuardHome", |c| Box::pin(test(c)));
    r.dns_summary
        .insert("adGuardHome", |c| Box::pin(summary(c)));
    r.dns_toggle
        .insert("adGuardHome", |c, t| Box::pin(toggle(c, t)));
    r.stats.insert("adGuardHome", |c| Box::pin(stats(c)));
}

fn auth(c: &Ctx, req: RequestBuilder) -> R<RequestBuilder> {
    Ok(req.basic_auth(c.secret("username")?, Some(c.secret("password")?)))
}

async fn get(c: &Ctx, path: &str) -> R<Value> {
    c.json(auth(c, c.get(path))?).await
}

async fn test(c: Ctx) -> R<()> {
    let v = get(&c, "/control/status").await?;
    if v.is_object() {
        Ok(())
    } else {
        Err(Error::Parse("expected an object".into()))
    }
}

async fn summary(c: Ctx) -> R<DnsHoleSummary> {
    let (stats, status, filtering) = tokio::try_join!(
        get(&c, "/control/stats"),
        get(&c, "/control/status"),
        get(&c, "/control/filtering/status")
    )?;
    map_summary(&stats, &status, &filtering)
}

/// Today's numbers: with daily stats, the last day; with hourly stats, the sum of the hours.
fn map_summary(stats: &Value, status: &Value, filtering: &Value) -> R<DnsHoleSummary> {
    let series = |k: &str| -> R<Vec<f64>> {
        Ok(stats[k]
            .as_array()
            .ok_or_else(|| Error::Parse(format!("stats without {k}")))?
            .iter()
            .map(num)
            .collect())
    };
    let today = |s: Vec<f64>| {
        if stats["time_units"] == "days" {
            s.last().copied().unwrap_or(0.0)
        } else {
            s.iter().sum()
        }
    };
    let blocked = today(series("blocked_filtering")?);
    let queries = today(series("dns_queries")?);
    let enabled = status["protection_enabled"]
        .as_bool()
        .ok_or_else(|| Error::Parse("status without protection_enabled".into()))?;
    let domains: f64 = filtering["filters"]
        .as_array()
        .map(|f| {
            f.iter()
                .filter(|f| f["enabled"] == true)
                .map(|f| num(&f["rules_count"]))
                .sum()
        })
        .unwrap_or(0.0);
    Ok(DnsHoleSummary {
        status: Some(if enabled { "enabled" } else { "disabled" }.into()),
        domains_being_blocked: domains,
        ads_blocked_today: blocked,
        ads_blocked_today_percentage: if queries > 0.0 {
            blocked / queries * 100.0
        } else {
            0.0
        },
        dns_queries_today: queries,
    })
}

async fn toggle(c: Ctx, t: DnsToggle) -> R<()> {
    let body = match t {
        DnsToggle::Enable => json!({ "enabled": true }),
        // AdGuard Home takes the duration in milliseconds; 0 means until re-enabled.
        DnsToggle::Disable { duration } => {
            json!({ "enabled": false, "duration": duration.unwrap_or(0) * 1000 })
        }
    };
    c.ok(auth(&c, c.post("/control/protection").json(&body))?)
        .await
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let s = summary(c).await?;
    Ok(vec![
        stat("Queries today", thousands(s.dns_queries_today)),
        stat("Blocked today", thousands(s.ads_blocked_today)),
        stat("Blocked", format!("{:.1}%", s.ads_blocked_today_percentage)),
        stat("Blocked domains", thousands(s.domains_being_blocked)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(on: bool) -> Value {
        json!({ "version": "v0.107.0", "language": "en", "dns_addresses": [], "dns_port": 53, "http_port": 80,
                "protection_enabled": on, "dhcp_available": false, "running": true })
    }

    #[test]
    fn hourly_stats_are_summed() {
        let stats = json!({ "time_units": "hours", "dns_queries": [10, 20, 30], "blocked_filtering": [1, 2, 3] });
        let filtering = json!({ "filters": [
            { "url": "a", "name": "A", "id": 1, "rules_count": 1000, "enabled": true },
            { "url": "b", "name": "B", "id": 2, "rules_count": 500, "enabled": false }
        ]});
        let s = map_summary(&stats, &status(true), &filtering).unwrap();
        assert_eq!(s.dns_queries_today, 60.0);
        assert_eq!(s.ads_blocked_today, 6.0);
        assert_eq!(s.ads_blocked_today_percentage, 10.0);
        assert_eq!(s.domains_being_blocked, 1000.0);
        assert_eq!(s.status.as_deref(), Some("enabled"));
    }

    #[test]
    fn daily_stats_use_the_last_day() {
        let stats =
            json!({ "time_units": "days", "dns_queries": [100, 40], "blocked_filtering": [9, 0] });
        let s = map_summary(&stats, &status(false), &json!({ "filters": null })).unwrap();
        assert_eq!(s.dns_queries_today, 40.0);
        assert_eq!(s.ads_blocked_today, 0.0);
        assert_eq!(s.domains_being_blocked, 0.0);
        assert_eq!(s.status.as_deref(), Some("disabled"));
    }
}
