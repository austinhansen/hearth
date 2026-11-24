//! The "indexerManager" widget: the indexers in Prowlarr or Jackett and whether they're
//! healthy, with a button to test them all. Ported from Homarr's widgets/src/indexer-manager
//! and api/src/router/widgets/indexer-manager.ts.

use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use serde_json::{Value, json};

use crate::integrations::{self, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("indexerManager", "Indexer manager status", "search")
            .describe("Status of your indexers")
            .integration_categories(&["indexerManager"])
            .size(2, 3)
            .min(1, 1)
            // Homarr doesn't poll this widget; it reloads after "Test all".
            .refresh(300)
            .opt(Opt::switch(
                "openIndexerSiteInNewTab",
                "Open indexer site in new tab",
                true,
            )),
    );
    r.data.insert("indexerManager", |c| Box::pin(data(c)));
    r.actions
        .insert("indexerManager", |c, p| Box::pin(action(c, p)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let out = c
        .each(
            &REGISTRY.indexers,
            "indexers",
            Duration::from_secs(60),
            |f, ctx| f(ctx),
        )
        .await;
    to_value(out)
}

/// "Test all": test every attached integration's indexers, as Homarr does. Like Homarr, it
/// needs permission to interact with all of them, and reports each integration's outcome.
async fn action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    if p["action"].as_str().unwrap_or("testAll") != "testAll" {
        return Err("Unknown action.".into());
    }
    let targets = c
        .integrations
        .iter()
        .map(|a| c.for_action(&a.id))
        .collect::<Result<Vec<_>, _>>()?;
    let runs = targets.into_iter().map(|a| async move {
        let error = match REGISTRY.indexers_test_all.get(a.kind.as_str()) {
            Some(f) => f(a.ctx.clone()).await.err().map(|e| e.to_string()),
            None => Some("This integration can't test its indexers.".into()),
        };
        integrations::invalidate(&a.id);
        json!({ "integrationId": a.id, "integrationName": a.name, "error": error })
    });
    Ok(json!({ "results": join_all(runs).await }))
}
