//! Anchor: notes for the anchorNote widget (list, read, update).
//! Ported from Homarr's anchor/anchor-integration.ts and the anchorNotes widget router.
//!
//! Extras, all answering Homarr's camelCase note shapes:
//! - `listNotes` `{ search?, tagId?, limit? }` → `[AnchorNoteSummary]`
//! - `getNote` `{ noteId }` → `AnchorNote`
//! - `updateNote` `{ noteId, title?, content? }` → `AnchorNote`

use reqwest::Method;
use serde_json::{Value, json};

use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("anchor", |c| Box::pin(test(c)));
    r.extra
        .insert(("anchor", "listNotes"), |c, a| Box::pin(list_notes(c, a)));
    r.extra
        .insert(("anchor", "getNote"), |c, a| Box::pin(get_note(c, a)));
    r.extra
        .insert(("anchor", "updateNote"), |c, a| Box::pin(update_note(c, a)));
    r.stats.insert("anchor", |c| Box::pin(stats(c)));
}

/// Homarr's Anchor stats metric: how many notes the note list returned.
async fn stats(c: Ctx) -> R<Vec<Stat>> {
    Ok(note_stats(&list_notes(c, json!({})).await?))
}

fn note_stats(notes: &Value) -> Vec<Stat> {
    let n = notes.as_array().map_or(0, Vec::len) as f64;
    vec![metric("notes", "Retrieved notes", "count", Some(n))]
}

async fn test(c: Ctx) -> R<()> {
    let v: Value = c
        .json(
            c.authed(Method::GET, "/api/notes")?
                .query(&[("limit", "1")]),
        )
        .await?;
    parse_summaries(v).map(|_| ())
}

const PERMISSIONS: &[&str] = &["owner", "viewer", "editor"];

/// Check a note summary has the fields Homarr's schema requires.
fn check_summary(n: &Value) -> R<()> {
    let ok = n["id"].is_string()
        && n["title"].is_string()
        && n["updatedAt"].is_string()
        && n["isPinned"].is_boolean()
        && n["tagIds"]
            .as_array()
            .is_some_and(|t| t.iter().all(Value::is_string))
        && n["permission"]
            .as_str()
            .is_some_and(|p| PERMISSIONS.contains(&p));
    if ok {
        Ok(())
    } else {
        Err(Error::Parse("a note is missing fields".into()))
    }
}

fn parse_summaries(v: Value) -> R<Value> {
    let list = v
        .as_array()
        .ok_or_else(|| Error::Parse("expected a list of notes".into()))?;
    list.iter().try_for_each(check_summary)?;
    Ok(v)
}

fn parse_note(v: Value) -> R<Value> {
    check_summary(&v)?;
    let ok = v["createdAt"].is_string()
        && v["isArchived"].is_boolean()
        && v["userId"].is_string()
        && (v["content"].is_null() || v["content"].is_string());
    if ok {
        Ok(v)
    } else {
        Err(Error::Parse("the note is missing fields".into()))
    }
}

/// Note ids go into the path; refuse anything that could change it.
fn note_id(a: &Value) -> R<String> {
    let id = a["noteId"].as_str().map(str::trim).unwrap_or("");
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(Error::Other("That note id isn't valid.".into()));
    }
    Ok(id.to_string())
}

async fn list_notes(c: Ctx, a: Value) -> R<Value> {
    let mut q: Vec<(&str, String)> = Vec::new();
    for key in ["search", "tagId"] {
        if let Some(s) = a[key].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            q.push((key, s.to_string()));
        }
    }
    let limit = a["limit"].as_u64().unwrap_or(50).clamp(1, 200);
    q.push(("limit", limit.to_string()));
    parse_summaries(
        c.json(c.authed(Method::GET, "/api/notes")?.query(&q))
            .await?,
    )
}

async fn get_note(c: Ctx, a: Value) -> R<Value> {
    let id = note_id(&a)?;
    parse_note(
        c.json(c.authed(Method::GET, &format!("/api/notes/{id}"))?)
            .await?,
    )
}

/// Content is stored as a Quill delta in JSON. Plain text is wrapped into one, and empty
/// content becomes an empty delta, as Homarr's router does.
pub fn normalize_content(content: &str) -> String {
    if content.trim().is_empty() {
        return json!({ "ops": [{ "insert": "\n" }] }).to_string();
    }
    if serde_json::from_str::<Value>(content).is_ok_and(|v| v["ops"].is_array()) {
        return content.to_string();
    }
    let text = if content.ends_with('\n') {
        content.to_string()
    } else {
        format!("{content}\n")
    };
    json!({ "ops": [{ "insert": text }] }).to_string()
}

async fn update_note(c: Ctx, a: Value) -> R<Value> {
    let id = note_id(&a)?;
    let mut body = serde_json::Map::new();
    if let Some(t) = a["title"].as_str() {
        body.insert("title".into(), t.into());
    }
    if let Some(content) = a["content"].as_str() {
        body.insert("content".into(), normalize_content(content).into());
    }
    if body.is_empty() {
        return Err(Error::Other(
            "Change the title or the content first.".into(),
        ));
    }
    let res = send(
        c.authed(Method::PATCH, &format!("/api/notes/{id}"))?
            .json(&body),
    )
    .await
    .map_err(|e| match e {
        Error::Unauthorized => {
            Error::Other("You don't have permission to edit this note in Anchor.".into())
        }
        Error::NotFound => Error::Other("Anchor can't find that note.".into()),
        e => e,
    })?;
    if res.status() == reqwest::StatusCode::NO_CONTENT {
        return get_note(c, a).await;
    }
    parse_note(res.json().await?)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn counts_retrieved_notes() {
        let s = super::note_stats(&json!([{ "id": "a" }, { "id": "b" }]));
        assert_eq!(
            (s[0].key.as_str(), s[0].label.as_str()),
            ("notes", "Retrieved notes")
        );
        assert_eq!(s[0].raw, Some(json!(2.0)));
    }

    fn summary() -> serde_json::Value {
        json!({ "id": "n1", "title": "Shopping", "updatedAt": "2026-01-01T10:00:00Z", "isPinned": true, "tagIds": ["t1"], "permission": "owner" })
    }

    #[test]
    fn checks_note_shapes() {
        assert!(super::parse_summaries(json!([summary()])).is_ok());
        let mut bad = summary();
        bad["permission"] = json!("admin");
        assert!(super::parse_summaries(json!([bad])).is_err());
        let mut note = summary();
        note["content"] = json!(null);
        note["createdAt"] = json!("2025-12-01T10:00:00Z");
        note["isArchived"] = json!(false);
        note["userId"] = json!("u1");
        assert!(super::parse_note(note).is_ok());
    }

    #[test]
    fn normalizes_content() {
        assert_eq!(
            super::normalize_content("  "),
            r#"{"ops":[{"insert":"\n"}]}"#
        );
        assert_eq!(
            super::normalize_content("hi"),
            r#"{"ops":[{"insert":"hi\n"}]}"#
        );
        let delta = r#"{"ops":[{"insert":"x\n","attributes":{"bold":true}}]}"#;
        assert_eq!(super::normalize_content(delta), delta);
    }

    #[test]
    fn rejects_path_tricks_in_ids() {
        assert!(super::note_id(&json!({ "noteId": "../admin" })).is_err());
        assert_eq!(
            super::note_id(&json!({ "noteId": " abc-1 " })).unwrap(),
            "abc-1"
        );
    }
}
