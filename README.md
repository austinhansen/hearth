# Hearth

A start page for your home server: a port of [Homarr](https://homarr.dev) to Rust. You get boards of apps and widgets, wired to the services you run, and you arrange them in the browser by dragging and resizing. There are no YAML files to edit.

It's a single Rust binary that keeps its state in one SQLite file. It uses Homarr's model and names: the same integration kinds, widget kinds and widget options, and the same permissions.

The backgrounds are painted landscapes drawn in SVG: **Dusk**, **Aurora**, **Tide**, **Grove**, **Ember** and **Bloom**. Each has its own frosted-glass palette, so items and dialogs pick up the colour of the scene behind them. Any board can use your own image instead.

## Running it

```sh
docker build -t hearth .
docker run -d --name hearth -p 7575:7575 -v hearth-data:/data hearth
```

Open http://localhost:7575 and create the administrator account. Hearth makes a first board called `home`. There's a Compose file in [`deploy/docker-compose.example.yml`](deploy/docker-compose.example.yml).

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

## Integrations and widgets

Hearth supports all 92 of Homarr's integrations:

- **Downloads:** qBittorrent, Transmission, Deluge, SABnzbd, NZBGet, aria2, slskd.
- **The *arrs:** Sonarr, Radarr, Lidarr, Readarr, Prowlarr, Jackett, Bazarr and Sportarr.
- **Media servers:** Jellyfin, Emby, Plex.
- **Requests:** Overseerr, Jellyseerr, Seerr.
- **Ad blocking:** Pi-hole, AdGuard Home, Technitium.
- **Smart home:** Home Assistant, Homey.
- **System health:** Proxmox, TrueNAS, Unraid, Synology, OpenMediaVault, Glances, Dash.
- **Networking:** UniFi, OPNsense, Gluetun, Traefik.
- **And more:** Uptime Kuma, Immich, Paperless-ngx, Nextcloud, ntfy, Gotify, iCal feeds, and about forty services that feed the **Stats** widget.

It also has 66 of Homarr's 67 widgets. The one missing is the AI assistant. Find them under **Add item** in edit mode. The kind picker under Manage → Integrations → New integration lists what each integration can show.

Where Hearth differs from Homarr:

- Some pickers that Homarr fills from the service are plain text fields here. These include smart-home entities, Immich albums and Umami websites.
- Photos from services that need a login are sent inside the widget's data rather than through an image proxy.
- Homarr's "advanced" full-screen views aren't ported.
- The interface is English only.

Home servers often use self-signed certificates, so status checks and integrations accept any certificate.

The **Docker containers** widget needs the Docker socket mounted, for example `-v /var/run/docker.sock:/var/run/docker.sock`. Only administrators can see it or use it. The **System disks** widget shows the disks mounted in the container, so mount a host drive read-only to include it.

## Development

```sh
dev/run.sh
```

This builds and runs Hearth in Docker (the only requirement) at http://127.0.0.1:7575, with its own data in `data/dev`. Saving any file rebuilds and restarts Hearth, and open pages reload themselves. The first run downloads the development image and compiles the dependencies, which takes a few minutes; after that, the build output is kept in a Docker volume.

- `dev/run.sh --local` uses the Rust toolchain on your machine instead, which builds faster. Install [watchexec](https://github.com/watchexec/watchexec) (`brew install watchexec`) for rebuild-on-save.
- `dev/run.sh --once` builds and runs once, without watching. Any other arguments (like `--release`) go to cargo.
- Run the tests with `cargo test`.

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

Every change goes through `/api/*` with an `X-Hearth: 1` header, which a cross-site form can't send.

## Credits

Icons come from [Dashboard Icons](https://github.com/homarr-labs/dashboard-icons), loaded from jsDelivr. The fonts are Inter and Fraunces (SIL OFL). The idea and the general shape come from [Homarr](https://homarr.dev) and [Homepage](https://gethomepage.dev).
