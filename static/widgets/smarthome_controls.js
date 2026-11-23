// The "smartHome-controls" widget: rooms and entities from Home Assistant or Homey, with
// controls. Also defines Hearth.SmartHome, shared with the entity state and automation widgets
// (this file sorts before theirs in the bundle).

Hearth.SmartHome = (() => {
  const { h, icon, toast, sheet, field } = Hearth;

  // A few line icons the shared set doesn't have, drawn on the same 24px grid.
  const EXTRA = {
    bulb: '<path d="M9 18h6M10 21h4M12 3a6 6 0 0 0-3.5 10.9c.6.5 1 1.2 1 2V16h5v-.1c0-.8.4-1.5 1-2A6 6 0 0 0 12 3z"/>',
    fan: '<circle cx="12" cy="12" r="1.6"/><path d="M12 10.4c0-3 .8-6.4 3.2-6.4 2 0 2.4 2.6.8 4.2-1.2 1.2-2.6 1.8-4 2.2M13.6 12c3 0 6.4.8 6.4 3.2 0 2-2.6 2.4-4.2.8-1.2-1.2-1.8-2.6-2.2-4M12 13.6c0 3-.8 6.4-3.2 6.4-2 0-2.4-2.6-.8-4.2 1.2-1.2 2.6-1.8 4-2.2M10.4 12c-3 0-6.4-.8-6.4-3.2 0-2 2.6-2.4 4.2-.8 1.2 1.2 1.8 2.6 2.2 4"/>',
    thermo: '<path d="M10 14.5V5a2 2 0 0 1 4 0v9.5a4 4 0 1 1-4 0z"/><path d="M12 9v7"/>',
    blinds: '<path d="M4 4h16M5 4v12M19 4v12M5 8h14M5 12h14M5 16h14M12 16v4"/>',
    unlock: '<rect x="5" y="10.5" width="14" height="10" rx="2.5"/><path d="M8.5 10.5V7.5a3.5 3.5 0 0 1 6.8-1.2"/>',
    sparkles: '<path d="M12 3l1.8 4.7L18.5 9.5l-4.7 1.8L12 16l-1.8-4.7L5.5 9.5l4.7-1.8zM18 15l.8 2.2 2.2.8-2.2.8L18 21l-.8-2.2-2.2-.8 2.2-.8z"/>',
    gauge: '<path d="M4.5 16a8 8 0 1 1 15 0"/><path d="M12 13l3.5-4"/><circle cx="12" cy="13" r="1"/>',
    toggle: '<rect x="3" y="7" width="18" height="10" rx="5"/><circle cx="16" cy="12" r="3"/>',
    robot: '<rect x="5" y="8" width="14" height="11" rx="3"/><path d="M12 4v4M9 13h.01M15 13h.01M9.5 16h5"/>',
    camera: '<path d="M4 8h3l2-2.5h6L17 8h3v11H4z"/><circle cx="12" cy="13" r="3.5"/>',
    valve: '<path d="M4 12h5M15 12h5M9 8v8l6-4-6-4M15 8v8"/><path d="M12 4v4"/>',
    minus: '<path d="M5 12h14"/>',
    next: '<path d="M6 6l8 6-8 6zM17 6v12"/>',
    prev: '<path d="M18 6l-8 6 8 6zM7 6v12"/>',
    stop: '<rect x="7" y="7" width="10" height="10" rx="1.5"/>',
  };
  const ic = (name) => {
    if (!EXTRA[name]) return icon(name);
    const span = document.createElement("span");
    span.className = "i";
    span.setAttribute("aria-hidden", "true");
    span.innerHTML = `<svg viewBox="0 0 24 24">${EXTRA[name]}</svg>`;
    return span;
  };

  // Entity types Homarr groups by (types.ts); other domains show as read-only sensors.
  const DOMAINS = ["light", "switch", "fan", "climate", "humidifier", "cover", "valve", "lock", "alarm_control_panel", "media_player", "camera",
    "vacuum", "scene", "script", "automation", "button", "input_boolean", "input_select", "person", "binary_sensor", "sensor", "weather", "sun", "update"];
  const ALIASES = { select: "input_select", input_button: "button" };
  const toDomain = (d) => (DOMAINS.includes(d) ? d : ALIASES[d] || "sensor");

  const STATES = {
    on: "On", off: "Off", open: "Open", closed: "Closed", opening: "Opening", closing: "Closing", locked: "Locked", unlocked: "Unlocked",
    playing: "Playing", paused: "Paused", idle: "Idle", standby: "Standby", home: "Home", not_home: "Away", heat: "Heat", cool: "Cool",
    auto: "Auto", heat_cool: "Heat/cool", dry: "Dry", fan_only: "Fan", armed_home: "Armed home", armed_away: "Armed away",
    armed_night: "Armed night", disarmed: "Disarmed", triggered: "Triggered", cleaning: "Cleaning", docked: "Docked", returning: "Returning",
    recording: "Recording", streaming: "Streaming", above_horizon: "Above horizon", below_horizon: "Below horizon",
    unavailable: "Unavailable", unknown: "Unknown", partlycloudy: "Partly cloudy", cloudy: "Cloudy", sunny: "Sunny", rainy: "Rainy",
  };
  const BINARY = { door: ["Open", "Closed"], window: ["Open", "Closed"], motion: ["Detected", "Clear"], moisture: ["Wet", "Dry"], smoke: ["Smoke", "Clear"] };

  const fmt = (v, digits = 1) => (v === null || v === undefined || !isFinite(v) ? "–" : new Intl.NumberFormat(undefined, { maximumFractionDigits: digits }).format(v));
  const A = (e) => e.attributes || {};
  const features = (e) => A(e).supportedFeatures || 0;
  const has = (e, f) => (features(e) & f) !== 0;

  const isUnavailable = (e) => e.state === "unavailable" || (e.state === "unknown" && !A(e).coverPositionUnknown);
  function isActive(e) {
    if (isUnavailable(e)) return false;
    switch (toDomain(e.domain)) {
      case "cover": return A(e).coverPositionUnknown ? e.state === "opening" || e.state === "closing" : e.state !== "closed";
      case "valve": return e.state !== "closed";
      case "lock": return e.state !== "locked";
      case "person": return e.state === "home";
      case "media_player": return e.state === "playing";
      case "alarm_control_panel": return e.state !== "disarmed";
      case "vacuum": return e.state === "cleaning" || e.state === "returning";
      case "climate": return e.state !== "off";
      case "camera": return e.state === "recording" || e.state === "streaming";
      case "sensor": case "weather": case "scene": case "button": case "input_select": return true;
      case "sun": return e.state === "above_horizon";
      default: return e.state === "on";
    }
  }
  const PASSIVE = ["sensor", "binary_sensor", "person", "weather", "sun", "update"];
  const isPassive = (e) => PASSIVE.includes(toDomain(e.domain));
  const isOn = (e) => !isPassive(e) && isActive(e) && !isUnavailable(e);
  const isSensorLike = (e) => ["sensor", "binary_sensor"].includes(toDomain(e.domain));

  /** A tone name (Homarr's getStateColor), mapped to a hue in CSS. */
  function tone(e) {
    if (isUnavailable(e)) return "gray";
    const on = isActive(e);
    switch (toDomain(e.domain)) {
      case "light": case "switch": case "input_boolean": case "automation": case "script": return on ? "yellow" : "gray";
      case "climate": return { heat: "orange", cool: "blue", auto: "green", heat_cool: "yellow", dry: "orange", fan_only: "cyan" }[e.state] || "gray";
      case "cover": return on ? "violet" : "gray";
      case "fan": return on ? "cyan" : "gray";
      case "lock": return e.state === "locked" ? "green" : "red";
      case "person": return on ? "green" : "blue";
      case "media_player": return on ? "grape" : "gray";
      case "alarm_control_panel": return e.state === "triggered" ? "red" : e.state === "disarmed" ? "gray" : "green";
      case "binary_sensor":
        if (["moisture", "smoke", "problem", "safety"].includes(e.deviceClass || "")) return on ? "red" : "green";
        return on ? "orange" : "gray";
      case "vacuum": return on ? "teal" : "gray";
      case "humidifier": case "valve": return on ? "blue" : "gray";
      case "update": return on ? "orange" : "gray";
      case "camera": return on ? "red" : "gray";
      case "sun": return on ? "yellow" : "indigo";
      case "sensor":
        if (e.deviceClass === "battery") { const l = Number(e.state); return l >= 70 ? "green" : l >= 30 ? "orange" : "red"; }
        return "blue";
      default: return "blue";
    }
  }

  /** "single", "range" or null (Homarr's getClimateTemperatureMode). */
  function climateMode(e) {
    if (e.domain !== "climate" || ["dry", "fan_only", "unknown", "unavailable"].includes(e.state)) return null;
    const single = has(e, 1), range = has(e, 2);
    const reported = A(e).targetTemperatureLow !== undefined && A(e).targetTemperatureHigh !== undefined;
    if (range && (e.state === "heat_cool" || !single || (e.state === "auto" && reported))) return "range";
    return single ? "single" : null;
  }

  /** Homarr's formatEntityState. */
  function stateText(e) {
    const a = A(e);
    if (isUnavailable(e)) return STATES[e.state] || e.state;
    switch (toDomain(e.domain)) {
      case "sensor": {
        const v = Number(e.state);
        if (e.state === "" || isNaN(v)) return STATES[e.state] || e.state;
        return `${fmt(v)}${e.unit === "%" ? "" : " "}${e.unit || ""}`.trim();
      }
      case "binary_sensor": {
        const l = BINARY[e.deviceClass || ""];
        return l ? (e.state === "on" ? l[0] : l[1]) : STATES[e.state] || e.state;
      }
      case "light": return e.state === "on" && a.brightness !== undefined ? `${a.brightness}%` : STATES[e.state] || e.state;
      case "cover": return e.state === "open" && a.position !== undefined && a.position < 100 ? `Open · ${a.position}%` : STATES[e.state] || e.state;
      case "fan": return e.state === "on" && a.percentage !== undefined ? `${a.percentage}%` : STATES[e.state] || e.state;
      case "climate": {
        if (e.state === "off") return "Off";
        const mode = climateMode(e);
        let target = "";
        if (mode === "single" && a.targetTemperature !== undefined) target = ` · ${fmt(a.targetTemperature)}°`;
        if (mode === "range" && a.targetTemperatureLow !== undefined && a.targetTemperatureHigh !== undefined) target = ` · ${fmt(a.targetTemperatureLow)}–${fmt(a.targetTemperatureHigh)}°`;
        const label = a.hvacAction === "heating" ? "Heating" : a.hvacAction === "cooling" ? "Cooling" : STATES[e.state];
        return `${label || e.state}${target}`;
      }
      case "media_player": return e.state === "playing" || e.state === "paused" ? a.mediaTitle || STATES[e.state] : STATES[e.state] || e.state;
      case "person": return e.state === "home" ? "Home" : a.zone || (e.state === "not_home" ? "Away" : e.state);
      case "weather": return `${STATES[e.state] || e.state}${a.currentTemperature !== undefined ? ` · ${fmt(a.currentTemperature)}${a.temperatureUnit || "°"}` : ""}`;
      case "update": return e.state === "on" ? `${a.latestVersion || "Update"} available` : "Up to date";
      case "scene": case "button": case "script": return a.lastTriggered ? Hearth.ago(a.lastTriggered) : "";
      default: return STATES[e.state] || e.state;
    }
  }

  function domainIcon(e) {
    switch (toDomain(e.domain)) {
      case "light": return "bulb";
      case "switch": case "input_boolean": return "toggle";
      case "fan": return "fan";
      case "climate": case "humidifier": return "thermo";
      case "cover": return "blinds";
      case "valve": return "valve";
      case "lock": return e.state === "locked" ? "lock" : "unlock";
      case "alarm_control_panel": return "shield";
      case "media_player": return e.deviceClass === "tv" ? "tv" : "music";
      case "camera": return "camera";
      case "vacuum": return "robot";
      case "scene": return "sparkles";
      case "script": case "automation": return "play";
      case "button": return "check";
      case "input_select": return "menu";
      case "person": return "user";
      case "binary_sensor": return "eye";
      case "weather": return Hearth.W.WEATHER(["sunny"].includes(e.state) ? 0 : e.state === "rainy" || e.state === "pouring" ? 61 : e.state === "snowy" ? 71 : e.state === "fog" ? 45 : e.state === "lightning" ? 95 : 3);
      case "sun": return e.state === "above_horizon" ? "sun" : "moon";
      case "update": return "download";
      default:
        if (e.deviceClass === "temperature") return "thermo";
        if (e.deviceClass === "humidity" || e.deviceClass === "moisture") return "drop";
        return "gauge";
    }
  }

  /** The one-tap action for a tile or row, if any. */
  function primaryAction(e) {
    const d = toDomain(e.domain);
    if (isUnavailable(e)) return null;
    if (["light", "switch", "fan", "input_boolean", "automation", "humidifier", "climate"].includes(d)) return { type: "toggle" };
    if (d === "cover") return has(e, 1) && has(e, 2) && !A(e).coverPositionUnknown ? { type: "toggle" } : null;
    if (d === "valve") return { type: "toggle" };
    if (["scene", "script", "button"].includes(d)) return { type: "trigger" };
    if (d === "media_player") return has(e, e.state === "playing" ? 1 : 16384) ? { type: "mediaPlayPause" } : null;
    if (d === "lock") return A(e).codeFormat ? null : { type: e.state === "locked" ? "unlock" : "lock" };
    return null;
  }

  /** A sparkline of history points. */
  function spark(points, cls = "") {
    const vals = (points || []).map((p) => p.value).filter((v) => v !== null && v !== undefined);
    if (vals.length < 2) return null;
    const min = Math.min(...vals), max = Math.max(...vals), span = max - min || 1;
    const n = points.length;
    let d = "", pen = false;
    points.forEach((p, i) => {
      if (p.value === null || p.value === undefined) { pen = false; return; }
      const x = (i / (n - 1)) * 100, y = 28 - ((p.value - min) / span) * 26;
      d += `${pen ? "L" : "M"}${x.toFixed(1)} ${y.toFixed(1)} `;
      pen = true;
    });
    const el = h("span.sh-spark" + (cls ? "." + cls : ""), { title: `24 h: ${fmt(min)} – ${fmt(max)}` });
    el.innerHTML = `<svg viewBox="0 0 100 30" preserveAspectRatio="none"><path d="${d}"/></svg>`;
    return el;
  }

  /**
   * The integration's rooms and entities, to pick from while editing. `filter(entity)` limits
   * the list; `pick(text)` gets the block or ID to use (copied to the clipboard by default).
   */
  function browse(ctx, { title = "Rooms and entities", filter = () => true, rooms = false, hint } = {}) {
    let catalog = null;
    const list = h("div.sh-catalog", h("p.widget-note", "Loading…"));
    const search = h("input", { type: "search", placeholder: "Search by name, entity ID, type or room" });
    const copy = async (text) => {
      try { await navigator.clipboard.writeText(text); toast(`Copied ${text}`); } catch { toast(text); }
    };
    const draw = () => {
      if (!catalog) return;
      const q = search.value.trim().toLowerCase();
      const areas = new Map((catalog.areas || []).map((a) => [a.id, a]));
      const hit = (...s) => !q || s.some((x) => (x || "").toLowerCase().includes(q));
      const roomRows = rooms ? (catalog.areas || []).filter((a) => hit(a.name, a.id)).map((a) =>
        h("button.sh-cat-row", { type: "button", onclick: () => copy(`areas:${a.id}`) }, ic("home"), h("span", h("b", a.name), h("small", `areas:${a.id}`)))) : [];
      const entityRows = (catalog.entities || []).filter((e) => !e.hidden && filter(e)).filter((e) => hit(e.name, e.id, e.domain, (areas.get(e.areaId) || {}).name)).slice(0, 200).map((e) =>
        h("button.sh-cat-row", { type: "button", onclick: () => copy(e.id) }, ic(domainIcon({ ...e, attributes: {} })),
          h("span", h("b", e.name), h("small", [e.id, (areas.get(e.areaId) || {}).name].filter(Boolean).join(" · ")))));
      Hearth.W.put(list, roomRows.length ? [h("h4", "Rooms"), roomRows] : null, entityRows.length ? [h("h4", "Entities"), entityRows] : null,
        !roomRows.length && !entityRows.length ? h("p.widget-note", "Nothing matches.") : null);
    };
    search.addEventListener("input", draw);
    sheet({ title, wide: true, body: [hint ? h("p.widget-note", hint) : null, field("Search", search), list].filter(Boolean), actions: [{ label: "Done" }] });
    Hearth.api("POST", `/api/items/${ctx.item.id}/action`, { op: "catalog" })
      .then((c) => { catalog = c; draw(); })
      .catch((e) => list.replaceChildren(h("p.widget-note.error", e.message)));
  }

  /** A button that opens `browse` while the board is being edited. */
  function browseButton(ctx, opts) {
    if (!ctx.editing || !ctx.canModify || !ctx.item.id || !ctx.item.integrationIds.length) return null;
    return h("button.button.small.no-drag.sh-browse", { type: "button", onclick: () => browse(ctx, opts) }, icon("search"), opts.label || "Browse");
  }

  return { ic, toDomain, isUnavailable, isActive, isOn, isPassive, isSensorLike, tone, climateMode, stateText, domainIcon, primaryAction, spark, browse, browseButton, fmt, has, STATES };
})();

Hearth.widget("smartHome-controls", {
  render(ctx) {
    const { h, icon, toast, sheet, field } = Hearth;
    const { pending, needsIntegrations, note, sized } = Hearth.W;
    const S = Hearth.SmartHome;
    const { ic } = S;
    sized(ctx);
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const o = ctx.options;
    const d = ctx.data || {};
    const browse = S.browseButton(ctx, { label: "Rooms and entities", rooms: true, hint: "Click a room or entity to copy its block, then paste it into Blocks in this item's settings." });
    if (d.error) return Hearth.W.put(ctx.el, note(d.error, "error"));
    if (!d.blocks || !d.blocks.length) {
      return Hearth.W.put(ctx.el, h("div.sh-empty", note(d.otherSource ? "These blocks belong to another integration. Choose rooms from the selected integration." : "Add rooms or entities to this widget."), browse));
    }
    const r = (d.results || [])[0];
    if (!r) return Hearth.W.put(ctx.el, h("div.skeleton"));
    if (r.error) return Hearth.W.put(ctx.el, note("Could not load smart home states: " + r.error, "error"));
    const { snapshot, history = [], forecasts = {} } = r.data;
    const entities = new Map(snapshot.entities.map((e) => [e.id, e]));
    const areas = new Map(snapshot.areas.map((a) => [a.id, a]));
    const historyOf = new Map(history.map((s) => [s.entityId, s.points]));
    const canAct = r.integration.interact && !o.readOnly && !ctx.editing;
    const blockedWhy = ctx.editing ? "Finish editing to control devices." : o.readOnly ? "This widget is read-only." : "You don't have permission to control this integration.";

    // Sections per block, each entity shown once (Homarr's block placement).
    const roomDomains = o.roomDomains || [];
    const excluded = new Set(o.excludedEntityIds || []);
    const claimed = new Set(d.blocks.filter((b) => b.kind === "entity").map((b) => b.entityId));
    const placed = new Set();
    const sections = [];
    for (const b of d.blocks) {
      if (b.kind === "entity") {
        const e = entities.get(b.entityId);
        if (!e || placed.has(e.id)) continue;
        placed.add(e.id);
        sections.push({ key: "e:" + e.id, title: null, entities: [e] });
        continue;
      }
      const ids = new Set(b.areaIds);
      const members = snapshot.entities.filter((e) => e.areaId && ids.has(e.areaId) && (!roomDomains.length || roomDomains.includes(S.toDomain(e.domain)))
        && !claimed.has(e.id) && !excluded.has(e.id) && !placed.has(e.id));
      members.forEach((e) => placed.add(e.id));
      sections.push({ key: "a:" + b.areaIds.join(","), title: b.areaIds.map((id) => (areas.get(id) || { name: id }).name).join(" + "), entities: members, areaIds: b.areaIds });
    }
    // Merge consecutive single entities into one untitled section.
    const merged = [];
    for (const s of sections) {
      const last = merged[merged.length - 1];
      if (!s.title && last && !last.title) last.entities.push(...s.entities);
      else merged.push({ ...s, entities: [...s.entities] });
    }
    const all = merged.flatMap((s) => s.entities);

    const run = async (e, action) => {
      if (!canAct) { toast(blockedWhy); return false; }
      try {
        await ctx.action({ integrationId: r.integration.id, entityId: e.id, action });
        return true;
      } catch (x) { toast(`Could not control ${e.name}: ${x.message}`); return false; }
    };

    const headerTitle = o.title || (merged.length === 1 && merged[0].title) || "";

    // --- the detail sheet: every control the entity supports --------------------------------
    function details(e) {
      const a = e.attributes || {};
      const dom = S.toDomain(e.domain);
      const parts = [];
      const btn = (label, action, iconName, primary) => h("button.button.small" + (primary ? ".primary" : ""), { type: "button", disabled: !canAct, onclick: () => run(e, action) }, iconName ? ic(iconName) : null, label);
      const slider = (label, value, min, max, step, toAction, unit = "") => {
        const out = h("output", `${S.fmt(value)}${unit}`);
        const input = h("input", { type: "range", min, max, step, value: value ?? min, disabled: !canAct });
        input.addEventListener("input", () => { out.textContent = `${S.fmt(Number(input.value))}${unit}`; });
        input.addEventListener("change", () => run(e, toAction(Number(input.value))));
        return h("label.field.sh-slider", h("span", label, out), input);
      };
      const select = (label, value, options, toAction) => {
        const s = h("select", { disabled: !canAct }, options.map((x) => h("option", { value: x, selected: x === value }, S.STATES[x] || x.replace(/_/g, " "))));
        s.addEventListener("change", () => run(e, toAction(s.value)));
        return field(label, s);
      };
      const withCode = (label, type, extra = {}) => {
        if (!a.codeFormat && !a.codeRequired) return btn(label, { type, ...extra });
        return h("button.button.small", { type: "button", disabled: !canAct, onclick: () => {
          const input = h("input", { type: a.codeFormat === "number" ? "tel" : "password", autocomplete: "off", maxlength: 32 });
          sheet({ title: label, body: field("Code", input), actions: [{ label: "Cancel" }, { spacer: true }, { label, primary: true, onClick: async (close) => { if (await run(e, { type, ...extra, code: input.value })) close(); } }] });
        } }, label);
      };
      const onOff = () => h("div.sh-buttons", btn("Turn on", { type: "turnOn" }, "play", e.state === "off"), btn("Turn off", { type: "turnOff" }, "pause", e.state !== "off"));
      switch (dom) {
        case "light": {
          parts.push(onOff());
          const modes = a.colorModes || [];
          const bright = modes.some((m) => ["brightness", "color_temp", "hs", "xy", "rgb", "rgbw", "rgbww", "white"].includes(m));
          if (bright) parts.push(slider("Brightness", a.brightness ?? 0, 0, 100, 1, (v) => ({ type: "setBrightness", value: v }), "%"));
          if (modes.includes("color_temp") && a.minColorTempKelvin && a.maxColorTempKelvin)
            parts.push(slider("Color temperature", a.colorTempKelvin ?? a.minColorTempKelvin, a.minColorTempKelvin, a.maxColorTempKelvin, 50, (v) => ({ type: "setColorTemp", value: v }), " K"));
          if (modes.some((m) => ["hs", "xy", "rgb", "rgbw", "rgbww"].includes(m))) {
            const rgb = a.rgbColor || [255, 255, 255];
            const input = h("input", { type: "color", value: "#" + rgb.map((c) => c.toString(16).padStart(2, "0")).join(""), disabled: !canAct });
            input.addEventListener("change", () => { const v = input.value.slice(1); run(e, { type: "setRgbColor", value: [0, 2, 4].map((i) => parseInt(v.slice(i, i + 2), 16)) }); });
            parts.push(field("Color", input));
          }
          if (a.effects && a.effects.length) parts.push(select("Effect", a.effect, a.effects, (v) => ({ type: "setEffect", value: v })));
          break;
        }
        case "switch": case "input_boolean": case "automation":
          parts.push(onOff());
          if (dom === "automation") parts.push(h("div.sh-buttons", btn("Run now", { type: "trigger" }, "play")));
          break;
        case "fan":
          parts.push(onOff());
          if (S.has(e, 1)) parts.push(slider("Speed", a.percentage ?? 0, 0, 100, a.percentageStep || 1, (v) => ({ type: "setFanPercentage", value: v }), "%"));
          if (S.has(e, 2)) parts.push(h("div.sh-buttons", btn(a.oscillating ? "Stop oscillating" : "Oscillate", { type: "setOscillating", value: !a.oscillating })));
          if (a.presetModes && a.presetModes.length) parts.push(select("Preset", a.presetMode, a.presetModes, (v) => ({ type: "setPresetMode", value: v })));
          break;
        case "climate": {
          const mode = S.climateMode(e);
          const step = a.temperatureStep || 0.5;
          const unit = a.temperatureUnit || "°";
          if (a.currentTemperature !== undefined) parts.push(h("p.sh-big", `${S.fmt(a.currentTemperature)}${unit}`, h("small", " now")));
          const stepper = (label, value, key) => h("div.sh-stepper", h("span", label),
            h("button.icon-button.tiny", { type: "button", disabled: !canAct, title: "Lower", onclick: () => run(e, key(value - step)) }, ic("minus")),
            h("b", `${S.fmt(value)}${unit}`),
            h("button.icon-button.tiny", { type: "button", disabled: !canAct, title: "Raise", onclick: () => run(e, key(value + step)) }, ic("plus")));
          if (mode === "single" && a.targetTemperature !== undefined) parts.push(stepper("Target", a.targetTemperature, (v) => ({ type: "setTemperature", value: Math.round(v * 10) / 10 })));
          if (mode === "range" && a.targetTemperatureLow !== undefined && a.targetTemperatureHigh !== undefined) {
            parts.push(stepper("Low", a.targetTemperatureLow, (v) => ({ type: "setTemperatureRange", low: Math.round(v * 10) / 10, high: a.targetTemperatureHigh })));
            parts.push(stepper("High", a.targetTemperatureHigh, (v) => ({ type: "setTemperatureRange", low: a.targetTemperatureLow, high: Math.round(v * 10) / 10 })));
          }
          if (a.hvacModes && a.hvacModes.length) parts.push(select("Mode", e.state, a.hvacModes, (v) => ({ type: "setHvacMode", value: v })));
          if (a.presetModes && a.presetModes.length) parts.push(select("Preset", a.presetMode, a.presetModes, (v) => ({ type: "setPresetMode", value: v })));
          if (a.fanModes && a.fanModes.length) parts.push(select("Fan", a.fanMode, a.fanModes, (v) => ({ type: "setFanMode", value: v })));
          if (S.has(e, 4) && a.targetHumidity !== undefined) parts.push(slider("Humidity", a.targetHumidity, a.minHumidity ?? 0, a.maxHumidity ?? 100, 1, (v) => ({ type: "setHumidity", value: v }), "%"));
          break;
        }
        case "humidifier":
          parts.push(onOff());
          if (a.targetHumidity !== undefined) parts.push(slider("Target humidity", a.targetHumidity, a.minHumidity ?? 0, a.maxHumidity ?? 100, 1, (v) => ({ type: "setHumidity", value: v }), "%"));
          if (a.modes && a.modes.length) parts.push(select("Mode", a.mode, a.modes, (v) => ({ type: "setMode", value: v })));
          break;
        case "cover": case "valve":
          parts.push(h("div.sh-buttons",
            dom === "valve" || S.has(e, 1) ? btn("Open", { type: "open" }, "arrowUp") : null,
            dom === "valve" || S.has(e, 8) ? btn("Stop", { type: "stop" }, "stop") : null,
            dom === "valve" || S.has(e, 2) ? btn("Close", { type: "close" }, "arrowDown") : null));
          if (dom === "valve" || S.has(e, 4)) parts.push(slider("Position", a.position ?? 0, 0, 100, 1, (v) => ({ type: "setPosition", value: v }), "%"));
          if (dom === "cover" && S.has(e, 128)) parts.push(slider("Tilt", a.tiltPosition ?? 0, 0, 100, 1, (v) => ({ type: "setTiltPosition", value: v }), "%"));
          break;
        case "lock":
          parts.push(h("div.sh-buttons", withCode("Lock", "lock"), withCode("Unlock", "unlock"), S.has(e, 1) ? withCode("Open", "openLatch") : null));
          break;
        case "alarm_control_panel":
          parts.push(h("div.sh-buttons",
            S.has(e, 1) ? withCode("Arm home", "alarmArm", { mode: "home" }) : null,
            S.has(e, 2) ? withCode("Arm away", "alarmArm", { mode: "away" }) : null,
            S.has(e, 4) ? withCode("Arm night", "alarmArm", { mode: "night" }) : null,
            S.has(e, 32) ? withCode("Arm vacation", "alarmArm", { mode: "vacation" }) : null,
            withCode("Disarm", "alarmDisarm")));
          break;
        case "media_player": {
          if (a.mediaTitle) parts.push(h("p.sh-media", h("b", a.mediaTitle), a.mediaArtist ? h("small", a.mediaArtist) : null));
          if (a.pictureUrl) parts.push(h("img.sh-art", { src: a.pictureUrl, alt: "", referrerPolicy: "no-referrer" }));
          parts.push(h("div.sh-buttons",
            S.has(e, 16) ? btn("", { type: "mediaPrevious" }, "prev") : null,
            S.has(e, e.state === "playing" ? 1 : 16384) ? btn(e.state === "playing" ? "Pause" : "Play", { type: "mediaPlayPause" }, e.state === "playing" ? "pause" : "play", true) : null,
            S.has(e, 32) ? btn("", { type: "mediaNext" }, "next") : null,
            S.has(e, 8) ? btn(a.isMuted ? "Unmute" : "Mute", { type: "setMuted", value: !a.isMuted }) : null,
            S.has(e, 128) || S.has(e, 256) ? btn(e.state === "off" ? "Turn on" : "Turn off", { type: e.state === "off" ? "turnOn" : "turnOff" }) : null));
          if (S.has(e, 4)) parts.push(slider("Volume", Math.round((a.volume ?? 0) * 100), 0, 100, 1, (v) => ({ type: "setVolume", value: v / 100 }), "%"));
          if (S.has(e, 2048) && a.sources && a.sources.length) parts.push(select("Source", a.mediaSource, a.sources, (v) => ({ type: "selectSource", value: v })));
          break;
        }
        case "vacuum":
          if (a.status) parts.push(h("p.widget-note", a.status));
          parts.push(h("div.sh-buttons", btn("Start", { type: "vacuumStart" }, "play"), btn("Pause", { type: "vacuumPause" }, "pause"), btn("Return to dock", { type: "vacuumReturn" }, "home"),
            e.domain === "vacuum" ? btn("Locate", { type: "vacuumLocate" }, "search") : null));
          break;
        case "scene": case "script": case "button":
          parts.push(h("div.sh-buttons", btn(dom === "scene" ? "Activate" : dom === "script" ? "Run" : "Press", { type: "trigger" }, "play", true)));
          break;
        case "input_select":
          if (a.options) parts.push(select("Option", e.state, a.options, (v) => ({ type: "selectOption", value: v })));
          break;
        case "update":
          parts.push(h("p.widget-note", `Installed ${a.installedVersion || "–"}, latest ${a.latestVersion || "–"}`));
          if (a.releaseSummary) parts.push(h("p.widget-note", a.releaseSummary));
          if (a.releaseUrl) parts.push(h("a.button.small", { href: a.releaseUrl, target: "_blank", rel: "noopener" }, icon("external"), "Release notes"));
          if (e.state === "on" && !a.inProgress) parts.push(h("div.sh-buttons", btn("Install", { type: "install" }, "download", true)));
          break;
        case "camera":
          if (a.pictureUrl) parts.push(h("img.sh-art.wide", { src: a.pictureUrl, alt: e.name, referrerPolicy: "no-referrer" }));
          break;
        case "weather": {
          const f = forecasts[e.id];
          parts.push(h("p.widget-note", [a.humidity !== undefined ? `Humidity ${S.fmt(a.humidity)}%` : null, a.windSpeed !== undefined ? `Wind ${S.fmt(a.windSpeed)} ${a.windSpeedUnit || ""}` : null].filter(Boolean).join(" · ")));
          if (!f || f.status === "unsupported") parts.push(h("p.widget-note", "Forecast not supported"));
          else if (f.status === "error") parts.push(h("p.widget-note", "Forecast unavailable"));
          else if (!f.days || !f.days.length) parts.push(h("p.widget-note", "No forecast data reported"));
          else parts.push(forecastRow(f));
          break;
        }
        default: {
          // Numbers and counters from sensors' kin.
          if ((e.domain === "input_number" || e.domain === "number") && a.min !== undefined && a.max !== undefined)
            parts.push(slider("Value", Number(e.state), a.min, a.max, a.step || 1, (v) => ({ type: "setValue", value: v }), e.unit ? ` ${e.unit}` : ""));
          if (e.domain === "counter" || e.domain === "input_number")
            parts.push(h("div.sh-buttons", btn("", { type: "decrement" }, "minus"), btn("", { type: "increment" }, "plus")));
          if (e.domain === "timer")
            parts.push(h("div.sh-buttons", btn("Start", { type: "timerStart" }, "play"), btn("Pause", { type: "timerPause" }, "pause"), btn("Cancel", { type: "timerCancel" }, "x")));
          const points = historyOf.get(e.id);
          if (points) parts.push(h("div.sh-history", h("small", "Last 24 hours"), S.spark(points, "large")));
        }
      }
      const meta = [e.id, e.deviceClass, e.areaId ? (areas.get(e.areaId) || {}).name : null, e.lastChanged ? `changed ${Hearth.ago(e.lastChanged)}` : null].filter(Boolean).join(" · ");
      sheet({
        title: e.name,
        icon: ic(S.domainIcon(e)),
        body: [h("p.sh-detail-state.tone-" + S.tone(e), S.stateText(e) || (S.STATES[e.state] || e.state)), ...parts, !canAct && S.primaryAction(e) ? h("p.widget-note", blockedWhy) : null, h("small.sh-meta", meta)].filter(Boolean),
        actions: [{ label: "Close" }],
      });
    }

    function forecastRow(f) {
      return h("div.sh-forecast", f.days.slice(0, 7).map((day) => {
        const t = new Date(day.time);
        const label = f.type === "hourly" ? t.toLocaleTimeString(undefined, { hour: "numeric" }) : t.toLocaleDateString(undefined, { weekday: "short" });
        return h("span", h("small", label), h("b", day.temperatureHigh !== null ? `${S.fmt(day.temperatureHigh, 0)}°` : "–"),
          day.temperatureLow !== null && day.temperatureLow !== undefined ? h("small", `${S.fmt(day.temperatureLow, 0)}°`) : null);
      }));
    }

    // --- rows and tiles ---------------------------------------------------------------------
    function quick(e) {
      const p = S.primaryAction(e);
      if (!p) return null;
      const dom = S.toDomain(e.domain);
      if (["scene", "script", "button"].includes(dom)) return h("button.icon-button.tiny.no-drag", { type: "button", title: "Run", disabled: !canAct, onclick: (ev) => { ev.stopPropagation(); run(e, p); } }, ic("play"));
      if (dom === "media_player") return h("button.icon-button.tiny.no-drag", { type: "button", title: e.state === "playing" ? "Pause" : "Play", disabled: !canAct, onclick: (ev) => { ev.stopPropagation(); run(e, p); } }, ic(e.state === "playing" ? "pause" : "play"));
      const on = S.isActive(e);
      return h("button.sh-switch.no-drag" + (on ? ".on" : ""), { type: "button", role: "switch", "aria-checked": String(on), title: on ? "Turn off" : "Turn on", disabled: !canAct,
        onclick: (ev) => { ev.stopPropagation(); run(e, p); } }, h("i"));
    }

    function row(e, showArea) {
      const sub = [S.stateText(e), showArea && e.areaId ? (areas.get(e.areaId) || {}).name : null].filter(Boolean).join(" · ");
      return h("li.sh-row.tone-" + S.tone(e) + (S.isUnavailable(e) ? ".off" : ""),
        h("button.sh-row-main.no-drag", { type: "button", onclick: () => details(e) },
          h("span.sh-icon", ic(S.domainIcon(e))),
          h("span.sh-text", h("b", { title: e.name }, e.name), h("small", sub))),
        historyOf.has(e.id) ? S.spark(historyOf.get(e.id)) : null,
        quick(e));
    }

    function tile(e) {
      const p = S.primaryAction(e);
      const on = S.isActive(e) && !S.isPassive(e);
      return h("div.sh-tile.tone-" + S.tone(e) + (on ? ".on" : "") + (S.isUnavailable(e) ? ".off" : ""),
        h("button.sh-tile-hit.no-drag", { type: "button", title: p && canAct ? "Tap to switch, hold for details" : e.name,
          onclick: () => (p && canAct ? run(e, p) : details(e)), oncontextmenu: (ev) => { ev.preventDefault(); details(e); } },
          h("span.sh-icon", ic(S.domainIcon(e))),
          h("b", { title: e.name }, e.name),
          h("small", S.stateText(e))),
        h("button.icon-button.tiny.no-drag.sh-more", { type: "button", title: "Details", onclick: () => details(e) }, icon("chevron")));
    }

    // --- summary chips (technical list) -----------------------------------------------------
    const groups = {
      lights: all.filter((e) => S.toDomain(e.domain) === "light" && S.isOn(e)),
      on: all.filter(S.isOn),
      off: all.filter((e) => !S.isPassive(e) && !S.isOn(e) && !S.isUnavailable(e)),
      sensors: all.filter(S.isSensorLike),
      offline: all.filter(S.isUnavailable),
    };
    const chipLabels = { lights: "lights on", on: "on", off: "off", sensors: "sensors", offline: "offline" };
    const filter = ctx.el._shFilter && groups[ctx.el._shFilter] ? ctx.el._shFilter : null;
    const chips = o.presentation === "entities" && o.showSummary && all.length > 1
      ? h("div.sh-chips", Object.keys(groups).filter((k) => k === "on" || k === "off" || groups[k].length || (k === "lights" && all.some((e) => S.toDomain(e.domain) === "light")))
        .map((k) => h("button.sh-chip.no-drag.chip-" + k, { type: "button", "aria-pressed": String(filter === k), onclick: () => { ctx.el._shFilter = filter === k ? null : k; this.render(ctx); } },
          h("b", groups[k].length), " ", chipLabels[k])))
      : null;

    let body;
    if (!all.length) body = note("Nothing to show. The rooms may be empty or their entities filtered out.");
    else if (o.presentation === "controlPanel") {
      body = merged.filter((s) => s.entities.length).map((s) => h("section.sh-section",
        s.title && merged.length > 1 ? h("header.sh-section-head", h("span", s.title), h("small", s.entities.length)) : null,
        h("div.sh-tiles.size-" + o.controlSize, s.entities.map(tile))));
    } else if (filter) {
      body = h("ul.sh-list", groups[filter].map((e) => row(e, true)));
    } else {
      body = merged.filter((s) => s.entities.length).map((s) => h("section.sh-section",
        s.title && merged.length > 1 ? h("header.sh-section-head", h("span", s.title), h("small", s.entities.length)) : null,
        h("ul.sh-list", s.entities.map((e) => row(e, false)))));
    }
    // Ambient readings for a single room, as Homarr shows in its header.
    const ambient = merged.length === 1 && merged[0].areaIds && merged[0].areaIds.length === 1 ? (() => {
      const area = areas.get(merged[0].areaIds[0]);
      if (!area) return null;
      const t = entities.get(area.temperatureEntityId), hu = entities.get(area.humidityEntityId);
      return [t ? h("span", ic("thermo"), S.stateText(t)) : null, hu ? h("span", ic("drop"), S.stateText(hu)) : null].filter(Boolean);
    })() : null;
    const head = headerTitle || (ambient && ambient.length) || browse ? h("header.sh-head", headerTitle ? h("b", headerTitle) : h("span"), ambient && ambient.length ? h("span.sh-ambient", ambient) : null, browse) : null;
    Hearth.W.put(ctx.el, h("div.smarthome.palette-" + o.palette + ".presentation-" + o.presentation, head, chips, h("div.sh-body", body)));
  },
});
