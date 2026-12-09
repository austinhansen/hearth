//! A description of the API for scripts and agents: `GET /api/openapi.json` (OpenAPI 3.1), and
//! `GET /api`, a short note on where to start. The test at the bottom checks every path here
//! is a real route.

use axum::Json;
use serde_json::{Map, Value, json};

/// Where to start.
pub async fn index() -> Json<Value> {
    Json(json!({
        "name": "Hearth",
        "version": env!("CARGO_PKG_VERSION"),
        "openapi": "/api/openapi.json",
        "auth": "Send an API token as `Authorization: Bearer hearth_...` or `X-Api-Key: hearth_...`. \
                 Make one on your profile page, or on the server with `hearth token create --user <name>`. \
                 A token acts as its user, with that user's permissions.",
        "start": [
            "GET /api/boards — boards you can see",
            "GET /api/boards/{board}/items — what's on a board",
            "GET /api/widgets — kinds of item; GET /api/widgets/{kind} for options",
            "POST /api/boards/{board}/items — add one: {\"kind\": \"clock\", \"options\": {\"timezone\": \"Europe/Paris\"}}",
        ],
    }))
}

pub async fn spec() -> Json<Value> {
    Json(build())
}

/// (method, path, summary, request body schema)
type Op = (&'static str, &'static str, &'static str, Option<Value>);

fn r(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

fn ops() -> Vec<Op> {
    let name_public = json!({ "type": "object", "required": ["name"], "properties": {
        "name": { "type": "string", "description": "Letters, numbers, - and _; it becomes the address /boards/<name>." },
        "public": { "type": "boolean", "description": "Visible to people who aren't signed in." } } });
    let name_only = json!({ "type": "object", "required": ["name"], "properties": { "name": { "type": "string" } } });
    vec![
        ("get", "/api", "Where to start", None),
        (
            "get",
            "/api/me",
            "Who the token belongs to, and their permissions",
            None,
        ),
        // boards
        (
            "get",
            "/api/boards",
            "Boards you can see, with your access to each",
            None,
        ),
        (
            "post",
            "/api/boards",
            "Make a new, empty board",
            Some(name_public.clone()),
        ),
        (
            "get",
            "/api/boards/{board}",
            "A board's settings, sections and items, and the scenes it can use",
            None,
        ),
        (
            "patch",
            "/api/boards/{board}",
            "Rename a board, make it public or private, or change some of its appearance",
            Some(r("BoardPatch")),
        ),
        (
            "delete",
            "/api/boards/{board}",
            "Delete a board and everything on it",
            None,
        ),
        (
            "post",
            "/api/boards/{board}/duplicate",
            "Copy a board, with everything on it, under a new name",
            Some(name_only),
        ),
        (
            "post",
            "/api/boards/{board}/home",
            "Make this board your home board (what / opens for you)",
            None,
        ),
        // sections
        (
            "get",
            "/api/boards/{board}/sections",
            "A board's sections, top first. The first is untitled; the rest are named categories.",
            None,
        ),
        (
            "post",
            "/api/boards/{board}/sections",
            "Add a named category at the bottom",
            Some(r("SectionInput")),
        ),
        (
            "patch",
            "/api/boards/{board}/sections/{section}",
            "Rename a category, or collapse or expand it",
            Some(r("SectionInput")),
        ),
        (
            "delete",
            "/api/boards/{board}/sections/{section}",
            "Remove a category. Its items move to the bottom of the top section, or with ?items=delete go with it.",
            None,
        ),
        // items
        ("get", "/api/boards/{board}/items", "Items on a board", None),
        (
            "post",
            "/api/boards/{board}/items",
            "Add an item. Size defaults to the widget's; position to the first free spot.",
            Some(r("ItemInput")),
        ),
        ("get", "/api/boards/{board}/items/{item}", "One item", None),
        (
            "patch",
            "/api/boards/{board}/items/{item}",
            "Change an item: only what you send changes",
            Some(r("ItemInput")),
        ),
        (
            "delete",
            "/api/boards/{board}/items/{item}",
            "Remove an item",
            None,
        ),
        (
            "get",
            "/api/items/{item}/data",
            "What an item shows right now (its widget's data), to check it works",
            None,
        ),
        // widgets
        (
            "get",
            "/api/widgets",
            "Every kind of item, briefly. ?q= narrows it down.",
            None,
        ),
        (
            "get",
            "/api/widgets/{kind}",
            "One kind of item: its options (type, default, choices, range), sizes, how to write each kind of value, and the integrations you could attach",
            None,
        ),
        // apps
        (
            "get",
            "/api/apps",
            "App links in the catalogue (app and bookmark items point at these)",
            None,
        ),
        ("post", "/api/apps", "Add an app link", Some(r("AppInput"))),
        (
            "patch",
            "/api/apps/{app}",
            "Change an app: only what you send changes",
            Some(r("AppInput")),
        ),
        ("delete", "/api/apps/{app}", "Remove an app", None),
        // integrations
        (
            "get",
            "/api/integration-kinds",
            "Kinds of service Hearth connects to. ?q= narrows it down.",
            None,
        ),
        (
            "get",
            "/api/integration-kinds/{kind}",
            "One kind: the secrets it needs, its usual port, and the widgets that show it",
            None,
        ),
        ("get", "/api/integrations", "Integrations you can see", None),
        (
            "post",
            "/api/integrations",
            "Add an integration. With \"test\": true, nothing is saved unless it connects.",
            Some(r("IntegrationInput")),
        ),
        (
            "get",
            "/api/integrations/{integration}",
            "An integration's settings. Secrets show only for public kinds (usernames); others are null when saved.",
            None,
        ),
        (
            "patch",
            "/api/integrations/{integration}",
            "Change an integration: only what you send changes. With \"test\": true, nothing changes unless it connects.",
            Some(r("IntegrationPatch")),
        ),
        (
            "post",
            "/api/integrations/{integration}/test",
            "Check Hearth can reach a saved integration",
            None,
        ),
        (
            "delete",
            "/api/integrations/{integration}",
            "Remove an integration",
            None,
        ),
        // tokens
        ("get", "/api/tokens", "Your API tokens", None),
        (
            "post",
            "/api/tokens",
            "Make an API token. It's shown only in this answer.",
            Some(
                json!({ "type": "object", "required": ["name"], "properties": { "name": { "type": "string", "description": "What it's for" } } }),
            ),
        ),
        (
            "delete",
            "/api/tokens/{token}",
            "Revoke one of your API tokens",
            None,
        ),
        // the rest
        (
            "get",
            "/api/manage",
            "Everything the Manage pages show: boards, apps, integrations, search engines, server settings, and for administrators users and groups",
            None,
        ),
    ]
}

fn param(path: &str, name: &str) -> Value {
    let what = match name {
        "board" => "Board id or name",
        "section" => "Section id, or a category's name",
        "item" => "Item id, or a unique start of it (at least 4 characters)",
        "app" => "App id or name",
        "integration" => "Integration id or name",
        "kind" if path.starts_with("/api/widgets") => "Widget kind, such as clock",
        "kind" => "Integration kind, such as sonarr",
        _ => "Id",
    };
    json!({ "name": name, "in": "path", "required": true, "schema": { "type": "string" }, "description": what })
}

fn build() -> Value {
    let mut paths = Map::new();
    for (method, path, summary, body) in ops() {
        let params: Vec<Value> = path
            .split('/')
            .filter_map(|seg| seg.strip_prefix('{').and_then(|s| s.strip_suffix('}')))
            .map(|n| param(path, n))
            .collect();
        let mut op = json!({
            "summary": summary,
            "responses": {
                "200": { "description": "Done. Changes answer with the thing as saved." },
                "default": { "description": "Something's wrong; the message says what would work.", "content": { "application/json": { "schema": r("Error") } } },
            },
        });
        if !params.is_empty() {
            op["parameters"] = json!(params);
        }
        if path.ends_with("/sections/{section}") && method == "delete" {
            op["parameters"].as_array_mut().unwrap().push(json!({
                "name": "items", "in": "query", "schema": { "type": "string", "enum": ["move", "delete"], "default": "move" } }));
        }
        if matches!(path, "/api/widgets" | "/api/integration-kinds") {
            op["parameters"] = json!([{ "name": "q", "in": "query", "schema": { "type": "string" }, "description": "Only those whose kind, name or description contains this" }]);
        }
        if let Some(schema) = body {
            op["requestBody"] = json!({ "required": true, "content": { "application/json": { "schema": schema } } });
        }
        let entry = paths.entry(path.to_string()).or_insert_with(|| json!({}));
        entry[method] = op;
    }
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Hearth",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "Configure Hearth, a start page for your home server, without its web interface.\n\n\
                Boards hold sections; sections hold items. Each item is a widget (`GET /api/widgets`) with options, \
                a size and a position. A board is a grid of `appearance.columnCount` columns (10 by default); rows are \
                half as tall as a column is wide (`rowsPerCell`: 2), so an item with w 2 and h 4 is square. Items are at \
                least 2 rows tall. x and y count from 0 at the top left of their section.\n\n\
                Anything can be named instead of given by id: boards, sections, apps, integrations, and an item by the \
                start of its id. Option values may be JSON or text as a person would type it (\"true\", \"a,b\", an \
                app's name, a place name); `GET /api/widgets/{kind}` lists `valueFormats`.\n\n\
                Errors are `{\"error\": \"...\"}` with a message that says what would work.",
        },
        "servers": [{ "url": "/" }],
        "security": [{ "bearer": [] }, { "apiKey": [] }],
        "paths": paths,
        "components": {
            "securitySchemes": {
                "bearer": { "type": "http", "scheme": "bearer", "description": "An API token (hearth_...) from your profile page or `hearth token create`." },
                "apiKey": { "type": "apiKey", "in": "header", "name": "X-Api-Key" },
            },
            "schemas": schemas(),
        },
    })
}

fn schemas() -> Value {
    json!({
        "Error": { "type": "object", "properties": { "error": { "type": "string" } } },
        "BoardPatch": { "type": "object", "additionalProperties": false, "properties": {
            "name": { "type": "string" },
            "public": { "type": "boolean" },
            "appearance": { "type": "object", "description": "Only the settings to change. pageTitle, metaTitle, logoImageUrl, faviconImageUrl, \
                scene (one of GET /api/boards/{board} scenes, random, or custom with backgroundImageUrl), backgroundImageUrl, shuffleGroup (the section a random scene comes from; empty for all), shuffleMinutes (how often it changes: 0 every visit, 15, 60, 360, 1440), blur (0-40), glass (0-90), \
                dim (0-90) (each null for the scene's own, set so text stays readable), accent (a CSS colour; empty for the scene's), columnCount (1-24), itemRadius (xs|sm|md|lg|xl), font (the display font: bricolage, outfit, manrope, geist, fraunces, newsreader, literata or instrument-serif), customCss, disableStatus, headerTitle (full|compact|hidden), headerSearch (bar|icon|hidden), headerAlign (left|center), headerSize (normal|slim), headerWeather (off|now|forecast), headerWeatherSide (right|left), headerWeatherOptions (an object: location {name, latitude, longitude}, isFormatFahrenheit, forecastDayCount 1-7, showFeelsLike, showTodayRange, showUv, showCurrentWindSpeed, useImperialSpeed, animateIcons, dateFormat: ddd (short weekday, the default), dddd, MMMM D, dddd, D MMMM, MMM D, D MMM, DD/MM/YYYY, MM/DD/YYYY, DD/MM or MM/DD)." },
        } },
        "SectionInput": { "type": "object", "additionalProperties": false, "properties": {
            "name": { "type": "string" }, "collapsed": { "type": "boolean" } } },
        "ItemInput": { "type": "object", "additionalProperties": false, "properties": {
            "kind": { "type": "string", "description": "The widget (GET /api/widgets). Required when adding; can't change later." },
            "options": { "type": "object", "description": "Options to set, checked against the widget. null resets one to its default." },
            "section": { "type": "string", "description": "Section id or category name. Default: the top section." },
            "x": { "type": "integer", "minimum": 0 }, "y": { "type": "integer", "minimum": 0 },
            "w": { "type": "integer", "minimum": 1, "description": "Columns" },
            "h": { "type": "integer", "minimum": 2, "description": "Rows, half a column tall each" },
            "integrations": { "type": "array", "items": { "type": "string" }, "description": "Integration ids or names. Replaces what's attached." },
            "title": { "type": "string", "description": "Shown above the item; empty for none." },
        } },
        "AppInput": { "type": "object", "properties": {
            "name": { "type": "string" },
            "href": { "type": "string", "description": "Where it opens (http or https)" },
            "iconUrl": { "type": "string", "description": "A Dashboard Icons name (jellyfin) or an image address" },
            "description": { "type": "string" },
            "pingUrl": { "type": "string", "description": "Address to check for the up/down light; default href" },
        } },
        "IntegrationInput": { "type": "object", "required": ["kind", "name", "url"], "properties": {
            "kind": { "type": "string", "description": "GET /api/integration-kinds" },
            "name": { "type": "string" },
            "url": { "type": "string", "description": "Address Hearth uses to reach it" },
            "externalUrl": { "type": "string", "description": "Address links open in the browser, if different" },
            "app": { "type": "string", "description": "An app's id or name to link it to" },
            "secrets": { "type": "object", "additionalProperties": { "type": "string" }, "description": "Secret kind → value, such as {\"apiKey\": \"...\"}. GET /api/integration-kinds/{kind} lists them." },
            "test": { "type": "boolean", "description": "Check the connection first, and save nothing if it fails" },
        } },
        "IntegrationPatch": { "type": "object", "additionalProperties": false, "properties": {
            "name": { "type": "string" }, "url": { "type": "string" }, "externalUrl": { "type": "string" },
            "app": { "type": "string", "description": "An app's id or name; empty for none" },
            "secrets": { "type": "object", "additionalProperties": { "type": "string" }, "description": "Secrets to change; others keep their saved values" },
            "test": { "type": "boolean" },
        } },
    })
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, header};
    use tower::ServiceExt;

    use super::*;
    use crate::web::router;

    /// Every documented path and method is a real route: it answers with JSON, not the
    /// "nothing here" page or 405.
    #[tokio::test]
    async fn every_documented_route_exists() {
        let (state, dir) = crate::web::test_state().await;
        let app = router(state);
        for (method, path, _, _) in ops() {
            let uri: String = path
                .split('/')
                .map(|s| if s.starts_with('{') { "x" } else { s })
                .collect::<Vec<_>>()
                .join("/");
            let req = Request::builder()
                .method(method.to_uppercase().as_str())
                .uri(&uri)
                .header("x-hearth", "1")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap();
            let res = app.clone().oneshot(req).await.unwrap();
            let json = res
                .headers()
                .get(header::CONTENT_TYPE)
                .is_some_and(|v| v.to_str().unwrap_or("").contains("json"));
            assert!(
                json && res.status() != 405,
                "{method} {path} isn't a route (got {})",
                res.status()
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn spec_lists_path_parameters() {
        let s = build();
        let p = &s["paths"]["/api/boards/{board}/items/{item}"]["patch"]["parameters"];
        assert_eq!(p.as_array().unwrap().len(), 2);
    }
}
