//! Syncthing Relay: sessions, connections and traffic from the relay's status page, for the
//! stats widget. Ported from Homarr's stats/providers/syncthing-relay.ts.

use serde_json::Value;

use super::util::{bytes, num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("syncthingRelay", AdapterAuth::Static(HttpAuth::None));
    r.test.insert("syncthingRelay", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("syncthingRelay", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v: Value = c.json(c.get("/status")).await?;
    map(&v)
}

fn map(v: &Value) -> R<Vec<Stat>> {
    if !["numActiveSessions", "numConnections", "bytesProxied"]
        .iter()
        .all(|k| v[k].is_number())
    {
        return Err(Error::Parse("expected the relay's status".into()));
    }
    Ok(vec![
        stat("Active sessions", thousands(num(&v["numActiveSessions"]))),
        stat("Connections", thousands(num(&v["numConnections"]))),
        stat("Bytes proxied", bytes(num(&v["bytesProxied"]))),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_status() {
        let v = json!({ "numActiveSessions": 3, "numConnections": 12, "bytesProxied": 1536, "uptimeSeconds": 100 });
        let vals: Vec<_> = map(&v).unwrap().into_iter().map(|s| s.value).collect();
        assert_eq!(vals, ["3", "12", "1.5 KB"]);
        assert!(map(&json!({})).is_err());
    }
}
