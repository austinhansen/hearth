//! An MCP server at `/mcp`, so assistants like Claude can set Hearth up with tools rather than
//! by reading the API description. It speaks MCP's Streamable HTTP transport, answering each
//! JSON-RPC request with plain JSON (no event streams: no tool here runs long).
//!
//! Each tool is a call to Hearth's own API with the caller's token, so the API's permission
//! checks, name lookups and messages apply unchanged; this file only describes the tools and
//! maps their arguments to a request.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Map, Value, json};
use tower::ServiceExt;

use super::{AppState, Shared};
use crate::auth;

/// Protocol versions this server speaks, newest first.
const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "\
Hearth is a start page for a home server: boards of apps and widgets. These tools change it as \
the user whose API token you hold, with their permissions.

Boards hold sections; sections hold items. The first section is untitled; the rest are named \
categories. Each item is a widget (list_widgets, then get_widget for its options) with options, \
a size and a position. A board is a grid of appearance.columnCount columns (10 by default). Rows \
are half as tall as a column is wide, so w 2 and h 4 is square; items are at least 2 rows tall. \
x and y count from 0 at the top left of the item's section. Leave size and position out and an \
item gets its widget's default size and the first free spot.

Name things instead of giving ids: boards, sections, apps and integrations by name, an item by \
the start of its id. Option values may be JSON or text as a person would type it (\"true\", \
\"a,b\", an app's name, a place name). Widgets that show a service (Sonarr's calendar, Pi-hole's \
stats) need an integration: add one with add_integration first. Mistakes come back with a \
message that lists what would work.";

/// MCP clients open a stream with GET and end sessions with DELETE; there are neither here.
pub async fn no_stream() -> Response {
    (StatusCode::METHOD_NOT_ALLOWED, [(header::ALLOW, "POST")]).into_response()
}

pub async fn handle(
    axum::extract::State(st): Shared,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    // Only API tokens: a browser session could be ridden by another site's page.
    let Some(token) = auth::bearer_token(&headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
            axum::Json(json!({ "error": "Send an API token: Authorization: Bearer hearth_... (make one on your profile page)." })),
        )
            .into_response();
    };
    let msg: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            return reply(rpc_error(
                Value::Null,
                -32700,
                &format!("That isn't JSON: {e}"),
            ));
        }
    };
    if !msg.is_object() {
        return reply(rpc_error(
            Value::Null,
            -32600,
            "Send one JSON-RPC message at a time.",
        ));
    }
    // Notifications and responses need no answer.
    let Some(id) = msg.get("id").cloned() else {
        return StatusCode::ACCEPTED.into_response();
    };
    if msg.get("method").is_none() {
        return StatusCode::ACCEPTED.into_response();
    }
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let answer = match msg["method"].as_str().unwrap_or("") {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or("");
            let version = VERSIONS
                .iter()
                .find(|v| **v == asked)
                .unwrap_or(&VERSIONS[0]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "hearth", "title": "Hearth", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => Ok(call_tool(&st, &token, &params).await),
        other => Err((-32601, format!("Hearth has no method “{other}”."))),
    };
    reply(match answer {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, m)) => rpc_error(id, code, &m),
    })
}

fn reply(v: Value) -> Response {
    axum::Json(v).into_response()
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

// --- tools -----------------------------------------------------------------------------------

fn s(desc: &str) -> Value {
    json!({ "type": "string", "description": desc })
}

fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

const BOARD: &str = "Board name or id";

fn item_props(adding: bool) -> Value {
    let mut p = json!({
        "board": s(BOARD),
        "options": { "type": "object", "description": "Options to set (get_widget lists them). Values may be JSON or text; null resets one to its default." },
        "section": s("Section id or category name. Default: the top section."),
        "x": { "type": "integer", "minimum": 0, "description": "Column, from 0" },
        "y": { "type": "integer", "minimum": 0, "description": "Row, from 0 (rows are half a column tall)" },
        "w": { "type": "integer", "minimum": 1, "description": "Width in columns" },
        "h": { "type": "integer", "minimum": 2, "description": "Height in rows; 2 rows make a square cell" },
        "integrations": { "type": "array", "items": { "type": "string" }, "description": "Integration names or ids. Replaces what's attached." },
        "title": s("Shown above the item; empty for none"),
    });
    if adding {
        p["kind"] = s("Widget kind, such as clock, weather, app, calendar (list_widgets)");
    } else {
        p["item"] = s("Item id, or a unique start of it");
    }
    p
}

/// (name, title, description, input schema)
fn defs() -> Vec<(&'static str, &'static str, &'static str, Value)> {
    let search = obj(
        json!({ "query": s("Only those whose kind, name or description contains this") }),
        &[],
    );
    let board_only = obj(json!({ "board": s(BOARD) }), &["board"]);
    let app = |required: &[&str]| {
        obj(
            json!({
                "app": s("App name or id"),
                "name": s("Name"),
                "href": s("Where it opens (http or https)"),
                "iconUrl": s("A Dashboard Icons name (jellyfin) or an image address"),
                "description": s("Description"),
                "pingUrl": s("Address to check for the up/down light; default href"),
            }),
            required,
        )
    };
    let integration = |adding: bool| {
        let mut p = json!({
            "name": s("Name"),
            "url": s("Address Hearth uses to reach it"),
            "externalUrl": s("Address links open in the browser, if different"),
            "app": s("App name or id to link it to; empty for none"),
            "secrets": { "type": "object", "additionalProperties": { "type": "string" },
                         "description": "Secret kind → value, such as {\"apiKey\": \"...\"} (get_integration_kind lists them)" },
            "test": { "type": "boolean", "description": "Check the connection first and change nothing if it fails (default true)" },
        });
        if adding {
            p["kind"] = s("Integration kind, such as sonarr (list_integration_kinds)");
            obj(p, &["kind", "name", "url"])
        } else {
            p["integration"] = s("Integration name or id");
            obj(p, &["integration"])
        }
    };
    vec![
        (
            "whoami",
            "Who am I",
            "The user this token belongs to, and their permissions.",
            obj(json!({}), &[]),
        ),
        (
            "list_boards",
            "List boards",
            "Boards you can see, with your access to each.",
            obj(json!({}), &[]),
        ),
        (
            "get_board",
            "Get a board",
            "A board's settings, sections and items, and the scenes it can use.",
            board_only.clone(),
        ),
        (
            "create_board",
            "Create a board",
            "Make a new, empty board.",
            obj(
                json!({
            "name": s("Letters, numbers, - and _; it becomes the address /boards/<name>"),
            "public": { "type": "boolean", "description": "Visible to people who aren't signed in" } }),
                &["name"],
            ),
        ),
        (
            "update_board",
            "Change a board",
            "Rename a board, make it public or private, or change some of its appearance.",
            obj(
                json!({
            "board": s(BOARD), "name": s("New name"), "public": { "type": "boolean" },
            "appearance": { "type": "object", "description": "Only the settings to change: pageTitle, metaTitle, logoImageUrl, faviconImageUrl, scene (get_board lists them, random, or custom with backgroundImageUrl), backgroundImageUrl, shuffleGroup (the section a random scene comes from; empty for all), shuffleMinutes (how often it changes: 0 every visit, 15, 60, 360, 1440), blur (0-40), glass (0-90), dim (0-90) (each null for the scene's own, set so text stays readable), accent (a CSS colour), columnCount (1-24), itemRadius (xs|sm|md|lg|xl), font (the display font: bricolage, outfit, manrope, geist, fraunces, newsreader, literata or instrument-serif), customCss, disableStatus, headerTitle (full|compact|hidden), headerSearch (bar|icon|hidden), headerAlign (left|center), headerSize (normal|slim), headerWeather (off|now|forecast), headerWeatherSide (right|left), headerWeatherOptions (an object: location {name, latitude, longitude}, isFormatFahrenheit, forecastDayCount 1-7, showFeelsLike, showTodayRange, showUv, showCurrentWindSpeed, useImperialSpeed, animateIcons, dateFormat: ddd (short weekday, the default), dddd, MMMM D, dddd, D MMMM, MMM D, D MMM, DD/MM/YYYY, MM/DD/YYYY, DD/MM or MM/DD)" } }),
                &["board"],
            ),
        ),
        (
            "delete_board",
            "Delete a board",
            "Delete a board and everything on it. Can't be undone.",
            board_only.clone(),
        ),
        (
            "list_widgets",
            "List widgets",
            "Every kind of item you can add, briefly.",
            search.clone(),
        ),
        (
            "get_widget",
            "Get a widget",
            "One kind of item in full: its options (type, default, choices, range), sizes, how to write each kind of value, and the integrations you could attach.",
            obj(
                json!({ "kind": s("Widget kind, such as clock") }),
                &["kind"],
            ),
        ),
        (
            "add_section",
            "Add a section",
            "Add a named category at the bottom of a board.",
            obj(
                json!({ "board": s(BOARD), "name": s("Name") }),
                &["board", "name"],
            ),
        ),
        (
            "update_section",
            "Change a section",
            "Rename a category, or collapse or expand it.",
            obj(
                json!({
            "board": s(BOARD), "section": s("Section id or category name"), "name": s("New name"), "collapsed": { "type": "boolean" } }),
                &["board", "section"],
            ),
        ),
        (
            "remove_section",
            "Remove a section",
            "Remove a category. Its items move to the bottom of the top section unless items is delete.",
            obj(
                json!({
            "board": s(BOARD), "section": s("Section id or category name"),
            "items": { "type": "string", "enum": ["move", "delete"], "description": "What happens to its items (default move)" } }),
                &["board", "section"],
            ),
        ),
        (
            "list_items",
            "List items",
            "Items on a board, with their options, size and position.",
            board_only,
        ),
        (
            "add_item",
            "Add an item",
            "Add an item to a board. Size defaults to the widget's, position to the first free spot.",
            obj(item_props(true), &["board", "kind"]),
        ),
        (
            "update_item",
            "Change an item",
            "Change an item's options, section, size, position, integrations or title. Only what you give changes.",
            obj(item_props(false), &["board", "item"]),
        ),
        (
            "remove_item",
            "Remove an item",
            "Remove an item from a board.",
            obj(
                json!({ "board": s(BOARD), "item": s("Item id, or a unique start of it") }),
                &["board", "item"],
            ),
        ),
        (
            "get_item_data",
            "Check an item",
            "What an item shows right now (its widget's data), to check it works.",
            obj(
                json!({ "board": s(BOARD), "item": s("Item id, or a unique start of it") }),
                &["board", "item"],
            ),
        ),
        (
            "list_apps",
            "List apps",
            "App links in the catalogue. App and bookmark items point at these.",
            obj(json!({}), &[]),
        ),
        (
            "add_app",
            "Add an app",
            "Add an app link to the catalogue.",
            app(&["name", "href"]),
        ),
        (
            "update_app",
            "Change an app",
            "Change an app link. Only what you give changes.",
            app(&["app"]),
        ),
        (
            "remove_app",
            "Remove an app",
            "Remove an app link from the catalogue.",
            obj(json!({ "app": s("App name or id") }), &["app"]),
        ),
        (
            "list_integration_kinds",
            "List integration kinds",
            "Kinds of service Hearth connects to (Sonarr, Pi-hole, Jellyfin, …).",
            search,
        ),
        (
            "get_integration_kind",
            "Get an integration kind",
            "One kind: the secrets it needs, its usual port, and the widgets that show it.",
            obj(
                json!({ "kind": s("Integration kind, such as sonarr") }),
                &["kind"],
            ),
        ),
        (
            "list_integrations",
            "List integrations",
            "Integrations you can see.",
            obj(json!({}), &[]),
        ),
        (
            "add_integration",
            "Add an integration",
            "Connect a service. Tested first unless test is false.",
            integration(true),
        ),
        (
            "update_integration",
            "Change an integration",
            "Change an integration. Only what you give changes; secrets left out keep their values. Tested first unless test is false.",
            integration(false),
        ),
        (
            "test_integration",
            "Test an integration",
            "Check Hearth can reach a saved integration.",
            obj(
                json!({ "integration": s("Integration name or id") }),
                &["integration"],
            ),
        ),
        (
            "remove_integration",
            "Remove an integration",
            "Remove an integration. Items using it lose it.",
            obj(
                json!({ "integration": s("Integration name or id") }),
                &["integration"],
            ),
        ),
        (
            "call_api",
            "Call the API",
            "Call any Hearth API endpoint, for what the other tools don't cover: users, groups, permissions, search engines, server settings. GET /api/openapi.json describes them.",
            obj(
                json!({
            "method": { "type": "string", "enum": ["GET", "POST", "PUT", "PATCH", "DELETE"] },
            "path": s("Starts with /api/, such as /api/manage"),
            "body": { "description": "JSON body, for changes" } }),
                &["method", "path"],
            ),
        ),
    ]
}

fn tools() -> Vec<Value> {
    defs()
        .into_iter()
        .map(|(name, title, description, schema)| {
            let read_only = name.starts_with("list_") || name.starts_with("get_") || name == "whoami";
            let destructive = name.starts_with("delete_") || name.starts_with("remove_");
            json!({
                "name": name, "title": title, "description": description, "inputSchema": schema,
                "annotations": { "readOnlyHint": read_only, "destructiveHint": destructive, "openWorldHint": false },
            })
        })
        .collect()
}

/// Percent-encode one path segment or query value.
fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

type Call = (Method, String, Option<Value>);

/// A tool call as an API request.
fn request_for(name: &str, a: &Map<String, Value>) -> Result<Call, String> {
    let arg = |k: &str| {
        a.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| format!("Give “{k}”."))
    };
    // The arguments other than those that name the thing, as the request body.
    let rest = |path_keys: &[&str]| {
        Value::Object(
            a.iter()
                .filter(|(k, _)| !path_keys.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        )
    };
    let q = || {
        a.get("query")
            .and_then(Value::as_str)
            .map(|q| format!("?q={}", enc(q)))
            .unwrap_or_default()
    };
    let board = || arg("board").map(|b| format!("/api/boards/{}", enc(b)));
    let tested = |mut body: Value| {
        if body.get("test").is_none() {
            body["test"] = json!(true);
        }
        body
    };
    use Method as M;
    Ok(match name {
        "whoami" => (M::GET, "/api/me".into(), None),
        "list_boards" => (M::GET, "/api/boards".into(), None),
        "get_board" => (M::GET, board()?, None),
        "create_board" => (M::POST, "/api/boards".into(), Some(rest(&[]))),
        "update_board" => (M::PATCH, board()?, Some(rest(&["board"]))),
        "delete_board" => (M::DELETE, board()?, None),
        "list_widgets" => (M::GET, format!("/api/widgets{}", q()), None),
        "get_widget" => (M::GET, format!("/api/widgets/{}", enc(arg("kind")?)), None),
        "add_section" => (
            M::POST,
            format!("{}/sections", board()?),
            Some(rest(&["board"])),
        ),
        "update_section" => (
            M::PATCH,
            format!("{}/sections/{}", board()?, enc(arg("section")?)),
            Some(rest(&["board", "section"])),
        ),
        "remove_section" => {
            let items = a.get("items").and_then(Value::as_str).unwrap_or("move");
            (
                M::DELETE,
                format!(
                    "{}/sections/{}?items={}",
                    board()?,
                    enc(arg("section")?),
                    enc(items)
                ),
                None,
            )
        }
        "list_items" => (M::GET, format!("{}/items", board()?), None),
        "add_item" => (
            M::POST,
            format!("{}/items", board()?),
            Some(rest(&["board"])),
        ),
        "update_item" => (
            M::PATCH,
            format!("{}/items/{}", board()?, enc(arg("item")?)),
            Some(rest(&["board", "item"])),
        ),
        "remove_item" | "get_item_data" => {
            let m = if name == "remove_item" {
                M::DELETE
            } else {
                M::GET
            };
            (m, format!("{}/items/{}", board()?, enc(arg("item")?)), None)
        }
        "list_apps" => (M::GET, "/api/apps".into(), None),
        "add_app" => (M::POST, "/api/apps".into(), Some(rest(&[]))),
        "update_app" => (
            M::PATCH,
            format!("/api/apps/{}", enc(arg("app")?)),
            Some(rest(&["app"])),
        ),
        "remove_app" => (M::DELETE, format!("/api/apps/{}", enc(arg("app")?)), None),
        "list_integration_kinds" => (M::GET, format!("/api/integration-kinds{}", q()), None),
        "get_integration_kind" => (
            M::GET,
            format!("/api/integration-kinds/{}", enc(arg("kind")?)),
            None,
        ),
        "list_integrations" => (M::GET, "/api/integrations".into(), None),
        "add_integration" => (M::POST, "/api/integrations".into(), Some(tested(rest(&[])))),
        "update_integration" => (
            M::PATCH,
            format!("/api/integrations/{}", enc(arg("integration")?)),
            Some(tested(rest(&["integration"]))),
        ),
        "test_integration" => (
            M::POST,
            format!("/api/integrations/{}/test", enc(arg("integration")?)),
            Some(json!({})),
        ),
        "remove_integration" => (
            M::DELETE,
            format!("/api/integrations/{}", enc(arg("integration")?)),
            None,
        ),
        "call_api" => {
            let method: M = arg("method")?
                .to_ascii_uppercase()
                .parse()
                .map_err(|_| "method is GET, POST, PUT, PATCH or DELETE.".to_string())?;
            let path = arg("path")?;
            if !path.starts_with("/api/") && path != "/api" {
                return Err("path starts with /api/, such as /api/manage.".into());
            }
            (
                method,
                path.to_string(),
                a.get("body").cloned().filter(|b| !b.is_null()),
            )
        }
        other => return Err(format!("There's no tool “{other}”.")),
    })
}

/// Make one API request as the token's user. The answer's JSON, or the API's error message.
async fn api(st: &Arc<AppState>, token: &str, (method, path, body): Call) -> Result<Value, String> {
    let mut req = Request::builder()
        .method(method)
        .uri(&path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    if body.is_some() {
        req = req.header(header::CONTENT_TYPE, "application/json");
    }
    let req = req
        .body(
            body.map(|b| Body::from(b.to_string()))
                .unwrap_or_else(Body::empty),
        )
        .map_err(|_| format!("“{path}” isn't a path Hearth can call."))?;
    let Ok(res) = super::router(st.clone()).oneshot(req).await;
    let status = res.status();
    let bytes = to_bytes(res.into_body(), 16 * 1024 * 1024)
        .await
        .map_err(|e| e.to_string())?;
    let v: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|_| json!(String::from_utf8_lossy(&bytes)))
    };
    if status.is_success() {
        return Ok(v);
    }
    Err(match v["error"].as_str() {
        Some(e) => e.to_string(),
        None if status == StatusCode::NOT_FOUND => format!("{path} isn't something Hearth has."),
        None => format!("Hearth answered {status}."),
    })
}

async fn call_tool(st: &Arc<AppState>, token: &str, params: &Value) -> Value {
    let name = params["name"].as_str().unwrap_or("");
    let args = params["arguments"].as_object().cloned().unwrap_or_default();
    let result = match request_for(name, &args) {
        Err(e) => Err(e),
        Ok(call) if name == "get_item_data" => match api(st, token, call).await {
            Ok(item) => {
                let id = item["id"].as_str().unwrap_or_default();
                api(
                    st,
                    token,
                    (Method::GET, format!("/api/items/{}/data", enc(id)), None),
                )
                .await
                .map(|d| d["data"].clone())
            }
            Err(e) => Err(e),
        },
        Ok(call) if name == "test_integration" => match api(st, token, call).await {
            Ok(r) if r["ok"].as_bool() != Some(true) => Err(format!(
                "It can't be reached: {}",
                r["message"].as_str().unwrap_or("no details")
            )),
            other => other,
        },
        Ok(call) => api(st, token, call).await,
    };
    match result {
        Ok(v) => {
            let text = if v.is_null() {
                "Done.".to_string()
            } else {
                serde_json::to_string_pretty(&v).unwrap_or_default()
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": false })
        }
        Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn rpc(app: &axum::Router, token: Option<&str>, msg: Value) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let res = app
            .clone()
            .oneshot(req.body(Body::from(msg.to_string())).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn call(app: &axum::Router, token: &str, name: &str, args: Value) -> (bool, String) {
        let (_, v) = rpc(app, Some(token), json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": { "name": name, "arguments": args } })).await;
        (
            v["result"]["isError"].as_bool().unwrap(),
            v["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .to_string(),
        )
    }

    #[tokio::test]
    async fn tools_work_through_the_api() {
        let (st, dir) = crate::web::test_state().await;
        let uid = crate::people::create_first_admin(&st.pool, "admin", "password123")
            .await
            .unwrap();
        crate::boards::create(&st.pool, "home", false, Some(&uid))
            .await
            .unwrap();
        let (_, token) = crate::tokens::create(&st.pool, &uid, "test").await.unwrap();
        let app = super::super::router(st.clone());

        let (status, _) = rpc(
            &app,
            None,
            json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        let (_, init) = rpc(&app, Some(&token), json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } } })).await;
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        let (status, _) = rpc(
            &app,
            Some(&token),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);

        let (_, list) = rpc(
            &app,
            Some(&token),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        )
        .await;
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(names.contains(&"add_item") && names.contains(&"call_api"));

        let (err, text) = call(&app, &token, "add_item", json!({ "board": "home", "kind": "clock", "options": { "showSeconds": "yes" }, "w": 3 })).await;
        assert!(!err, "{text}");
        let item: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            (item["options"]["showSeconds"].clone(), item["w"].clone()),
            (json!(true), json!(3))
        );

        let id = item["id"].as_str().unwrap();
        let (err, text) = call(
            &app,
            &token,
            "update_item",
            json!({ "board": "home", "item": &id[..6], "title": "Here" }),
        )
        .await;
        assert!(!err && text.contains("\"Here\""), "{text}");

        let (err, text) = call(
            &app,
            &token,
            "add_item",
            json!({ "board": "home", "kind": "clock", "options": { "colour": "red" } }),
        )
        .await;
        assert!(err && text.contains("Options:"), "{text}");

        let (err, text) = call(
            &app,
            &token,
            "call_api",
            json!({ "method": "GET", "path": "/api/boards" }),
        )
        .await;
        assert!(!err && text.contains("home"), "{text}");

        let (err, _) = call(
            &app,
            &token,
            "remove_item",
            json!({ "board": "home", "item": id }),
        )
        .await;
        assert!(!err);
        let (err, text) = call(&app, &token, "list_items", json!({ "board": "home" })).await;
        assert!(!err && text.trim() == "[]", "{text}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_tool_maps_to_a_request() {
        let args: Map<String, Value> = serde_json::from_value(json!({
            "board": "home", "item": "abcd", "section": "Media", "kind": "clock", "app": "Plex",
            "integration": "Sonarr", "method": "GET", "path": "/api/manage", "name": "x",
        }))
        .unwrap();
        for (name, ..) in defs() {
            assert!(request_for(name, &args).is_ok(), "{name}");
        }
        let (_, path, body) = request_for("update_item", &args).unwrap();
        assert_eq!(path, "/api/boards/home/items/abcd");
        assert!(body.unwrap().get("board").is_none());
    }
}
