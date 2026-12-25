# Hearth

![A Hearth board on the Aurora wallpaper, with a clock, weather, calendar, air quality, app links, a news feed, a to-do list and a countdown](docs/screenshot.webp)

A start page for your home server: a port of [Homarr](https://homarr.dev) to Rust. You get boards of apps and widgets, wired to the services you run, and you arrange them in the browser by dragging and resizing. There are no YAML files to edit.

It's a single Rust binary that keeps its state in one SQLite file. It uses Homarr's model and names: the same integration kinds, widget kinds and widget options, and the same permissions.

The wallpaper collection includes painted landscapes drawn in SVG (**Dusk**, **Aurora**, **Tide**, **Grove**, **Ember** and **Bloom**), modern architecture and nature photography, public-domain paintings, abstract art, and Omarchy theme wallpapers. Each has its own frosted-glass palette, so items and dialogs pick up the colour of the scene behind them. All built-in images are bundled for offline use. Choose **Random** and the board picks one for you, from every section or just one, and moves on to another every visit, every 15 minutes, hour, 6 hours or day. Any board can use your own image instead.

## Running it

```sh
docker build -t hearth .
docker run -d --name hearth -p 7575:7575 -v hearth-data:/data hearth
```

Open http://localhost:7575 and create the administrator account. Hearth makes a first board called `home`. There's a Compose file in [`deploy/docker-compose.example.yml`](deploy/docker-compose.example.yml).

The image has a health check: every 30 seconds it runs `/hearth healthcheck`, which asks `/healthz` whether Hearth and its database answer. `docker ps` shows the result. Monitors such as Uptime Kuma can watch `/healthz` too.

Without Docker, `cargo run --release` serves on port 7575 and keeps its data in `./data`.

| Variable | Default | |
| --- | --- | --- |
| `HEARTH_BIND` | `0.0.0.0:7575` | Address and port to listen on. |
| `HEARTH_DATA_DIR` | `data` (`/data` in Docker) | The database, the secret key and uploaded images. |
| `HEARTH_SECRET_KEY` | generated | 64 hex characters that encrypt integration secrets. If it isn't set, Hearth generates a key and stores it as `secret.key` in the data folder. Back that file up along with the database. |

## How it's organised

- **Manage** (from the avatar menu, or `/manage`) holds what boards are built from:
  - **Apps:** links with an icon, and an address to check whether each one is up.
  - **Integrations:** connections to your services, with **Test connection**. Secrets are encrypted at rest and never sent back to the browser.
  - **Boards, search engines, users, groups** and **server settings**.
- **Boards** are made of sections: untitled ones, and collapsible categories. Each section holds a grid of items. Press **E** (or the pencil) to edit: drag and resize items, add items and categories, and open an item's settings. Changes save as you go. Each board has its own settings for title, logo, scene, glass, accent, columns, custom CSS and who can see it.
- **Permissions** work as in Homarr:
  - Groups hold global permissions, such as creating boards or using all integrations. The **admin** permission covers everything.
  - Boards and integrations can also be shared with particular users or groups.
  - A public board can be viewed without logging in. Its items show their data, but nothing can be changed.
  - Acting through an integration, like pausing a download or switching off ad blocking, needs "interact" access to that integration.
- **Search:** press Ctrl K (or /) on a board to find apps and boards. Type a search engine's short name and a space to use it, like `g cats`. Overseerr and Jellyseerr can be search engines too.

## API and command line

Everything you can set up in the browser, you can also set up through Hearth's API: boards, sections, items and their options, apps and integrations. It's meant just as much for scripts and AI assistants like Claude.

**Tokens.** Calls work as a user, with an **API token**. Make one on your profile page under **API tokens**, or on the server itself without the web interface:

```sh
docker exec hearth /hearth token create --user <your name> --name laptop
```

To give an AI assistant access, make it its own token and name it after the assistant. Then you can see when it was last used and revoke it on its own.

**The API.** Send the token as `Authorization: Bearer hearth_…` or `X-Api-Key: hearth_…`. `GET /api` says where to start, and `GET /api/openapi.json` describes every endpoint. For example:

```sh
curl -H "X-Api-Key: $TOKEN" http://nas:7575/api/widgets/weather          # its options
curl -H "X-Api-Key: $TOKEN" http://nas:7575/api/boards/home/items \
     -H 'Content-Type: application/json' \
     -d '{"kind": "weather", "options": {"location": "Lisbon"}, "h": 3}'
```

You can name things instead of giving their ids: boards, sections, apps, integrations, and an item by the start of its id. Option values can be JSON, or text the way a person would type it, such as `"true"`, `"a,b"`, an app's name or a place name. An item gets its widget's default size and the first free spot unless you say otherwise. Every change is checked on the server, and a mistake comes back as `{"error": …}` listing what would have worked.

**MCP.** Hearth is also an MCP server at `/mcp`, so an assistant gets Hearth's tools (add an item, connect Sonarr, restyle a board, and so on) with instructions on how boards work. It takes the same tokens. In Claude Code:

```sh
claude mcp add --transport http hearth http://<server>:7575/mcp --header "Authorization: Bearer hearth_…"
```

In Claude Desktop, which needs a bridge to send the header, add this to `claude_desktop_config.json`:

```json
{ "mcpServers": { "hearth": { "command": "npx",
  "args": ["-y", "mcp-remote", "http://<server>:7575/mcp", "--header", "Authorization: Bearer hearth_…"] } } }
```

Connectors added in claude.ai sign in with OAuth, which Hearth doesn't offer, so use one of the two above.

**The command line.** The `hearth` binary wraps the same API:

```sh
hearth login http://<server>:7575 --token hearth_…   # or --user and --password to make a token
hearth boards list
hearth widgets list                                  # every kind of item; `widgets show clock` for its options
hearth items add home weather --set location=Lisbon --size 2x3
hearth apps add --name Jellyfin --href http://nas:8096 --icon jellyfin
hearth items add home app --set appId=Jellyfin
hearth integrations add sonarr --name Sonarr --url http://nas:8989 --secret apiKey=…
hearth items add home calendar --integration Sonarr
hearth boards set home scene=aurora columnCount=12
```

Every command prints JSON. `hearth --help` explains the grid and lists more examples, and every command has its own `--help`. `hearth api` calls any endpoint directly, for users, groups, permissions, search engines and server settings. `hearth login` saves the address and token in `~/.config/hearth/cli.json`, readable only by you; `HEARTH_URL` and `HEARTH_TOKEN`, or `--server` and `--token`, override it.

## Integrations and widgets

Hearth supports all 95 of Homarr's integrations:

- **Downloads:** qBittorrent, Transmission, Deluge, SABnzbd, NZBGet, aria2, slskd.
- **The *arrs:** Sonarr, Radarr, Lidarr, Readarr, Prowlarr, Jackett, Bazarr and Sportarr.
- **Media servers:** Jellyfin, Emby, Plex.
- **Requests:** Overseerr, Jellyseerr, Seerr.
- **Ad blocking:** Pi-hole, AdGuard Home, Technitium.
- **Smart home:** Home Assistant, Homey.
- **System health:** Proxmox, TrueNAS, Unraid, Synology, OpenMediaVault, Glances, Dash.
- **Networking:** UniFi, OPNsense, pfSense, Gluetun, Traefik.
- **And more:** Uptime Kuma, Immich, Paperless-ngx, Nextcloud, ntfy, Gotify, iCal feeds, and about forty services that feed the **Stats** widget.

Two more are Hearth's own, since Homarr has neither: **Tautulli**, for who is streaming from Plex, and **OrbitWatch**, for who is reading or listening in BookOrbit. Both show up in the **Current media server streams** widget and feed the **Stats** widget.

It also has 67 of Homarr's 68 widgets. The one missing is the AI assistant. Find them under **Add item** in edit mode. The kind picker under Manage → Integrations → New integration lists what each integration can show.

Where Hearth differs from Homarr:

- Some pickers that Homarr fills from the service are plain text fields here. These include smart-home entities, Immich albums and Umami websites.
- Photos from services that need a login are sent inside the widget's data rather than through an image proxy.
- Homarr's "advanced" full-screen views aren't ported.
- The interface is English only.

Home servers often use self-signed certificates, so status checks and integrations accept any certificate.

The **Docker containers** widget needs the Docker socket mounted, for example `-v /var/run/docker.sock:/var/run/docker.sock`. Only administrators can see it or use it. The **System disks** widget shows a health-monitoring integration's disks when one is attached; otherwise it shows the disks mounted in the container, so mount a host drive read-only to include it. The **System resources** widget charts a health-monitoring integration (Dash., Glances, OpenMediaVault, Synology, TrueNAS or Unraid) when one is attached, and the machine Hearth runs on otherwise.

## Development

```sh
dev/run.sh
```

This builds and runs Hearth in Docker (the only requirement) at http://127.0.0.1:7575, with its own data in `data/dev`. Saving any file rebuilds and restarts Hearth, and open pages reload themselves. The first run downloads the development image and compiles the dependencies, which takes a few minutes; after that, the build output is kept in a Docker volume.

- `dev/run.sh --local` uses the Rust toolchain on your machine instead, which builds faster. Install [watchexec](https://github.com/watchexec/watchexec) (`brew install watchexec`) for rebuild-on-save.
- `dev/run.sh --forge` is `--local` compiled with [Forge](https://github.com/0xtlt/forge), a drop-in for cargo with its own code generator and a build cache shared between worktrees. It's optional: CI and the Docker image use regular Rust, so run `cargo test` before you push. Forge only supports certain Rust versions, and builds with a different one if it doesn't support the version in `rust-toolchain.toml`; `rforge doctor` shows which it uses, and `rforge self-update` updates it. To install it (this also adds Rust 1.101.0, which it uses by default):

  ```sh
  curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/0xtlt/forge/v0.2.4/install.sh | sh -s -- --version v0.2.4
  ```
- `dev/run.sh --once` builds and runs once, without watching. Any other arguments (like `--release`) go to cargo.
- Run the tests with `cargo test`.
- Lint the browser JavaScript (`static/`, the widgets, and inline scripts in `templates/`) with `npm install` once, then `npm run lint` (`npm run lint:fix` fixes what it can). The rules live in `eslint.config.js`; CI runs them on every push and pull request.

**Dev container:** open the repo in VS Code (or anything else that supports dev containers) and choose *Reopen in Container*. You get the same development image (Rust and watchexec) with rust-analyzer, already configured. Inside the container, run `dev/run.sh` for rebuild-on-save and live reload. Port 7575 is forwarded to your machine.

| Path | What's there |
| --- | --- |
| `src/scenes.rs` | The background scenes: ridgelines, forests, waves and dunes, generated from fixed seeds |
| `src/board.rs` | Sections and apps in SQLite, validation, backup and restore |
| `src/status.rs` | Background status checks |
| `src/integrations.rs` | One function per service |
| `src/widgets.rs` | Weather and machine resources |
| `src/web.rs`, `src/pages.rs` | Routes, JSON API, server-rendered pages |
| `static/app.css` | Glass, scene layers, layout |
| `static/app.js` | Clock, search, status lights, stats, weather, meters |
| `static/edit.js` | Edit mode, drag and drop, dialogs, the Settings page |

Every change the pages make goes through `/api/*` with an `X-Hearth: 1` header, which a cross-site form can't send. Requests with an API token don't need it, because a browser never adds a token by itself. The board editor saves a whole board at once; scripts change one thing at a time through `src/web/edit_api.rs`, and both go through the same checks in `boards::clean_item`. `src/web/openapi.rs` describes the API, and a test checks every path it lists is a real route. `src/web/mcp.rs` is the MCP server: each tool is a request to the API with the caller's token. `src/cli/` is the command line, a thin layer over the API.

## Credits

Hearth is a port of [Homarr](https://homarr.dev) (Apache License 2.0): its integrations and widgets follow Homarr's source, rewritten in Rust. Some of the idea comes from [Homepage](https://gethomepage.dev) too. The board grid is [Gridstack.js](https://gridstackjs.com) (MIT). Icons come from [Dashboard Icons](https://github.com/homarr-labs/dashboard-icons), loaded from jsDelivr. The fonts are Inter, Bricolage Grotesque, Outfit, Manrope, Geist, Fraunces, Newsreader, Literata and Instrument Serif (SIL Open Font License). See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for copyrights and licenses.

## License

Hearth is free software under the [GNU Affero General Public License v3.0](LICENSE) or any later version. If you run a modified version for other people over a network, you must offer them its source code. The code it is ported from, and the bundled library, fonts and wallpapers, keep their own licenses; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
