# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

Self-hosters in general: people who run a NAS or home server, install Hearth themselves, and build their own boards. Hearth is a public open-source project, not one household's setup.

Two kinds of people use a board:

- **The owner/administrator** installs Hearth, connects services, and arranges boards. They are comfortable with Docker and their own services, but should never have to edit YAML.
- **Viewers** are other users, groups, or anonymous visitors to a public board. They look and launch, and act through an integration only where they have "interact" access.

AI assistants are also a real audience. They set up boards through the API, CLI, and MCP server, using a token made for them.

## Product Purpose

Hearth is a start page for a home server. It holds boards of apps and widgets, wired to the services the user runs, and arranged in the browser by dragging and resizing. It shows at a glance whether things are up and what they are doing, and gets the user to them quickly.

Success: someone installs it with one container, makes a useful board without reading docs or touching config files, and keeps it as the page they open many times a day.

## Positioning

- One Rust binary and one SQLite file, with no YAML. Everything is set up in the browser.
- Everything the browser can do, the API can do too, with an OpenAPI spec, a CLI that prints JSON, and an MCP server that tells assistants how boards work. An AI assistant is a supported way to build and restyle boards, not an afterthought.
- A board sits on a scene, either a painted or photographic wallpaper, and the glass palette is taken from that scene.
- It started as a port of Homarr and keeps Homarr's model and names (integration kinds, widget kinds and options, permissions). Hearth is **free to diverge** from Homarr, including in the model, where something works better.

## Operating Context

- **Primary viewing contexts:** a desktop browser's start page or new tab, opened many times a day, and a phone used at home or over a VPN. Wall and kiosk displays are not a primary target.
- **Editing:** press **E** or the pencil on a board, then drag and resize items, add items and categories, and open item settings. Changes save as you go. Ctrl K or / opens search, and search engines have short prefixes (`g cats`).
- **Management:** `/manage` holds apps, integrations (with Test connection), boards, search engines, users, groups, and server settings.
- **Deployment:** Docker (port 7575, `/data` volume), with a health check at `/healthz`. Home servers often use self-signed certificates, so checks accept any certificate.
- **Development:** `dev/run.sh` rebuilds on save, and open pages reload themselves. Pages are rendered on the server from `templates/`, with plain JS and CSS in `static/`.

## Capabilities and Constraints

- Supports 92 integrations (downloads, the *arrs, media servers, requests, ad blocking, smart home, system health, networking, and more) and 66 of Homarr's 67 widgets. The AI assistant widget is not ported.
- Integration secrets are encrypted at rest and never sent back to the browser.
- Permissions: global group permissions (with admin covering everything), plus per-board and per-integration sharing with users or groups. Public boards can be viewed without login and are read-only.
- Built-in wallpapers are bundled for offline use. Boards can use a random wallpaper that rotates on a schedule, or a custom image. Each board has its own title, logo, scene, glass, accent, columns, custom CSS, and visibility.
- Known gaps compared with Homarr: some pickers are plain text fields, there are no "advanced" full-screen views, and the interface is English only.
- The Docker containers widget needs the socket mounted and is admin-only.

## Brand Commitments

- **Name:** Hearth.
- **Voice (binding):** plain, calm, British English everywhere, in the UI, errors, docs, API messages, and commit messages ("colour", "centred"). Use short sentences, name things concretely, and avoid jargon and hype. Errors say what went wrong and what would have worked.
- **Terminology:** use Homarr's names for integrations, widget kinds, and permissions, plus Hearth's own words: board, section, category, item, app, integration, scene, glass.

## Evidence on Hand

- `docs/screenshot.webp`: a real board on the Aurora wallpaper.
- `static/wallpapers/` with `credits.txt`: bundled wallpapers and their attributions.
- `README.md` and `docs/PORTING.md`: product and porting documentation.
- There are no testimonials, user counts, benchmarks, or press. Do not invent any.

## Product Principles

1. **Configure by doing.** Anything you can set up should be done directly in the browser, never with a config file.
2. **The API is a first-class interface.** Every capability in the UI is reachable through the API, CLI, and MCP, with errors that say what would have worked.
3. **A glance, then a click.** A board's job is to show status and get you to a service quickly. It is opened many times a day, so it must load fast and stay calm.
4. **Self-contained and offline.** One binary, one file of state, bundled assets. Nothing depends on a third-party service unless the user connects one.
5. **Homarr is a starting point, not a ceiling.** Keep what works and change what doesn't.
