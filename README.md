# Hearth

A start page for your home server, in the spirit of [Homarr](https://homarr.dev): every app you run on one board, with status lights and live numbers from the services that have them. You arrange it in the browser by dragging things around. There are no YAML files to edit.

It's a single Rust binary (a few MB) that keeps its state in one SQLite file.

The backgrounds are painted landscapes drawn in SVG: **Dusk**, **Aurora**, **Tide**, **Grove**, **Ember** and **Bloom**. Each one comes with its own frosted-glass palette, so the cards, chips and dialogs pick up the colour of the scene behind them. You can also use your own image, either by address or by uploading it.

## Running it

```sh
docker build -t hearth .
docker run -d --name hearth -p 7575:7575 -v hearth-data:/data -e HEARTH_PASSWORD=change-me hearth
```

Then open http://localhost:7575. On an empty board, choose **Start from an example** to get something to rearrange, or **Add a section** to start from scratch. There's a Compose file in [`deploy/docker-compose.example.yml`](deploy/docker-compose.example.yml).

Without Docker: `cargo run --release` serves on port 7575 and keeps its data in `./data`.

### Settings from the environment

| Variable | Default | |
| --- | --- | --- |
| `HEARTH_PASSWORD` | none | With a password set, changing the board needs a login. **Without one, anyone who can open the page can change it.** |
| `HEARTH_PRIVATE` | off | Set to `1` to also require the login to see the board. |
| `HEARTH_BIND` | `0.0.0.0:7575` | Address and port to listen on. |
| `HEARTH_DATA_DIR` | `data` (`/data` in Docker) | Where the SQLite database and uploaded background live. |

Everything else (background, glass, greeting, search engine, weather, which disk to show) is under **Settings** in the page itself.

## Using it

- **Edit mode:** the pencil button, or press `E`. In edit mode you can drag cards between sections, drag sections by their handle, click a card to change it, and add apps or sections. Press `Esc` or **Done** to leave.
- **Icons:** type any name from [Dashboard Icons](https://dashboardicons.com) (`jellyfin`, `home-assistant`, `github-light`…) or paste an image address. As you type an app's name, Hearth fills in the matching icon, and the matching integration if there is one.
- **Search:** press `/`. Typing filters your apps as you go. Press Enter to open the only remaining match, or to search the web with your chosen engine.
- **Status lights:** Hearth checks each app every 30 seconds (you can change this in Settings). An app counts as up if it answers at all below a server error, so a login page still shows green. Hover the light to see the response time. You can give an app a separate address to check, such as an internal one.
- **Sections** can be cards or a compact list of links, and either can span the full width of the board.
- **Backup:** Settings → Download backup saves the board, the settings and the API keys as JSON. Restoring a backup replaces the current board.

## Integrations

Pick one under **Live stats** when editing an app. The API address defaults to the app's address.

| Service | Shows | Needs |
| --- | --- | --- |
| Sonarr, Radarr, Lidarr, Readarr | Wanted, queued, library size | API key |
| Prowlarr | Indexers, enabled | API key |
| Jellyfin, Emby | Playing, movies, series | API key |
| Plex | Playing, libraries | Plex token |
| Tautulli | Streams, transcoding, bandwidth | API key |
| Overseerr / Jellyseerr | Pending, processing, available requests | API key |
| qBittorrent | Down and up speed, leeching, torrents | Username and password |
| Pi-hole (v6) | Queries, blocked, blocked % | App password |
| AdGuard Home | Queries, blocked, blocked % | Username and password |
| OrbitWatch | Reading and listening now, latest | Username and password, if set |

Readings are cached for 15 seconds, so several open tabs don't multiply the load. API keys stay on the server: the edit form only shows whether one is saved, and leaving the field empty keeps it.

Home servers often use self-signed certificates, so status checks and integrations accept any certificate.

## Header widgets

- **Weather** comes from [Open-Meteo](https://open-meteo.com) and needs no API key. Search for a place in Settings. The place's coordinates are sent to Open-Meteo every 10 minutes.
- **CPU, memory and disk** are the machine Hearth runs on. In Docker, CPU and memory are the host's, but the disk is whatever is mounted in the container. To show a host drive, mount it read-only (for example `/mnt/storage:/host/storage:ro`) and set **Disk to show** to that path.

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
