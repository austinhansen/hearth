# Porting Homarr integrations and widgets to Hearth

Hearth follows Homarr's model and naming: the same integration kinds (`sonarr`, `qBittorrent`,
`piHole`, …), secret kinds (`apiKey`, `username`, …), widget kinds (`calendar`,
`mediaRequests-requestList`, …), and widget option keys. When you port one, read Homarr's
TypeScript and carry over its behaviour (endpoints, field mapping, edge cases). Don't make
it up from memory of the service's API.

Homarr's source (sparse checkout): `packages/integrations/src/<name>/`,
`packages/widgets/src/<widget>/`, `packages/definitions/src/`,
`packages/api/src/router/widgets/`, `packages/translation/src/lang/en.json` (labels).

## Integrations

- `src/integrations/defs.rs` lists every kind, generated from Homarr. Don't edit it.
- Each kind has `src/integrations/adapters/<kind lowercased>.rs` with
  `pub fn register(r: &mut Registry)`. Insert closures into the capability maps of
  `Registry` (`src/integrations/mod.rs`) for what the kind can do:
  `test`, `version`, `calendar`, `downloads`, `download_action`, `dns_summary`, `dns_toggle`,
  `media_sessions`, `media_requests`, `media_request_stats`, `media_request_action`,
  `media_search`, `media_releases`, `organizer_missing`, `organizer_queue`, `indexers`,
  `indexers_test_all`, `health_system`, `health_cluster`, `notifications`,
  `smart_home_state`, `smart_home_action`, `network_controller`, `firewall`, `transcoding`,
  `ups`, `vpn`, `stats`, and `extra` for data only one widget uses, keyed by
  `(kind, "name")`.
- The typed shapes live in `src/integrations/types.rs` and mirror Homarr's interfaces. Where
  a capability takes or returns `serde_json::Value`, build camelCase JSON that matches
  Homarr's TypeScript type for it.
- Use `Context` helpers: `c.url(path)`, `c.external_url(path)` for links people click,
  `c.secret("apiKey")?`, `c.has_secret(..)`, `c.get/post/request(..)`, `c.json(req)`,
  `c.ok(req)`, `c.text(req)`, `c.authed(method, path)` (the kind's declared HTTP auth). Errors
  are `integrations::Error`, and `?` converts reqwest and serde errors. Status codes map to
  user-facing messages.
- Every kind should register `test` (a cheap authenticated call), and `stats` (a few headline
  numbers) when Homarr's stats widget supports it.
- Write unit tests for the parsing/mapping: put sample JSON (from Homarr's spec files or
  the service's docs) in the test, and check the mapped result. No network in tests.
- Reference implementations: `adapters/sonarr.rs`, `adapters/qbittorrent.rs`,
  `adapters/pihole.rs`, `adapters/util.rs` (helpers).

## Widgets

- Each kind has `src/widgets/kinds/<kind lowercased, '-' as '_'>.rs` with `register`.
  Add a `WidgetDef` (name, description, icon, size, refresh seconds, accepted integrations,
  options), and if it needs the server, a `data` loader and an `actions` handler.
- Option keys and defaults follow Homarr's `createOptions`. The inputs are in
  `widgets::Input`: switch, text, textarea, number, slider, select, multiSelect, orderedMultiSelect,
  multiText, location, app, apps, timezone, dateTime. `.when("switchKey")` shows an option
  only while that switch is on.
- `WidgetCtx::each(&REGISTRY.<capability>, cache_key, ttl, |f, ctx| f(ctx, args))` runs a
  capability on every attached integration at once and returns per-integration results
  (`{ integration, data | error }`), which is the shape the renderers expect.
- Actions must check permission with `c.for_action(integration_id)?`, which allows only
  people with "interact" on that integration.
- The renderer is `static/widgets/<kind lowercased>.js`:
  `Hearth.widget("<kind>", { render(ctx) { … } })`. Use `Hearth.h` to build elements,
  `Hearth.W.put(ctx.el, …)` to replace content (it skips nulls),
  `Hearth.W.pending(ctx)` for loading/error states, and `Hearth.W.needsIntegrations(ctx)`.
  Formatting: `Hearth.bytes`, `speed`, `num`, `duration`, `ago`. Icons: `Hearth.icon(name)`
  (see the list in `static/hearth.js`; add none there. If you need another, draw it inline
  in your own file).
- Styles go in `static/widgets/<kind lowercased>.css` (bundled automatically). Use the
  design tokens: `--ink`, `--ink-2`, `--ink-3`, `--accent`, `--well`, `--edge`, `--up`,
  `--down`, `--r-pill`, `--serif`. Widgets sit on frosted glass over a painted background,
  so prefer translucent wells (`background: var(--well)`) to solid fills.
- Reference implementations: `downloads`, `calendar`, `dnsHoleControls` (Rust and JS).

## Rules for parallel work

- Only edit the files for the kinds you were given. Don't change shared files
  (`integrations/mod.rs`, `types.rs`, `defs.rs`, `widgets/mod.rs`, `hearth.js`, `board.js`,
  `app.css`, the module lists). If you truly need a shared change, say what and why in your
  report instead.
- `cargo build` and `cargo test` must pass, with no new warnings in your files.
- Copy for people (labels, help, errors) is plain and specific: sentence case, active voice,
  errors say what went wrong and what to do.
