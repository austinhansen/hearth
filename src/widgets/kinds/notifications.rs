//! The "notifications" widget: recent notifications from ntfy, Gotify, Nextcloud, Home
//! Assistant and friends, newest first. Gotify messages can be deleted and Home Assistant
//! notifications dismissed by people allowed to interact.
//! Ported from Homarr's widgets/src/notifications and api/router/widgets/notifications.ts.
//!
//! The refresh button sends `{ refresh: true }`. Every successful action drops the cached
//! results of the item's integrations, so the next load asks the services again. Anyone who
//! can see the board may refresh, at most once every five seconds per integration, as in Homarr.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::integrations::{self, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("notifications", "Notifications", "bell")
            .describe("Display notification history from an integration.")
            .integration_categories(&["notifications"])
            .size(2, 2)
            .min(1, 1)
            .refresh(60)
            .opt(Opt::switch("hideLogos", "Hide logos", false))
            .opt(Opt::select(
                "messageFormat",
                "Message format",
                "auto",
                &[
                    ("auto", "Automatic"),
                    ("plain", "Plain text"),
                    ("markdown", "Markdown"),
                    ("html", "HTML"),
                ],
            )),
    );
    r.data.insert("notifications", |c| Box::pin(data(c)));
    r.actions
        .insert("notifications", |c, p| Box::pin(action(c, p)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(
        c.each(
            &REGISTRY.notifications,
            "notifications",
            Duration::from_secs(30),
            |f, ctx| f(ctx),
        )
        .await,
    )
}

/// The shortest time between two forced refreshes of one integration.
const FORCED_REFRESH_MIN_INTERVAL: Duration = Duration::from_secs(5);

/// When each integration was last refreshed on request.
static FORCED: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);

/// May these integrations be refreshed now? If so, remember that they were.
fn allow_forced_refresh(last: &mut HashMap<String, Instant>, ids: &[&str], now: Instant) -> bool {
    let recent = |id: &&str| {
        last.get(*id)
            .is_some_and(|t| now.duration_since(*t) < FORCED_REFRESH_MIN_INTERVAL)
    };
    if ids.iter().any(recent) {
        return false;
    }
    last.retain(|_, t| now.duration_since(*t) < FORCED_REFRESH_MIN_INTERVAL);
    for id in ids {
        last.insert(id.to_string(), now);
    }
    true
}

/// `{ integrationId, notificationId }`: delete (Gotify) or dismiss (Home Assistant) one
/// notification, through the adapter's `deleteNotification` or `dismissNotification` extra.
/// `{ refresh: true }`: fetch fresh notifications on the next load.
async fn action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    if p["refresh"] == true {
        let ids: Vec<&str> = c.integrations.iter().map(|a| a.id.as_str()).collect();
        if !allow_forced_refresh(&mut FORCED.lock().unwrap(), &ids, Instant::now()) {
            return Err(
                "The notifications were refreshed a moment ago. Try again in a few seconds.".into(),
            );
        }
        return Ok(json!({ "ok": true }));
    }
    let integration = p["integrationId"]
        .as_str()
        .ok_or("Say which integration.")?;
    let id = p["notificationId"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 512)
        .ok_or("Say which notification.")?;
    let a = c.for_action(integration)?;
    let f = REGISTRY
        .extra
        .iter()
        .find(|((kind, name), _)| {
            *kind == a.kind && (*name == "deleteNotification" || *name == "dismissNotification")
        })
        .map(|(_, f)| f)
        .ok_or("This integration can't delete notifications.")?;
    f(a.ctx.clone(), json!({ "id": id }))
        .await
        .map_err(|e| e.to_string())?;
    integrations::invalidate(&a.id);
    Ok(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forced_refreshes_are_spaced_per_integration() {
        let mut last = HashMap::new();
        let t0 = Instant::now();
        assert!(allow_forced_refresh(&mut last, &["gotify", "ntfy"], t0));
        // Again within five seconds, for either integration: refused.
        let soon = t0 + Duration::from_secs(2);
        assert!(!allow_forced_refresh(&mut last, &["gotify"], soon));
        assert!(!allow_forced_refresh(&mut last, &["ntfy", "other"], soon));
        // A refusal doesn't count as a refresh, and other integrations aren't held up.
        assert!(!last.contains_key("other"));
        assert!(allow_forced_refresh(&mut last, &["other"], soon));
        // Five seconds on, allowed again.
        assert!(allow_forced_refresh(
            &mut last,
            &["gotify", "ntfy"],
            t0 + FORCED_REFRESH_MIN_INTERVAL
        ));
    }
}
