//! Plant-it: plants, species, photos and diary events.
//! Ported from Homarr's stats/providers/plantit.ts. Logs in with a username and password
//! for a JWT on every call, as Homarr does.

use serde_json::{Value, json};

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("plantit", AdapterAuth::Dynamic(http_auth));
    r.test.insert("plantit", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("plantit", |c| Box::pin(stats(c)));
}

async fn token(c: &Ctx) -> R<String> {
    let body = json!({ "username": c.secret("username")?, "password": c.secret("password")? });
    let login: Value = c
        .json(c.post("/api/authentication/login").json(&body))
        .await
        .map_err(|e| match e {
            Error::Connect | Error::Timeout | Error::Tls => e,
            _ => Error::Unauthorized,
        })?;
    login["jwt"]["value"]
        .as_str()
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .ok_or(Error::Unauthorized)
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let jwt = token(&c).await?;
    let v: Value = c.json(c.get("/api/stats").bearer_auth(jwt)).await?;
    map_stats(&v)
}

fn map_stats(v: &Value) -> R<Vec<Stat>> {
    let n = |k: &str| {
        v[k].as_f64()
            .filter(|n| *n >= 0.0)
            .map(thousands)
            .ok_or_else(|| Error::Parse(format!("no {k}")))
    };
    Ok(vec![
        stat("Plants", n("plantCount")?),
        stat("Species", n("botanicalInfoCount")?),
        stat("Photos", n("imageCount")?),
        stat("Events", n("diaryEntryCount")?),
    ])
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move { Ok(req.bearer_auth(token(&c).await?)) })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn maps_stats() {
        let v = json!({ "diaryEntryCount": 3021, "plantCount": 54, "imageCount": 410, "botanicalInfoCount": 38 });
        let s = super::map_stats(&v).unwrap();
        assert_eq!(s[0].value, "54");
        assert_eq!(s[1].value, "38");
        assert_eq!(s[3].value, "3,021");
    }
}
