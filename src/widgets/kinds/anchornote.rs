//! The "anchorNote" widget: one note from Anchor, editable in place by people who may
//! interact with the integration and have edit rights on the note.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::archiveteamwarrior::each_extra;
use crate::integrations::{self, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("anchorNote", "Anchor note", "notes")
            .describe("A note from Anchor, shown and edited on the board.")
            .integrations(&["anchor"])
            .max_integrations(1)
            .size(1, 1)
            .refresh(60)
            .opt(
                Opt::text("noteId", "Note", "")
                    .help("The note's id. Leave empty to list your notes and their ids."),
            )
            .opt(Opt::switch("showTitle", "Show the title", true))
            .opt(Opt::switch(
                "showUpdatedAt",
                "Show when it was last updated",
                true,
            )),
    );
    r.data.insert("anchorNote", |c| Box::pin(data(c)));
    r.actions
        .insert("anchorNote", |c, p| Box::pin(action(c, p)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let note_id = c.opt_str("noteId").trim().to_string();
    if note_id.is_empty() {
        // No note chosen yet: list them, so the settings can be filled in.
        let notes = each_extra(
            &c,
            "listNotes",
            json!({ "limit": 50 }),
            Duration::from_secs(60),
        )
        .await;
        return to_value(json!({ "notes": notes }));
    }
    let note = each_extra(
        &c,
        "getNote",
        json!({ "noteId": note_id }),
        Duration::from_secs(30),
    )
    .await;
    to_value(json!({ "note": note }))
}

async fn action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    let integration = p["integrationId"]
        .as_str()
        .ok_or("Say which Anchor integration.")?;
    let a = c.for_action(integration)?;
    let note_id = c.opt_str("noteId").trim();
    if note_id.is_empty() {
        return Err("Choose a note in this widget's settings first.".into());
    }
    let mut args = json!({ "noteId": note_id });
    if let Some(t) = p["title"].as_str() {
        args["title"] = t.trim().chars().take(500).collect::<String>().into();
    }
    if let Some(content) = p["content"].as_str() {
        if content.len() > 1_000_000 {
            return Err("That note is too long to save.".into());
        }
        args["content"] = content.into();
    }
    let f = REGISTRY
        .extra
        .get(&("anchor", "updateNote"))
        .ok_or("This integration can't edit notes.")?;
    let note = f(a.ctx.clone(), args).await.map_err(|e| e.to_string())?;
    integrations::invalidate(&a.id);
    Ok(json!({ "note": note }))
}
