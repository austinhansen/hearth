//! The "archiveTeamWarrior" widget: the Warrior's project, status, bandwidth and jobs.

use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use serde_json::{Value, json};

use crate::integrations::{self, REGISTRY};
use crate::widgets::{
    IntegrationRef, Opt, PerIntegration, Registry, WidgetCtx, WidgetDef, to_value,
};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("archiveTeamWarrior", "ArchiveTeam Warrior", "disk")
            .describe("ArchiveTeam Warrior status, project and archiving jobs.")
            .integrations(&["archiveTeamWarrior"])
            .max_integrations(1)
            .size(1, 1)
            .refresh(30)
            .opt(Opt::switch(
                "showBroadcastMessage",
                "Show broadcast messages",
                true,
            )),
    );
    r.data.insert("archiveTeamWarrior", |c| Box::pin(data(c)));
}

/// Like `WidgetCtx::each`, for an integration-specific `extra` capability: run it on every
/// attached integration at once, cached per integration and arguments.
pub async fn each_extra(
    c: &WidgetCtx,
    name: &'static str,
    args: Value,
    ttl: Duration,
) -> Vec<PerIntegration<Value>> {
    let futs = c.integrations.iter().map(|a| {
        let r = IntegrationRef {
            id: a.id.clone(),
            name: a.name.clone(),
            kind: a.kind.clone(),
            interact: a.interact,
        };
        let f = REGISTRY.extra.get(&(a.kind.as_str(), name)).copied();
        let ctx = a.ctx.clone();
        let key = format!("{}:extra:{name}:{args}", a.id);
        let args = args.clone();
        async move {
            let Some(f) = f else {
                return PerIntegration {
                    integration: r,
                    data: None,
                    error: Some("This integration can't show this widget.".into()),
                };
            };
            match integrations::cached(key, ttl, f(ctx, args)).await {
                Ok(d) => PerIntegration {
                    integration: r,
                    data: Some(d),
                    error: None,
                },
                Err(e) => PerIntegration {
                    integration: r,
                    data: None,
                    error: Some(e.to_string()),
                },
            }
        }
    });
    join_all(futs).await
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    // Collecting a snapshot takes a few seconds; share it between viewers for a while.
    to_value(each_extra(&c, "status", json!({}), Duration::from_secs(20)).await)
}
