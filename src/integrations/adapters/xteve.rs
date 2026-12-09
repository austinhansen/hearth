//! xTeVe: stream counts from its JSON API.
//! Ported from Homarr's stats/providers/xteve.ts. With a username and password it logs in
//! first and sends the token in the request body; without them it calls the API directly.

use serde_json::{Value, json};

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert("xteve", AdapterAuth::Dynamic(http_auth));
    r.test.insert("xteve", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("xteve", |c| Box::pin(stats(c)));
}

async fn login(c: &Ctx) -> R<Option<String>> {
    match (c.has_secret("username"), c.has_secret("password")) {
        (false, false) => return Ok(None),
        (true, true) => {}
        _ => return Err(Error::Unauthorized),
    }
    let body = json!({ "cmd": "login", "username": c.secret("username")?, "password": c.secret("password")? });
    let v: Value = c
        .json(c.post("/api/").json(&body))
        .await
        .map_err(|e| match e {
            Error::Connect | Error::Timeout | Error::Tls => e,
            _ => Error::Unauthorized,
        })?;
    if v["status"] != true {
        return Err(Error::Unauthorized);
    }
    v["token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .map(|t| Some(t.to_string()))
        .ok_or(Error::Unauthorized)
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let mut body = json!({ "cmd": "status" });
    if let Some(token) = login(&c).await? {
        body["token"] = token.into();
    }
    let v: Value = c.json(c.post("/api/").json(&body)).await?;
    map_stats(&v)
}

fn map_stats(v: &Value) -> R<Vec<Stat>> {
    if v["status"] != true {
        return Err(Error::Parse(
            v["err"].as_str().unwrap_or("status is not true").into(),
        ));
    }
    // xTeVe leaves out fields that are zero.
    let n = |k: &str| thousands(v[k].as_f64().unwrap_or(0.0));
    Ok(vec![
        stat("All streams", n("streams.all")),
        stat("Active streams", n("streams.active")),
        stat("XEPG streams", n("streams.xepg")),
    ])
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move {
        // xTeVe takes its token in the JSON body, which the request's author writes.
        match login(&c).await? {
            None => Ok(req),
            Some(_) => Err(Error::Other(
                "xTeVe sends its login token inside the request body, so the Custom API widget can only call it without a username and password.".into(),
            )),
        }
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn maps_status_with_missing_zeroes() {
        let v = json!({ "status": true, "streams.all": 1520, "streams.xepg": 300, "version.xteve": "2.2.0" });
        let s = super::map_stats(&v).unwrap();
        assert_eq!(s[0].value, "1,520");
        assert_eq!(s[1].value, "0");
        assert_eq!(s[2].value, "300");
        assert!(super::map_stats(&json!({ "status": false, "err": "no" })).is_err());
    }
}
