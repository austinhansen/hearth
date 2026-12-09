//! Unmanic: workers and pending tasks for the stats widget.
//! Ported from Homarr's stats/providers/unmanic.ts.

use serde_json::{Value, json};

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("unmanic", AdapterAuth::Static(HttpAuth::None));
    r.test.insert("unmanic", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("unmanic", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let workers: Value = c.json(c.get("/unmanic/api/v2/workers/status")).await?;
    let pending: Value = c
        .json(c.post("/unmanic/api/v2/pending/tasks").json(&json!({
            "start": 0, "length": 0, "search_value": "", "status": "all",
            "order_by": "priority", "order_direction": "desc", "library_ids": []
        })))
        .await?;
    map(&workers, &pending)
}

fn map(workers: &Value, pending: &Value) -> R<Vec<Stat>> {
    let list = workers["workers_status"]
        .as_array()
        .ok_or_else(|| Error::Parse("no worker status".into()))?;
    let total = pending["recordsTotal"]
        .as_u64()
        .ok_or_else(|| Error::Parse("no pending count".into()))?;
    let active = list.iter().filter(|w| w["idle"] == false).count();
    Ok(vec![
        stat("Active workers", thousands(active as f64)),
        stat("Total workers", thousands(list.len() as f64)),
        stat("Pending records", thousands(total as f64)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_workers() {
        let w =
            json!({ "workers_status": [{ "idle": true }, { "idle": false }, { "idle": false }] });
        let vals: Vec<_> = map(&w, &json!({ "recordsTotal": 1234 }))
            .unwrap()
            .into_iter()
            .map(|s| s.value)
            .collect();
        assert_eq!(vals, ["2", "3", "1,234"]);
    }
}
