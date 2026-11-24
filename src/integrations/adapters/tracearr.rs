//! Tracearr: stats, active streams, rule violations and recent activity for the "tracearr"
//! widget, plus a connection test and headline stats. Ported from Homarr's
//! tracearr/tracearr-integration.ts.
//!
//! The dashboard (`extra` "dashboard") keeps Tracearr's own field names, as Homarr's widget
//! reads them: `{ stats, streams: { data, summary }, violations, recentActivity }`. Avatars and
//! posters need the API key, and Homarr proxies them; Hearth inlines them as data URLs.

use futures::future::join_all;
use reqwest::Method;
use serde_json::{Value, json};

use super::plex::data_url;
use super::util::{num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("tracearr", |c| Box::pin(test(c)));
    r.extra
        .insert(("tracearr", "dashboard"), |c, _| Box::pin(dashboard(c)));
    r.stats.insert("tracearr", |c| Box::pin(stats(c)));
}

async fn get(c: &Ctx, path: &str, query: &[(&str, &str)]) -> R<Value> {
    c.json(c.authed(Method::GET, path)?.query(query)).await
}

async fn test(c: Ctx) -> R<()> {
    get(&c, "/api/v1/public/health", &[]).await.map(|_| ())
}

/// Image references to fetch: a JSON pointer into the dashboard and the URL or path there.
fn image_refs(d: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut add = |ptr: String, v: &Value| {
        if let Some(s) = v.as_str().filter(|s| !s.is_empty()) {
            out.push((ptr, s.to_string()));
        }
    };
    for (i, s) in d["streams"]["data"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        add(
            format!("/streams/data/{i}/userAvatarUrl"),
            &s["userAvatarUrl"],
        );
        add(format!("/streams/data/{i}/posterUrl"), &s["posterUrl"]);
    }
    for key in ["violations", "recentActivity"] {
        for (i, s) in d[key]["data"].as_array().into_iter().flatten().enumerate() {
            add(
                format!("/{key}/data/{i}/user/avatarUrl"),
                &s["user"]["avatarUrl"],
            );
        }
    }
    out
}

/// Drop the `fallback` parameter Tracearr adds to image URLs (Homarr does the same).
fn clean_image_url(url: &str) -> String {
    let mut out = url.to_string();
    for sep in ['&', '?'] {
        if let Some(start) = out.find(&format!("{sep}fallback=")) {
            let end = out[start + 1..]
                .find('&')
                .map_or(out.len(), |e| start + 1 + e);
            let keep_sep = if end < out.len() {
                sep.to_string()
            } else {
                String::new()
            };
            let rest = if end < out.len() {
                out[end + 1..].to_string()
            } else {
                String::new()
            };
            out = format!("{}{keep_sep}{rest}", &out[..start]);
        }
    }
    out
}

async fn inline(c: &Ctx, url: &str) -> Option<String> {
    let url = clean_image_url(url);
    let absolute = url.starts_with("http://") || url.starts_with("https://");
    let req = if absolute {
        // Send the key only to Tracearr itself.
        let own = url.starts_with(c.integ.url.trim_end_matches('/'));
        let r = c.client.get(&url);
        if own {
            r.bearer_auth(c.secret("apiKey").ok()?)
        } else {
            r
        }
    } else {
        c.authed(Method::GET, &format!("/{}", url.trim_start_matches('/')))
            .ok()?
    };
    data_url(req, 256 * 1024).await
}

async fn dashboard(c: Ctx) -> R<Value> {
    let (stats, streams) = tokio::try_join!(
        get(&c, "/api/v1/public/stats", &[]),
        get(&c, "/api/v1/public/streams", &[])
    )?;
    // Violations and history are optional; a failure there leaves the rest of the dashboard.
    let (violations, history) = tokio::join!(
        get(
            &c,
            "/api/v1/public/violations",
            &[("page", "1"), ("pageSize", "5")]
        ),
        get(
            &c,
            "/api/v1/public/history",
            &[("page", "1"), ("pageSize", "10")]
        ),
    );
    let mut d = json!({
        "stats": stats,
        "streams": streams,
        "violations": violations.ok(),
        "recentActivity": history.ok(),
    });
    let refs = image_refs(&d);
    let images = join_all(refs.iter().map(|(_, url)| inline(&c, url))).await;
    for ((ptr, _), img) in refs.iter().zip(images) {
        if let Some(slot) = d.pointer_mut(ptr) {
            *slot = img.map_or(Value::Null, Value::String);
        }
    }
    Ok(d)
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let s = get(&c, "/api/v1/public/stats", &[]).await?;
    Ok(vec![
        stat("Streams", thousands(num(&s["activeStreams"]))),
        stat("Users", thousands(num(&s["totalUsers"]))),
        stat("Sessions", thousands(num(&s["totalSessions"]))),
        stat("Violations", thousands(num(&s["recentViolations"]))),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_images() {
        let d = json!({
            "stats": { "activeStreams": 1 },
            "streams": { "data": [{ "id": "s", "userAvatarUrl": "/api/v1/images/proxy?url=x&fallback=avatar", "posterUrl": null }], "summary": {} },
            "violations": { "data": [{ "id": "v", "user": { "avatarUrl": "https://plex.tv/a.png" } }] },
            "recentActivity": null
        });
        let refs = image_refs(&d);
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].0, "/streams/data/0/userAvatarUrl");
        assert_eq!(refs[1].0, "/violations/data/0/user/avatarUrl");
    }

    #[test]
    fn cleans_fallback() {
        assert_eq!(clean_image_url("/img?url=x&fallback=avatar"), "/img?url=x");
        assert_eq!(clean_image_url("/img?fallback=avatar&url=x"), "/img?url=x");
        assert_eq!(
            clean_image_url("/img?url=x&fallback=a&w=1"),
            "/img?url=x&w=1"
        );
        assert_eq!(clean_image_url("/img?url=x"), "/img?url=x");
    }
}
