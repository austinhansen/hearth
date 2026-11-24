//! The "paperlessNgx" widget: inbox ratio and archive counts from Paperless-ngx.
//! Ported from Homarr's widgets/src/paperless-ngx.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use super::immich_serverstats::each_extra;
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("paperlessNgx", "Paperless-ngx", "notes")
            .describe("Overview of your Paperless-ngx document archive.")
            .integrations(&["paperlessNgx"])
            .max_integrations(1)
            .size(2, 2)
            .min(1, 1)
            .refresh(300)
            .opt(
                Opt::switch("showInboxRatio", "Show inbox ratio", true)
                    .help("Display the inbox-to-total document ratio at the top."),
            )
            .opt(
                Opt::switch("showInboxRing", "Show inbox ring", true)
                    .help("Display a progress ring alongside the inbox ratio."),
            )
            .opt(
                Opt::switch("showDocumentsTotal", "Show total documents", true)
                    .help("Show the total number of documents in your archive."),
            )
            .opt(
                Opt::switch("showDocumentsInbox", "Show inbox count", true)
                    .help("Show the number of unprocessed documents in the inbox."),
            )
            .opt(
                Opt::switch("showCorrespondents", "Show correspondents", true)
                    .help("Show the total number of correspondents."),
            )
            .opt(Opt::switch("showTags", "Show tags", true).help("Show the total number of tags."))
            .opt(
                Opt::switch("showDocumentTypes", "Show document types", true)
                    .help("Show the total number of document types."),
            ),
    );
    r.data.insert("paperlessNgx", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(each_extra(&c, "stats", Value::Null, Duration::from_secs(300)).await)
}
