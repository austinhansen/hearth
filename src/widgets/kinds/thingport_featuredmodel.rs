//! The "thingport-featuredModel" widget: Thingport's model of the day.
//! Ported from Homarr's widgets/src/thingport/featured-model. Homarr spins the model in 3D
//! (three.js, with the mesh fetched through its image proxy); Hearth has neither, so it shows
//! the model's thumbnail.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new(
            "thingport-featuredModel",
            "Thingport featured model",
            "image",
        )
        .describe("One model from your Thingport library each day.")
        .integrations(&["thingport"])
        .max_integrations(1)
        .size(2, 2)
        .refresh(900)
        .opt(Opt::switch("showTitle", "Show the title", false))
        .opt(Opt::switch("showDetails", "Show model details", true))
        .opt(Opt::switch("openInNewTab", "Open links in a new tab", true)),
    );
    r.data
        .insert("thingport-featuredModel", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    // Thingport picks one model a day; the server's date moves it on at local midnight.
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    let key = format!("thingport:featured:{date}");
    to_value(
        super::thingport_librarystats::extra(
            &c,
            "featuredModel",
            json!({ "date": date }),
            &key,
            Duration::from_secs(900),
        )
        .await,
    )
}
