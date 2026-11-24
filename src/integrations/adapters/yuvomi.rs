//! Yuvomi: open tasks, urgent tasks and items left to buy.
//! Ported from Homarr's stats/providers/yuvomi.ts.

use reqwest::Method;
use serde_json::Value;

use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("yuvomi", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("yuvomi", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    // Top-level tasks that are neither done nor archived, as the token's user sees them.
    let tasks = c
        .authed(Method::GET, "/api/v1/tasks")?
        .query(&[("status", "open"), ("status", "in_progress")]);
    let shopping = c.authed(Method::GET, "/api/v1/shopping")?;
    let (tasks, shopping) = futures::try_join!(c.json::<Value>(tasks), c.json::<Value>(shopping))?;
    map_stats(&tasks, &shopping)
}

fn map_stats(tasks: &Value, shopping: &Value) -> R<Vec<Stat>> {
    let tasks = tasks["data"]
        .as_array()
        .ok_or_else(|| Error::Parse("no task list".into()))?;
    let lists = shopping["data"]
        .as_array()
        .ok_or_else(|| Error::Parse("no shopping lists".into()))?;
    let high = tasks
        .iter()
        .filter(|t| matches!(t["priority"].as_str(), Some("high" | "urgent")))
        .count();
    let to_buy: f64 = lists
        .iter()
        .map(|l| {
            (l["item_total"].as_f64().unwrap_or(0.0) - l["item_checked"].as_f64().unwrap_or(0.0))
                .max(0.0)
        })
        .sum();
    Ok(vec![
        stat("Open tasks", tasks.len()),
        stat("High priority tasks", high),
        stat("Items to buy", to_buy),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn counts_tasks_and_shopping() {
        let tasks = json!({ "data": [{ "priority": "low" }, { "priority": "high" }, { "priority": "urgent" }] });
        let shopping = json!({ "data": [{ "item_total": 5, "item_checked": 2 }, { "item_total": 3, "item_checked": null }, { "item_total": 1, "item_checked": 4 }] });
        let s = super::map_stats(&tasks, &shopping).unwrap();
        assert_eq!(s[0].value, "3");
        assert_eq!(s[1].value, "2");
        assert_eq!(s[2].value, "6");
    }
}
