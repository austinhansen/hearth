//! Maintainerr: what its cleanup rules have handled and the storage they can reclaim. Ported
//! from Homarr's stats/providers/maintainerr.ts (no credentials); the test fetches the same
//! numbers, as Homarr's does.

use serde_json::Value;

use super::util::{bytes, num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("maintainerr", AdapterAuth::Static(HttpAuth::None));
    r.test.insert("maintainerr", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("maintainerr", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    map(&c.json(c.get("/api/storage-metrics")).await?)
}

fn map(v: &Value) -> R<Vec<Stat>> {
    let t = &v["cleanupTotals"];
    if !t["itemsHandled"].is_number() || !v["collectionSummary"]["activeSizeBytes"].is_number() {
        return Err(Error::Parse(
            "expected cleanupTotals and collectionSummary".into(),
        ));
    }
    Ok(vec![
        stat("Items handled", thousands(num(&t["itemsHandled"]))),
        stat("Episodes handled", thousands(num(&t["episodesHandled"]))),
        stat("Movies handled", thousands(num(&t["moviesHandled"]))),
        stat(
            "Reclaimable storage",
            bytes(num(&v["collectionSummary"]["activeSizeBytes"])),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn maps() {
        let v = json!({
            "cleanupTotals": { "itemsHandled": 1500, "episodesHandled": 1400, "moviesHandled": 100 },
            "collectionSummary": { "activeSizeBytes": 2_199_023_255_552u64 }
        });
        let s = map(&v).unwrap();
        assert_eq!(s[0].value, "1,500");
        assert_eq!(s[3].value, "2.0 TB");
    }
}
