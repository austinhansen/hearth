//! The "bazarr" widget: missing subtitles and health from one Bazarr. Ported from Homarr's
//! widgets/src/bazarr and api/src/router/widgets/bazarr.ts.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::{self, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("bazarr", "Bazarr", "info")
            .describe("Overview of missing subtitles and health status from your Bazarr instance")
            .integrations(&["bazarr"])
            .max_integrations(1)
            .size(2, 2)
            .min(1, 1)
            .refresh(60)
            .opt(
                Opt::switch("showMissingEpisodes", "Show missing episodes", true)
                    .help("Display the number of episodes with missing subtitles"),
            )
            .opt(
                Opt::switch("showMissingMovies", "Show missing movies", true)
                    .help("Display the number of movies with missing subtitles"),
            )
            .opt(
                Opt::switch("showProviderIssues", "Show provider issues", true)
                    .help("Display the number of subtitle providers with issues"),
            )
            .opt(
                Opt::switch("showHealthIssues", "Show health issues", true)
                    .help("Display the number of Bazarr health issues"),
            ),
    );
    r.data.insert("bazarr", |c| Box::pin(data(c)));
}

/// The badges of the (single) attached Bazarr: `{ integration, data | error }`, or null.
async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let Some(a) = c.integrations.first() else {
        return Ok(Value::Null);
    };
    let integration = json!({ "id": a.id, "name": a.name, "kind": a.kind, "interact": a.interact });
    let Some(f) = REGISTRY
        .extra
        .get(&("bazarr", "badges"))
        .filter(|_| a.kind == "bazarr")
    else {
        return Ok(
            json!({ "integration": integration, "error": "This integration can't show this widget." }),
        );
    };
    let key = format!("{}:bazarr:badges", a.id);
    match integrations::cached(key, Duration::from_secs(60), f(a.ctx.clone(), Value::Null)).await {
        Ok(d) => Ok(json!({ "integration": integration, "data": d })),
        Err(e) => Ok(json!({ "integration": integration, "error": e.to_string() })),
    }
}
