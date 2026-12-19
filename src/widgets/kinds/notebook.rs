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
///
/// A ticked checkbox can be sent as `{ checkboxOnly, previous, task: { index, checked } }`:
/// the text the tab showed and which checkbox changed. When the saved note has moved on in
/// another tab, the change is applied to the saved note if that can be done without doubt
/// (Homarr's `reapplyNotebookTaskChecked`), so independent ticks in two tabs both stay.
/// Answers `{ ok, content }` with the text now saved.
async fn save(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    let stored = c.opt_str("content");
    let checkbox_only = p["checkboxOnly"].as_bool().unwrap_or(false);
    let content = match (&p["task"], p["previous"].as_str()) {
        (Value::Object(task), Some(previous)) if checkbox_only => {
            let index = task
                .get("index")
                .and_then(Value::as_u64)
                .ok_or("Say which checkbox changed.")? as usize;
            let checked = task
                .get("checked")
                .and_then(Value::as_bool)
                .ok_or("Say whether the checkbox is ticked.")?;
            if previous == stored {
                // Nothing changed since: the tab's own text, as before.
                match p["content"].as_str() {
                    Some(content) => content.to_string(),
                    None => set_task_checked(stored, index, checked)
                        .ok_or("That checkbox isn't in the note any more. Reload the board.")?,
                }
            } else {
                reapply_task_checked(previous, stored, index, checked).ok_or(
                    "This note changed in another tab. Reload the board to see it, then try again.",
                )?
            }
        }
        _ => p["content"]
            .as_str()
            .ok_or("Send the new text as content.")?
            .to_string(),
    };
    let allowed = c.board_access >= Access::Modify
        || (checkbox_only
            && c.opt_bool("allowReadOnlyCheck")
            && same_but_checkboxes(stored, &content));
    if !allowed {
        return Err("You can't change this board.".into());
    }
    let id = c.item_id.as_deref().ok_or("Save the board first.")?;
    let content: String = content.chars().take(100_000).collect();
    let mut options = c.options.clone();
    options["content"] = json!(content);
    boards::set_item_options(&c.st.pool, id, &options)
        .await
        .map_err(|e| e.to_string())?;
    Ok(json!({ "ok": true, "content": content }))
}

/// True when the only difference is `[ ]` vs `[x]` checkboxes.
fn same_but_checkboxes(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.replace("[x]", "[ ]").replace("[X]", "[ ]");
    a.len() == b.len() && norm(a) == norm(b)
}

/// A checklist item in Markdown source: the line, the byte offset of the mark between its
/// brackets, whether it's ticked, and its text. Lines as `toggleCheck` in hearth.js counts
/// them: optional indent, `-`, `*` or `+`, whitespace, then `[ ]`, `[x]` or `[X]`.
struct Task<'a> {
    line: usize,
    mark: usize,
    checked: bool,
    text: &'a str,
}

fn tasks<'a>(lines: &[&'a str]) -> Vec<Task<'a>> {
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let body = line.trim_start();
        let indent = line.len() - body.len();
        let Some(after) = body.strip_prefix(['-', '*', '+']) else {
            continue;
        };
        let rest = after.trim_start();
        if rest.len() == after.len() {
            continue;
        }
        let at = indent + 1 + (after.len() - rest.len());
        let b = rest.as_bytes();
        if b.len() >= 3 && b[0] == b'[' && matches!(b[1], b' ' | b'x' | b'X') && b[2] == b']' {
            out.push(Task {
                line: i,
                mark: at + 1,
                checked: b[1] != b' ',
                text: rest[3..].trim_end(),
            });
        }
    }
    out
}

fn with_mark(line: &str, mark: usize, checked: bool) -> String {
    let c = if checked { "x" } else { " " };
    format!("{}{c}{}", &line[..mark], &line[mark + 1..])
}

/// Homarr's `updateNotebookTaskChecked`: tick or clear the n-th checklist item.
fn set_task_checked(src: &str, index: usize, checked: bool) -> Option<String> {
    let mut lines: Vec<String> = src.split_inclusive('\n').map(str::to_string).collect();
    let borrowed: Vec<&str> = src.split_inclusive('\n').collect();
    let task = tasks(&borrowed).into_iter().nth(index)?;
    lines[task.line] = with_mark(&lines[task.line], task.mark, checked);
    Some(lines.concat())
}

/// Homarr's `reapplyNotebookTaskChecked`: apply a checkbox change made on `previous` to
/// `latest`, the note as saved since. Checklist items have no IDs, so this only goes ahead
/// when ticks alone turn `previous` into `latest` and the item's text appears once;
/// otherwise None.
fn reapply_task_checked(
    previous: &str,
    latest: &str,
    index: usize,
    checked: bool,
) -> Option<String> {
    let prev_lines: Vec<&str> = previous.split_inclusive('\n').collect();
    let latest_lines: Vec<&str> = latest.split_inclusive('\n').collect();
    let prev = tasks(&prev_lines);
    let late = tasks(&latest_lines);
    let target = prev.get(index)?;
    if prev.len() != late.len() {
        return None;
    }
    let mut lines: Vec<String> = prev_lines.iter().map(|l| l.to_string()).collect();
    for (i, (task, saved)) in prev.iter().zip(&late).enumerate() {
        if i != index && task.text == target.text {
            return None;
        }
        if task.checked != saved.checked {
            lines[task.line] = with_mark(&lines[task.line], task.mark, saved.checked);
        }
    }
    if lines.concat() != latest {
        return None;
    }
    lines[target.line] = with_mark(&lines[target.line], target.mark, checked);
    Some(lines.concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkbox_edits_only() {
        assert!(same_but_checkboxes("- [ ] a", "- [x] a"));
        assert!(!same_but_checkboxes("- [ ] a", "- [x] b"));
    }

    const NOTE: &str = "# Shopping\n- [ ] Milk\n  * [x] Eggs\n+ [ ] Bread\n- not a task\n";

    #[test]
    fn ticks_the_nth_checklist_item() {
        assert_eq!(
            set_task_checked(NOTE, 2, true).unwrap(),
            "# Shopping\n- [ ] Milk\n  * [x] Eggs\n+ [x] Bread\n- not a task\n"
        );
        assert_eq!(
            set_task_checked(NOTE, 1, false).unwrap(),
            "# Shopping\n- [ ] Milk\n  * [ ] Eggs\n+ [ ] Bread\n- not a task\n"
        );
        assert_eq!(set_task_checked(NOTE, 3, true), None);
        // `-[ ]` without a space isn't a checklist item.
        assert_eq!(
            set_task_checked("-[ ] x\n- [X] y", 0, false).unwrap(),
            "-[ ] x\n- [ ] y"
        );
    }

    /// Homarr's spec for reapplyNotebookTaskChecked: another tab ticked a different item.
    #[test]
    fn keeps_independent_ticks_from_another_tab() {
        // This tab saw NOTE and ticks Milk; another tab has since ticked Bread.
        let latest = set_task_checked(NOTE, 2, true).unwrap();
        assert_eq!(
            reapply_task_checked(NOTE, &latest, 0, true).unwrap(),
            "# Shopping\n- [x] Milk\n  * [x] Eggs\n+ [x] Bread\n- not a task\n"
        );
        // The other tab cleared Eggs; this tab clears Milk (already clear): Eggs stays clear.
        let latest = set_task_checked(NOTE, 1, false).unwrap();
        assert_eq!(
            reapply_task_checked(NOTE, &latest, 0, false).unwrap(),
            latest
        );
    }

    #[test]
    fn refuses_to_guess_when_the_note_changed_otherwise() {
        // The text changed, not only ticks.
        let edited = NOTE.replace("Bread", "Rye bread");
        assert_eq!(reapply_task_checked(NOTE, &edited, 0, true), None);
        // An item was added, so indexes may have moved.
        let added = format!("{NOTE}- [ ] Butter\n");
        assert_eq!(reapply_task_checked(NOTE, &added, 0, true), None);
        // Two items with the same text could be mistaken for each other.
        let twice = "- [ ] Milk\n- [ ] Milk\n- [ ] Eggs\n";
        let latest = set_task_checked(twice, 2, true).unwrap();
        assert_eq!(reapply_task_checked(twice, &latest, 0, true), None);
        // …but another item with unique text is fine.
        let latest = set_task_checked(twice, 0, true).unwrap();
        assert_eq!(
            reapply_task_checked(twice, &latest, 2, true).unwrap(),
            "- [x] Milk\n- [ ] Milk\n- [x] Eggs\n"
        );
        // An index past the end.
        assert_eq!(reapply_task_checked(NOTE, NOTE, 9, true), None);
    }

    /// The renderer sends which checkbox changed and the text it showed, and shows what the
    /// server saved.
    #[test]
    fn renderer_sends_the_task_change() {
        let js = include_str!("../../../static/widgets/notebook.js");
        assert!(js.contains("checkboxOnly: true, previous, task"));
        assert!(js.contains("res.content"));
    }
}
