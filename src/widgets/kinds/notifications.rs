//! The "notifications" widget: recent notifications from ntfy, Gotify, Nextcloud, Home
//! Assistant and friends, newest first. Gotify messages can be deleted and Home Assistant
//! notifications dismissed by people allowed to interact.
//! Ported from Homarr's widgets/src/notifications and api/router/widgets/notifications.ts.

use std::sync::Arc;
use std::time::Duration;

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

/// `{ integrationId, notificationId }`: delete (Gotify) or dismiss (Home Assistant) one
/// notification, through the adapter's `deleteNotification` or `dismissNotification` extra.
async fn action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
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
