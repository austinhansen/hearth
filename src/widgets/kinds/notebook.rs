//! The "notebook" widget: Markdown notes, editable right on the board by people who may
//! change it.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::boards;
use crate::permissions::Access;
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("notebook", "Notebook", "notes")
            .describe("Notes in Markdown, with checklists.")
            .size(2, 2)
            .opt(Opt::switch(
                "showToolbar",
                "Show the formatting toolbar",
                true,
            ))
            .opt(Opt::switch(
                "allowReadOnlyCheck",
                "Let viewers tick checkboxes",
                true,
            ))
            .opt(Opt::textarea("content", "Text", "")),
    );
    r.actions.insert("notebook", |c, p| Box::pin(save(c, p)));
}

/// Save new text (or ticked checkboxes) without opening the board editor.
async fn save(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    let content = p["content"]
        .as_str()
        .ok_or("Send the new text as content.")?;
    let checkbox_only = p["checkboxOnly"].as_bool().unwrap_or(false);
    let allowed = c.board_access >= Access::Modify
        || (checkbox_only
            && c.opt_bool("allowReadOnlyCheck")
            && same_but_checkboxes(c.opt_str("content"), content));
    if !allowed {
        return Err("You can't change this board.".into());
    }
    let id = c.item_id.as_deref().ok_or("Save the board first.")?;
    let mut options = c.options.clone();
    options["content"] = json!(content.chars().take(100_000).collect::<String>());
    boards::set_item_options(&c.st.pool, id, &options)
        .await
        .map_err(|e| e.to_string())?;
    Ok(json!({ "ok": true }))
}

/// True when the only difference is `[ ]` vs `[x]` checkboxes.
fn same_but_checkboxes(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.replace("[x]", "[ ]").replace("[X]", "[ ]");
    a.len() == b.len() && norm(a) == norm(b)
}

#[cfg(test)]
mod tests {
    #[test]
    fn checkbox_edits_only() {
        assert!(super::same_but_checkboxes("- [ ] a", "- [x] a"));
        assert!(!super::same_but_checkboxes("- [ ] a", "- [x] b"));
    }
}
