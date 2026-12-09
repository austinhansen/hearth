//! The `hearth` command line. With no command (or `serve`) it runs the server. `token`
//! works on the server's own database, to make the first API token without the web UI.
//! Everything else talks to a running Hearth over its API, with an API token, and prints JSON.
//! Each command is one or two API calls: finding things by name, checking option values and
//! placing items all happen on the server (src/web/edit_api.rs), so scripts that call the API
//! directly get the same help.

mod client;

use clap::{Args, Parser, Subcommand};
use serde_json::{Map, Value, json};

use client::{CliResult, Client, Saved, enc};

const ABOUT: &str = "Hearth, a start page for your home server. Run with no command to serve it.";

const LONG_ABOUT: &str = "\
Hearth, a start page for your home server.

Run with no command (or `hearth serve`) to start the server. Every other command changes a
running Hearth through its API, as the user an API token belongs to, and prints JSON.

GETTING A TOKEN
  In the web interface: your profile page, under API tokens.
  On the server, without the web interface (in Docker: docker exec <container> /hearth ...):
    hearth token create --user <name> --name <what it's for>
  Then, wherever you run commands:
    hearth login http://<server>:7575 --token hearth_...

FINDING YOUR WAY
  hearth boards list                 boards you can see
  hearth items list <board>          what's on a board, with ids, sizes and positions
  hearth widgets list                every kind of item you can add; `widgets show <kind>` for options
  hearth integrations kinds          services Hearth connects to; `integrations kind <kind>` for secrets
  hearth apps list                   app links in the catalogue

LAYOUT
  A board is a grid of `columnCount` columns (10 by default). Rows are half as tall as a
  column is wide, so an item 2 columns wide and 4 rows tall is square. Items are at least 2
  rows tall. Sizes are COLUMNSxROWS (--size 2x3), positions COLUMN,ROW from 0 (--at 0,4).
  Leave both out and an item gets its widget's default size and the first free spot.

EXAMPLES
  hearth items add home clock --set timezone=Europe/Paris
  hearth items add home weather --set location=Lisbon --size 2x3
  hearth apps add --name Jellyfin --href http://nas:8096 --icon jellyfin
  hearth items add home app --set appId=Jellyfin --size 1x2
  hearth integrations add sonarr --name Sonarr --url http://nas:8989 --secret apiKey=...
  hearth items add home calendar --integration Sonarr
  hearth boards set home scene=aurora columnCount=12

Anything else the web interface can do is under `hearth api` (see `hearth api --help`).
Every command is a call to Hearth's API, described at <address>/api/openapi.json.";

#[derive(Parser)]
#[command(name = "hearth", version, about = ABOUT, long_about = LONG_ABOUT)]
pub struct Cli {
    /// Hearth's address, such as http://localhost:7575. Default: what `hearth login` saved.
    #[arg(long, global = true, env = "HEARTH_URL", value_name = "URL")]
    server: Option<String>,
    /// An API token. Default: what `hearth login` saved.
    #[arg(long, global = true, env = "HEARTH_TOKEN", hide_env_values = true)]
    token: Option<String>,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the Hearth server (the default with no command)
    Serve,
    /// Check the server on this machine answers (Docker's HEALTHCHECK runs this)
    #[command(
        long_about = "Check the Hearth server on this machine answers and can reach its database.\n\n\
        Asks http://127.0.0.1:<port>/healthz, the port taken from HEARTH_BIND (7575 by default).\n\
        Exits 0 when healthy, 1 when not. The Docker image runs it as its HEALTHCHECK."
    )]
    Healthcheck,
    /// Make, list or revoke API tokens in this server's own database (run on the server)
    #[command(subcommand)]
    Token(TokenCmd),
    /// Save the address and an API token for the commands that follow
    #[command(
        long_about = "Save Hearth's address and an API token for the commands that follow.\n\n\
        Give a token made on the profile page or with `hearth token create`, or a username and\n\
        password to make a new token for this machine. Saved to ~/.config/hearth/cli.json\n\
        (or $HEARTH_CLI_CONFIG), readable only by you."
    )]
    Login {
        /// Hearth's address, such as http://localhost:7575. Give an existing token with --token.
        address: String,
        /// Log in as this user to make a new token (instead of --token)
        #[arg(long, requires = "password")]
        user: Option<String>,
        #[arg(long, requires = "user")]
        password: Option<String>,
        /// Name for a new token
        #[arg(long, default_value = "hearth command line")]
        name: String,
    },
    /// Forget the saved address and token
    Logout,
    /// Show who the token belongs to and what they may do
    Whoami,
    /// List, show, create, rename, delete and restyle boards
    #[command(subcommand)]
    Boards(BoardsCmd),
    /// Sections on a board: an untitled one at the top, and named categories
    #[command(subcommand)]
    Sections(SectionsCmd),
    /// Items on a board: apps, widgets, and their options, size and position
    #[command(subcommand)]
    Items(ItemsCmd),
    /// The kinds of item you can add, and their options
    #[command(subcommand)]
    Widgets(WidgetsCmd),
    /// App links in the catalogue (items of kind `app` point at these)
    #[command(subcommand)]
    Apps(AppsCmd),
    /// Connections to other services (Sonarr, Jellyfin, Home Assistant, …)
    #[command(subcommand)]
    Integrations(IntegrationsCmd),
    /// Call any API endpoint: users, groups, permissions, search engines, server settings
    #[command(
        long_about = "Call any of Hearth's API endpoints and print the answer.\n\n\
        `hearth api GET /api/openapi.json` describes the API. Changes take a JSON body\n\
        (inline, @file, or - for stdin), for example:\n\
          hearth api PATCH /api/boards/home/items/abcd '{\"options\":{\"showSeconds\":true}}'\n\
          hearth api PUT /api/server-settings '{\"homeBoardId\":\"...\",\"statusInterval\":30}'\n\
          hearth api POST /api/users '{\"name\":\"sam\",\"password\":\"...\",\"groups\":[]}'\n\
        `hearth api GET /api/manage` shows users, groups, search engines and settings."
    )]
    Api {
        /// GET, POST, PUT or DELETE
        method: String,
        /// Path starting with /api/
        path: String,
        /// JSON body: inline, @file, or - for stdin
        body: Option<String>,
    },
}

#[derive(Subcommand)]
enum TokenCmd {
    /// Make a token for a user and print it (shown only this once)
    Create {
        #[arg(long)]
        user: String,
        /// What the token is for
        #[arg(long, default_value = "hearth command line")]
        name: String,
    },
    /// List a user's tokens
    List {
        #[arg(long)]
        user: String,
    },
    /// Revoke one of a user's tokens
    Revoke {
        #[arg(long)]
        user: String,
        id: String,
    },
}

#[derive(Subcommand)]
enum BoardsCmd {
    /// Boards you can see, with your access to each
    List,
    /// A board's settings, sections and items
    Show {
        board: String,
    },
    /// Make a new, empty board
    Create {
        name: String,
        /// Visible to people who aren't logged in
        #[arg(long)]
        public: bool,
    },
    /// Copy a board, with everything on it, under a new name
    Duplicate {
        board: String,
        new_name: String,
    },
    Rename {
        board: String,
        new_name: String,
    },
    /// Delete a board and everything on it
    Delete {
        board: String,
        /// Really delete it
        #[arg(long)]
        yes: bool,
    },
    /// Change a board's appearance (`boards show` lists the settings), or public=true|false
    #[command(long_about = "Change a board's appearance with key=value pairs.\n\n\
        Settings: pageTitle, metaTitle, logoImageUrl, faviconImageUrl, scene, backgroundImageUrl,\n\
        shuffleGroup (a section; empty for all) and shuffleMinutes (0, 15, 60, 360 or 1440) for a\n\
        random scene,\n\
        blur (0-40), glass (0-90) and dim (0-90), each \"scene\" for the scene's own,\n\
        accent (a CSS colour, empty for the scene's),\n\
        columnCount (1-24), itemRadius (xs|sm|md|lg|xl), font (bricolage, outfit, manrope,\n\
        geist, fraunces, newsreader, literata or instrument-serif), customCss, disableStatus,\n\
        headerTitle (full|compact|hidden), headerSearch (bar|icon|hidden), headerAlign\n\
        (left|center), headerSize (normal|slim), headerWeather (off|now|forecast),\n\
        headerWeatherSide (right|left),\n\
        headerWeatherOptions (JSON: location {name, latitude, longitude},\n\
        isFormatFahrenheit, forecastDayCount, showFeelsLike, showTodayRange, showUv,\n\
        showCurrentWindSpeed, useImperialSpeed, animateIcons, dateFormat: ddd or a weather\n\
        widget dateFormat), and\n\
        public (true|false). scene is one of the names `boards show` lists under scenes,\n\
        random (a built-in scene that changes every shuffleMinutes), or custom with a\n\
        backgroundImageUrl.")]
    Set {
        board: String,
        #[arg(required = true, value_name = "KEY=VALUE")]
        settings: Vec<String>,
    },
    /// Make this board your home board (what / opens for you)
    Home {
        board: String,
    },
}

#[derive(Subcommand)]
enum SectionsCmd {
    List {
        board: String,
    },
    /// Add a named category (it goes at the bottom)
    Add {
        board: String,
        name: String,
    },
    Rename {
        board: String,
        section: String,
        new_name: String,
    },
    /// Collapse or expand a category
    Collapse {
        board: String,
        section: String,
        /// Expand it instead
        #[arg(long)]
        open: bool,
    },
    /// Remove a category; its items move to the top section unless you pass --with-items
    Remove {
        board: String,
        section: String,
        #[arg(long)]
        with_items: bool,
    },
}

#[derive(Args)]
struct ItemArgs {
    /// Set an option: key=value (repeatable). `hearth widgets show <kind>` lists them.
    #[arg(long = "set", value_name = "KEY=VALUE")]
    set: Vec<String>,
    /// Size as COLUMNSxROWS, such as 2x3. Rows are half a column tall.
    #[arg(long)]
    size: Option<String>,
    /// Position as COLUMN,ROW from 0. Default: the first free spot.
    #[arg(long)]
    at: Option<String>,
    /// Section id or category name. Default: the top section.
    #[arg(long)]
    section: Option<String>,
    /// Attach an integration by name or id (repeatable). On update, replaces what's attached.
    #[arg(long = "integration", value_name = "NAME_OR_ID")]
    integrations: Vec<String>,
    /// Title shown above the item (empty for none)
    #[arg(long)]
    title: Option<String>,
}

#[derive(Subcommand)]
enum ItemsCmd {
    /// Items on a board: id, kind, section, position, size, options
    List {
        board: String,
    },
    /// One item (by id or a unique start of it)
    Show {
        board: String,
        item: String,
    },
    /// Add an item
    Add {
        board: String,
        /// Widget kind, such as app, clock, weather, calendar (`hearth widgets list`)
        kind: String,
        #[command(flatten)]
        args: ItemArgs,
    },
    /// Change an item's options, size, position, section, integrations or title
    Update {
        board: String,
        item: String,
        #[command(flatten)]
        args: ItemArgs,
        /// Reset an option to its default (repeatable)
        #[arg(long, value_name = "KEY")]
        unset: Vec<String>,
        /// Detach every integration
        #[arg(long, conflicts_with = "integrations")]
        no_integrations: bool,
    },
    Remove {
        board: String,
        item: String,
    },
    /// What the item shows right now (its widget's data), to check it works
    Data {
        board: String,
        item: String,
    },
}

#[derive(Subcommand)]
enum WidgetsCmd {
    /// Every kind of item: kind, name, description, default size
    List {
        /// Only those whose kind, name or description contains this
        search: Option<String>,
    },
    /// One kind in full: options (type, default, choices), sizes, integrations it takes
    Show { kind: String },
}

#[derive(Subcommand)]
enum AppsCmd {
    List,
    /// Add an app link
    Add {
        #[arg(long)]
        name: String,
        /// Where it opens
        #[arg(long)]
        href: String,
        /// A Dashboard Icons name (jellyfin) or an image address
        #[arg(long, default_value = "")]
        icon: String,
        #[arg(long, default_value = "")]
        description: String,
        /// Address to check for the up/down light (default: href)
        #[arg(long, default_value = "")]
        ping: String,
    },
    /// Change an app; only what you pass changes
    Update {
        /// App id or name
        app: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        href: Option<String>,
        #[arg(long)]
        icon: Option<String>,
        #[arg(long)]
        description: Option<String>,
        #[arg(long)]
        ping: Option<String>,
    },
    Remove {
        app: String,
    },
}

#[derive(Subcommand)]
enum IntegrationsCmd {
    /// Kinds of service Hearth connects to
    Kinds {
        search: Option<String>,
    },
    /// One kind: the secrets it needs, its default port, and the widgets that use it
    Kind {
        kind: String,
    },
    /// Integrations you can see
    List,
    Show {
        integration: String,
    },
    /// Add an integration; it's tested first unless you pass --no-test
    Add {
        kind: String,
        #[arg(long)]
        name: String,
        /// Address Hearth uses to reach it
        #[arg(long)]
        url: String,
        /// Address links open in the browser, if different
        #[arg(long, default_value = "")]
        external_url: String,
        /// Link it to an app (id or name)
        #[arg(long)]
        app: Option<String>,
        /// A secret: kind=value, such as apiKey=... (repeatable). `integrations kind` lists them.
        #[arg(long = "secret", value_name = "KIND=VALUE")]
        secrets: Vec<String>,
        #[arg(long)]
        no_test: bool,
    },
    /// Change an integration; only what you pass changes. Tested first unless --no-test.
    Update {
        integration: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        url: Option<String>,
        #[arg(long)]
        external_url: Option<String>,
        #[arg(long)]
        app: Option<String>,
        #[arg(long = "secret", value_name = "KIND=VALUE")]
        secrets: Vec<String>,
        #[arg(long)]
        no_test: bool,
    },
    /// Check Hearth can reach it with the saved address and secrets
    Test {
        integration: String,
    },
    Remove {
        integration: String,
    },
}

/// What `main` should do.
pub enum Run {
    Serve,
    Done(i32),
}

pub async fn main() -> Run {
    let cli = Cli::parse();
    let (url, token) = (cli.server, cli.token);
    let result = match cli.cmd {
        None | Some(Cmd::Serve) => return Run::Serve,
        Some(Cmd::Token(t)) => token_cmd(t).await,
        Some(Cmd::Login {
            address,
            user,
            password,
            name,
        }) => login(address, token, user, password, name).await,
        Some(Cmd::Logout) => client::forget().map(|had| json!({ "loggedOut": had })),
        // main() normally runs this before parsing; this covers `hearth --server … healthcheck`.
        Some(Cmd::Healthcheck) => crate::healthcheck::run().map(|()| Value::Null),
        Some(cmd) => match Client::connect(url, token) {
            Ok(c) => remote(&c, cmd).await,
            Err(e) => Err(e),
        },
    };
    match result {
        Ok(v) => {
            if !v.is_null() {
                println!("{}", serde_json::to_string_pretty(&v).unwrap());
            }
            Run::Done(0)
        }
        Err(e) => {
            eprintln!("hearth: {e}");
            Run::Done(1)
        }
    }
}

// --- on the server -----------------------------------------------------------------------------

async fn token_cmd(t: TokenCmd) -> CliResult<Value> {
    let cfg = crate::config::Config::from_env()?;
    if !cfg.data_dir.join("hearth.db").exists() {
        return Err(format!(
            "there's no Hearth database in {}. Run this where Hearth runs (in Docker: docker exec <container> /hearth token ...), \
             or set HEARTH_DATA_DIR.",
            cfg.data_dir.display()
        ));
    }
    let pool = crate::db::open(&cfg.data_dir)
        .await
        .map_err(|e| e.to_string())?;
    let user_id = |name: String| {
        let pool = pool.clone();
        async move {
            crate::people::for_login(&pool, &name)
                .await
                .map_err(|e| e.to_string())?
                .map(|(u, _)| u.id)
                .ok_or_else(|| format!("there's no user “{name}”"))
        }
    };
    match t {
        TokenCmd::Create { user, name } => {
            let uid = user_id(user.clone()).await?;
            let name = crate::tokens::valid_name(&name)?;
            let (id, token) = crate::tokens::create(&pool, &uid, &name)
                .await
                .map_err(|e| e.to_string())?;
            Ok(
                json!({ "id": id, "name": name, "user": user, "token": token,
                       "next": "hearth login <address> --token <token>" }),
            )
        }
        TokenCmd::List { user } => {
            let uid = user_id(user).await?;
            Ok(json!(
                crate::tokens::list(&pool, &uid)
                    .await
                    .map_err(|e| e.to_string())?
            ))
        }
        TokenCmd::Revoke { user, id } => {
            let uid = user_id(user).await?;
            if !crate::tokens::revoke(&pool, &uid, &id)
                .await
                .map_err(|e| e.to_string())?
            {
                return Err(format!("that user has no token {id}"));
            }
            Ok(json!({ "revoked": id }))
        }
    }
}

// --- logging in ------------------------------------------------------------------------------

async fn login(
    address: String,
    token: Option<String>,
    user: Option<String>,
    password: Option<String>,
    name: String,
) -> CliResult<Value> {
    let url = client::normalize_url(&address)?;
    let token = match (token, user, password) {
        (_, Some(user), Some(password)) => {
            token_with_password(&url, &user, &password, &name).await?
        }
        (Some(t), _, _) => t,
        _ => return Err("give --token, or --user and --password to make a new token".into()),
    };
    let c = Client::with(&url, &token)?;
    let me = c
        .get("/api/me")
        .await
        .map_err(|e| format!("couldn't log in: {e}"))?;
    let path = client::save(&Saved {
        url: url.clone(),
        token,
    })?;
    Ok(json!({ "url": url, "user": me["name"], "isAdmin": me["isAdmin"], "savedTo": path }))
}

/// Log in like the web page does, then make an API token with that session.
async fn token_with_password(
    url: &str,
    user: &str,
    password: &str,
    name: &str,
) -> CliResult<String> {
    let http = client::http();
    let res = http
        .post(format!("{url}/login"))
        .form(&[("name", user), ("password", password)])
        .send()
        .await
        .map_err(|e| format!("can't reach Hearth at {url}: {e}"))?;
    let cookie = res
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with("hearth_session="))
        .and_then(|v| v.split(';').next())
        .map(str::to_string)
        .ok_or("that username and password didn't work")?;
    let res = http
        .post(format!("{url}/api/tokens"))
        .header(reqwest::header::COOKIE, &cookie)
        .header("X-Hearth", "1")
        .json(&json!({ "name": name }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let v: Value = res.json().await.map_err(|e| e.to_string())?;
    // Sign that browser-style session out again; the token is what's kept.
    let _ = http
        .post(format!("{url}/logout"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await;
    v["token"].as_str().map(str::to_string).ok_or_else(|| {
        v["error"]
            .as_str()
            .unwrap_or("couldn't make a token")
            .to_string()
    })
}

// --- everything else -------------------------------------------------------------------------

async fn remote(c: &Client, cmd: Cmd) -> CliResult<Value> {
    match cmd {
        Cmd::Whoami => c.get("/api/me").await,
        Cmd::Boards(b) => boards(c, b).await,
        Cmd::Sections(s) => sections(c, s).await,
        Cmd::Items(i) => items(c, i).await,
        Cmd::Widgets(w) => widgets(c, w).await,
        Cmd::Apps(a) => apps(c, a).await,
        Cmd::Integrations(i) => integrations(c, i).await,
        Cmd::Api { method, path, body } => api(c, &method, &path, body).await,
        Cmd::Serve | Cmd::Token(_) | Cmd::Login { .. } | Cmd::Logout | Cmd::Healthcheck => {
            unreachable!("handled in main")
        }
    }
}

fn board_path(board: &str) -> String {
    format!("/api/boards/{}", enc(board))
}

/// `key=value` pairs, values as typed: the server reads them by each setting's type.
fn pairs(list: &[String], what: &str) -> CliResult<Map<String, Value>> {
    let mut out = Map::new();
    for kv in list {
        let (k, v) = kv
            .split_once('=')
            .ok_or_else(|| format!("{what} “{kv}” should look like key=value"))?;
        out.insert(k.trim().to_string(), json!(v));
    }
    Ok(out)
}

async fn boards(c: &Client, cmd: BoardsCmd) -> CliResult<Value> {
    match cmd {
        BoardsCmd::List => c.get("/api/boards").await,
        BoardsCmd::Show { board } => c.get(&board_path(&board)).await,
        BoardsCmd::Create { name, public } => {
            c.post("/api/boards", &json!({ "name": name, "public": public }))
                .await
        }
        BoardsCmd::Duplicate { board, new_name } => {
            c.post(
                &format!("{}/duplicate", board_path(&board)),
                &json!({ "name": new_name }),
            )
            .await
        }
        BoardsCmd::Rename { board, new_name } => {
            c.patch(&board_path(&board), &json!({ "name": new_name }))
                .await
        }
        BoardsCmd::Delete { board, yes } => {
            if !yes {
                return Err(format!(
                    "this deletes board “{board}” and everything on it. Add --yes to go ahead."
                ));
            }
            c.delete(&board_path(&board)).await?;
            Ok(json!({ "deleted": board }))
        }
        BoardsCmd::Set { board, settings } => {
            let mut appearance = pairs(&settings, "setting")?;
            let mut body = json!({});
            if let Some(p) = appearance.remove("public") {
                body["public"] = json!(matches!(
                    p.as_str().unwrap_or("").to_ascii_lowercase().as_str(),
                    "true" | "yes" | "on" | "1"
                ));
            }
            if !appearance.is_empty() {
                body["appearance"] = Value::Object(appearance);
            }
            c.patch(&board_path(&board), &body).await
        }
        BoardsCmd::Home { board } => {
            c.post(&format!("{}/home", board_path(&board)), &json!({}))
                .await?;
            Ok(json!({ "home": board }))
        }
    }
}

async fn sections(c: &Client, cmd: SectionsCmd) -> CliResult<Value> {
    let path =
        |board: &str, section: &str| format!("{}/sections/{}", board_path(board), enc(section));
    match cmd {
        SectionsCmd::List { board } => c.get(&format!("{}/sections", board_path(&board))).await,
        SectionsCmd::Add { board, name } => {
            c.post(
                &format!("{}/sections", board_path(&board)),
                &json!({ "name": name }),
            )
            .await
        }
        SectionsCmd::Rename {
            board,
            section,
            new_name,
        } => {
            c.patch(&path(&board, &section), &json!({ "name": new_name }))
                .await
        }
        SectionsCmd::Collapse {
            board,
            section,
            open,
        } => {
            c.patch(&path(&board, &section), &json!({ "collapsed": !open }))
                .await
        }
        SectionsCmd::Remove {
            board,
            section,
            with_items,
        } => {
            let items = if with_items { "delete" } else { "move" };
            c.delete(&format!("{}?items={items}", path(&board, &section)))
                .await
        }
    }
}

/// `2x3` → (2, 3).
fn parse_size(s: &str) -> CliResult<(u32, u32)> {
    let wrong = || format!("size “{s}” should look like 2x3 (columns x rows)");
    let (w, h) = s.split_once(['x', 'X']).ok_or_else(wrong)?;
    let n = |v: &str| v.trim().parse::<u32>().ok().filter(|n| *n > 0);
    n(w).zip(n(h)).ok_or_else(wrong)
}

/// `0,4` → (0, 4).
fn parse_at(s: &str) -> CliResult<(u32, u32)> {
    let wrong = || format!("position “{s}” should look like 0,4 (column,row)");
    let (x, y) = s.split_once(',').ok_or_else(wrong)?;
    x.trim()
        .parse()
        .ok()
        .zip(y.trim().parse().ok())
        .ok_or_else(wrong)
}

/// An item's changes as the API takes them.
fn item_body(args: ItemArgs, unset: &[String], no_integrations: bool) -> CliResult<Value> {
    let mut options = pairs(&args.set, "option")?;
    for k in unset {
        options.insert(k.clone(), Value::Null);
    }
    let mut body = json!({});
    if !options.is_empty() {
        body["options"] = Value::Object(options);
    }
    if let Some(s) = &args.size {
        let (w, h) = parse_size(s)?;
        (body["w"], body["h"]) = (json!(w), json!(h));
    }
    if let Some(a) = &args.at {
        let (x, y) = parse_at(a)?;
        (body["x"], body["y"]) = (json!(x), json!(y));
    }
    if let Some(s) = args.section {
        body["section"] = json!(s);
    }
    if !args.integrations.is_empty() || no_integrations {
        body["integrations"] = json!(args.integrations);
    }
    if let Some(t) = args.title {
        body["title"] = json!(t);
    }
    Ok(body)
}

async fn items(c: &Client, cmd: ItemsCmd) -> CliResult<Value> {
    let path = |board: &str, item: &str| format!("{}/items/{}", board_path(board), enc(item));
    match cmd {
        ItemsCmd::List { board } => c.get(&format!("{}/items", board_path(&board))).await,
        ItemsCmd::Show { board, item } => c.get(&path(&board, &item)).await,
        ItemsCmd::Add { board, kind, args } => {
            let mut body = item_body(args, &[], false)?;
            body["kind"] = json!(kind);
            c.post(&format!("{}/items", board_path(&board)), &body)
                .await
        }
        ItemsCmd::Update {
            board,
            item,
            args,
            unset,
            no_integrations,
        } => {
            c.patch(
                &path(&board, &item),
                &item_body(args, &unset, no_integrations)?,
            )
            .await
        }
        ItemsCmd::Remove { board, item } => c.delete(&path(&board, &item)).await,
        ItemsCmd::Data { board, item } => {
            let found = c.get(&path(&board, &item)).await?;
            let id = found["id"].as_str().unwrap_or_default();
            Ok(c.get(&format!("/api/items/{}/data", enc(id))).await?["data"].clone())
        }
    }
}

fn search(q: &Option<String>) -> String {
    q.as_deref()
        .map(|q| format!("?q={}", enc(q)))
        .unwrap_or_default()
}

async fn widgets(c: &Client, cmd: WidgetsCmd) -> CliResult<Value> {
    match cmd {
        WidgetsCmd::List { search: q } => c.get(&format!("/api/widgets{}", search(&q))).await,
        WidgetsCmd::Show { kind } => c.get(&format!("/api/widgets/{}", enc(&kind))).await,
    }
}

async fn apps(c: &Client, cmd: AppsCmd) -> CliResult<Value> {
    match cmd {
        AppsCmd::List => c.get("/api/apps").await,
        AppsCmd::Add {
            name,
            href,
            icon,
            description,
            ping,
        } => {
            let body = json!({ "name": name, "href": href, "iconUrl": icon, "description": description, "pingUrl": ping });
            let r = c.post("/api/apps", &body).await?;
            Ok(json!({ "id": r["id"], "name": name }))
        }
        AppsCmd::Update {
            app,
            name,
            href,
            icon,
            description,
            ping,
        } => {
            let mut body = Map::new();
            for (k, v) in [
                ("name", name),
                ("href", href),
                ("iconUrl", icon),
                ("description", description),
                ("pingUrl", ping),
            ] {
                if let Some(v) = v {
                    body.insert(k.into(), json!(v));
                }
            }
            c.patch(&format!("/api/apps/{}", enc(&app)), &Value::Object(body))
                .await
        }
        AppsCmd::Remove { app } => {
            c.delete(&format!("/api/apps/{}", enc(&app))).await?;
            Ok(json!({ "removed": app }))
        }
    }
}

async fn integrations(c: &Client, cmd: IntegrationsCmd) -> CliResult<Value> {
    let path = |i: &str| format!("/api/integrations/{}", enc(i));
    match cmd {
        IntegrationsCmd::Kinds { search: q } => {
            c.get(&format!("/api/integration-kinds{}", search(&q)))
                .await
        }
        IntegrationsCmd::Kind { kind } => {
            c.get(&format!("/api/integration-kinds/{}", enc(&kind)))
                .await
        }
        IntegrationsCmd::List => c.get("/api/integrations").await,
        IntegrationsCmd::Show { integration } => c.get(&path(&integration)).await,
        IntegrationsCmd::Add {
            kind,
            name,
            url,
            external_url,
            app,
            secrets,
            no_test,
        } => {
            let body = json!({
                "kind": kind, "name": name, "url": url, "externalUrl": external_url, "app": app,
                "secrets": pairs(&secrets, "secret")?, "test": !no_test,
            });
            let r = c.post("/api/integrations", &body).await?;
            Ok(json!({ "id": r["id"], "name": name, "kind": kind, "tested": !no_test }))
        }
        IntegrationsCmd::Update {
            integration,
            name,
            url,
            external_url,
            app,
            secrets,
            no_test,
        } => {
            let mut body = json!({ "secrets": pairs(&secrets, "secret")?, "test": !no_test });
            for (k, v) in [
                ("name", name),
                ("url", url),
                ("externalUrl", external_url),
                ("app", app),
            ] {
                if let Some(v) = v {
                    body[k] = json!(v);
                }
            }
            c.patch(&path(&integration), &body).await
        }
        IntegrationsCmd::Test { integration } => {
            let r = c
                .post(&format!("{}/test", path(&integration)), &json!({}))
                .await?;
            if r["ok"].as_bool() != Some(true) {
                return Err(format!(
                    "{integration} can't be reached: {}",
                    r["message"].as_str().unwrap_or("no details")
                ));
            }
            Ok(r)
        }
        IntegrationsCmd::Remove { integration } => {
            c.delete(&path(&integration)).await?;
            Ok(json!({ "removed": integration }))
        }
    }
}

async fn api(c: &Client, method: &str, path: &str, body: Option<String>) -> CliResult<Value> {
    let method: reqwest::Method = method
        .to_ascii_uppercase()
        .parse()
        .map_err(|_| format!("“{method}” isn't an HTTP method"))?;
    if !path.starts_with("/api") {
        return Err("the path starts with /api/, such as /api/manage".into());
    }
    let body = match body.as_deref() {
        None => None,
        Some("-") => {
            let mut s = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut s)
                .map_err(|e| e.to_string())?;
            Some(s)
        }
        Some(b) if b.starts_with('@') => Some(
            std::fs::read_to_string(&b[1..]).map_err(|e| format!("can't read {}: {e}", &b[1..]))?,
        ),
        Some(b) => Some(b.to_string()),
    };
    let body: Option<Value> = match body {
        Some(b) => Some(serde_json::from_str(&b).map_err(|e| format!("the body isn't JSON: {e}"))?),
        None => None,
    };
    c.call(method, path, body.as_ref()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_is_consistent() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }

    #[test]
    fn no_command_means_serve() {
        let cli = Cli::try_parse_from(["hearth"]).unwrap();
        assert!(cli.cmd.is_none());
    }

    #[test]
    fn parses_sizes_and_positions() {
        assert_eq!(parse_size("2x3").unwrap(), (2, 3));
        assert!(parse_size("2").is_err());
        assert!(parse_size("0x3").is_err());
        assert_eq!(parse_at("1,6").unwrap(), (1, 6));
    }

    #[test]
    fn item_changes_become_one_request() {
        let cli = Cli::try_parse_from([
            "hearth",
            "items",
            "update",
            "home",
            "abcd",
            "--set",
            "timezone=Europe/Paris",
            "--unset",
            "showSeconds",
            "--size",
            "2x3",
            "--integration",
            "Sonarr",
        ])
        .unwrap();
        let Some(Cmd::Items(ItemsCmd::Update {
            args,
            unset,
            no_integrations,
            ..
        })) = cli.cmd
        else {
            panic!()
        };
        let body = item_body(args, &unset, no_integrations).unwrap();
        assert_eq!(
            body,
            json!({ "options": { "timezone": "Europe/Paris", "showSeconds": null }, "w": 2, "h": 3, "integrations": ["Sonarr"] })
        );
    }
}
