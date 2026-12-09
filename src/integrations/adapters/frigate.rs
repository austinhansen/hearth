//! Frigate: cameras, uptime and version.
//! Ported from Homarr's stats/providers/frigate.ts. Frigate's authenticated port only takes
//! credentials over HTTPS: log in for the `frigate_token` cookie, check the profile belongs
//! to that admin user, then send the token as a bearer token.

use reqwest::header::SET_COOKIE;
use serde_json::{Value, json};

use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("frigate", AdapterAuth::Dynamic(http_auth));
    r.test.insert("frigate", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("frigate", |c| Box::pin(stats(c)));
}

fn auth_failed(step: &str) -> Error {
    Error::Other(format!(
        "Frigate refused the login ({step}). Check the username and password, and that the user is an admin."
    ))
}

/// The `frigate_token` from Set-Cookie headers, if exactly one well-formed JWT is there.
fn token_from_cookies<'a>(cookies: impl Iterator<Item = &'a str>) -> Option<String> {
    let tokens: Vec<&str> = cookies
        .filter_map(|c| c.strip_prefix("frigate_token="))
        .collect();
    let [cookie] = tokens.as_slice() else {
        return None;
    };
    let token = cookie.split(';').next()?;
    let parts: Vec<&str> = token.split('.').collect();
    let jwt_like = parts.len() == 3
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
    (jwt_like && token.len() <= 4096).then(|| token.to_string())
}

fn profile_matches(profile: &Value, username: &str) -> bool {
    profile["username"] == username
        && profile["role"] == "admin"
        && profile["allowed_cameras"].is_array()
}

async fn token(c: &Ctx) -> R<String> {
    if !c.integ.url.to_ascii_lowercase().starts_with("https://") {
        return Err(Error::Other(
            "Frigate needs an https:// address so the password isn't sent in the clear.".into(),
        ));
    }
    let (user, password) = (c.secret("username")?, c.secret("password")?);
    let res = c
        .post("/api/login")
        .json(&json!({ "user": user, "password": password }))
        .send()
        .await?;
    if res.status() != reqwest::StatusCode::OK {
        return Err(auth_failed("login"));
    }
    let cookies = res
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .filter_map(|h| h.to_str().ok());
    let token = token_from_cookies(cookies).ok_or_else(|| auth_failed("cookie"))?;
    let profile: Value = c
        .json(c.get("/api/profile").bearer_auth(&token))
        .await
        .map_err(|_| auth_failed("profile"))?;
    if !profile_matches(&profile, user) {
        return Err(auth_failed("profile mismatch"));
    }
    Ok(token)
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let token = token(&c).await?;
    let v: Value = c.json(c.get("/api/stats").bearer_auth(token)).await?;
    map_stats(&v)
}

fn uptime(secs: f64) -> String {
    let s = secs as u64;
    let (d, h, m) = (s / 86_400, s % 86_400 / 3600, s % 3600 / 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

fn map_stats(v: &Value) -> R<Vec<Stat>> {
    let service = &v["service"];
    let up = service["uptime"]
        .as_f64()
        .filter(|n| *n >= 0.0)
        .ok_or_else(|| Error::Parse("no uptime".into()))?;
    let version = service["version"]
        .as_str()
        .ok_or_else(|| Error::Parse("no version".into()))?;
    let cameras = v["cameras"].as_object().map_or(0, |m| m.len());
    Ok(vec![
        stat("Cameras", cameras),
        stat("Uptime", uptime(up)),
        stat("Version", version),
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
        let v = json!({
            "cameras": { "front": { "camera_fps": 5.0 }, "garage": { "camera_fps": 5.0 } },
            "service": { "uptime": 93784, "version": "0.15.1-abc" }
        });
        let s = super::map_stats(&v).unwrap();
        assert_eq!(s[0].value, "2");
        assert_eq!(s[1].value, "1d 2h");
        assert_eq!(s[2].value, "0.15.1-abc");
    }

    #[test]
    fn reads_one_token_cookie() {
        let ok = ["frigate_token=aaa.bbb.c-c_c; Path=/; HttpOnly", "other=1"];
        assert_eq!(
            super::token_from_cookies(ok.into_iter()).as_deref(),
            Some("aaa.bbb.c-c_c")
        );
        let two = ["frigate_token=a.b.c", "frigate_token=d.e.f"];
        assert!(super::token_from_cookies(two.into_iter()).is_none());
        assert!(super::token_from_cookies(["frigate_token=not-a-jwt"].into_iter()).is_none());
    }

    #[test]
    fn profile_must_be_this_admin() {
        let p = json!({ "username": "admin", "role": "admin", "allowed_cameras": [] });
        assert!(super::profile_matches(&p, "admin"));
        assert!(!super::profile_matches(&p, "someone"));
        assert!(!super::profile_matches(
            &json!({ "username": "admin", "role": "viewer", "allowed_cameras": [] }),
            "admin"
        ));
    }
}
