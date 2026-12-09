//! Homebox: inventory statistics for the stats widget.
//! Ported from Homarr's stats/providers/homebox.ts. Authenticates with an API key as a bearer
//! token, or logs in with a username and password and uses the session token it returns.

use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("homebox", AdapterAuth::Dynamic(http_auth));
    r.test.insert("homebox", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("homebox", |c| Box::pin(stats(c)));
}

/// The Authorization header value to send.
async fn authorization(c: &Ctx) -> R<String> {
    if c.has_secret("apiKey") {
        return Ok(format!("Bearer {}", c.secret("apiKey")?));
    }
    let form = [
        ("username", c.secret("username")?),
        ("password", c.secret("password")?),
    ];
    let login: Value = c
        .json(c.post("/api/v1/users/login").form(&form))
        .await
        .map_err(|e| match e {
            Error::Connect | Error::Timeout | Error::Tls => e,
            _ => Error::Unauthorized,
        })?;
    // Homebox's token already carries its "Bearer " prefix.
    login["token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .ok_or(Error::Unauthorized)
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let auth = authorization(&c).await?;
    let stats: Value = c
        .json(
            c.get("/api/v1/groups/statistics")
                .header("Authorization", &auth),
        )
        .await?;
    let group: Value = c
        .json(c.get("/api/v1/groups").header("Authorization", &auth))
        .await?;
    map_stats(&stats, &group)
}

fn map_stats(s: &Value, group: &Value) -> R<Vec<Stat>> {
    let n = |k: &str| {
        s[k].as_f64()
            .filter(|n| *n >= 0.0)
            .ok_or_else(|| Error::Parse(format!("no {k}")))
    };
    // Newer versions renamed labels to tags.
    let labels = s["totalLabels"]
        .as_f64()
        .or_else(|| s["totalTags"].as_f64())
        .ok_or_else(|| Error::Parse("no label count".into()))?;
    let currency = group["currency"]
        .as_str()
        .filter(|c| !c.is_empty())
        .ok_or_else(|| Error::Parse("no currency".into()))?;
    let price = n("totalItemPrice")?;
    Ok(vec![
        stat("Items", thousands(n("totalItems")?)),
        stat("Locations", thousands(n("totalLocations")?)),
        stat("Labels", thousands(labels)),
        stat("Items with warranty", thousands(n("totalWithWarranty")?)),
        stat("Total value", format!("{currency} {price}")),
        stat("Users", thousands(n("totalUsers")?)),
    ])
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move { Ok(req.header("Authorization", authorization(&c).await?)) })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn maps_group_statistics() {
        let s = json!({
            "totalItems": 1200, "totalLocations": 14, "totalTags": 22, "totalWithWarranty": 7,
            "totalItemPrice": 1534.5, "totalUsers": 2
        });
        let out = super::map_stats(&s, &json!({ "currency": "EUR" })).unwrap();
        assert_eq!(out[0].value, "1,200");
        assert_eq!(out[2].value, "22");
        assert_eq!(out[4].value, "EUR 1534.5");
        assert!(
            super::map_stats(&json!({ "totalItems": 1 }), &json!({ "currency": "EUR" })).is_err()
        );
    }
}
