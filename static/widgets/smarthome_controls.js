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
    bolt: '<path d="M13 3L5 13.5h6L10 21l8-10.5h-6z"/>',
    flame: '<path d="M12 21a6 6 0 0 0 6-6c0-4-3-6.5-4.5-10-1 3-2.5 4-3.5 5.5C9 9 8.5 8 8.5 6.5 7 8 6 10.5 6 15a6 6 0 0 0 6 6z"/>',
    battery: '<rect x="3" y="7" width="16" height="10" rx="2"/><path d="M21 10.5v3M6 10v4M9 10v4M12 10v4"/>',
    batteryLow: '<rect x="3" y="7" width="16" height="10" rx="2"/><path d="M21 10.5v3M6 10v4"/>',
  };
  const ic = (name) => {
    if (!EXTRA[name]) return icon(name);
    const span = document.createElement("span");
    span.className = "i";
    span.setAttribute("aria-hidden", "true");
    span.innerHTML = `<svg viewBox="0 0 24 24">${EXTRA[name]}</svg>`;
    return span;
  };

  // A custom layout names Tabler icons (Homarr's sprite). Hearth draws the ones it has; other
  // names fall back to the entity's own icon.
  const SHARED = ["clock", "calendar", "download", "upload", "shield", "shield-off", "settings", "plus", "check", "search", "user", "users",
    "chevron", "play", "pause", "refresh", "home", "plug", "key", "globe", "menu", "eye", "lock", "image", "info", "server", "music", "tv",
    "bell", "sun", "moon", "cloud", "rain", "snow", "fog", "wind", "cpu", "video", "film", "headphones"];
  const TABLER = {
    lamp: "bulb", "lamp-2": "bulb", "bulb-off": "bulb", "air-conditioning": "thermo", temperature: "thermo", "temperature-celsius": "thermo",
    "temperature-fahrenheit": "thermo", thermometer: "thermo", droplet: "drop", "droplet-half": "drop", "droplet-filled": "drop", "plug-connected": "plug",
    "device-tv": "tv", "lock-open": "unlock", "player-play": "play", "player-pause": "pause", "player-stop": "stop", "player-skip-forward": "next",
    "player-skip-back": "prev", snowflake: "snow", "cloud-rain": "rain", "chart-line": "gauge", "gauge": "gauge", "battery-1": "batteryLow",
    "battery-2": "battery", "battery-3": "battery", "battery-4": "battery", "bolt": "bolt", "flame": "flame", "toggle-left": "toggle",
    "toggle-right": "toggle", "robot": "robot", "vacuum-cleaner": "robot", "window": "blinds", "blinds": "blinds", "sparkles": "sparkles",
    "camera": "camera", "fan": "fan", "bulb": "bulb", "battery": "battery", "volume": "music", "speakerphone": "music", "shield-lock": "shield",
    "building-warehouse": "home", "garage": "home", "door": "home", "sofa": "home", "bed": "home",
  };
  /** Hearth's name for a Tabler icon name, or null when Hearth doesn't draw it. */
  const iconFor = (name) => (!name ? null : TABLER[name] || (EXTRA[name] || SHARED.includes(name) ? name : null));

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

  // --- devices (Homarr's device-groups.ts) ---------------------------------------------------

  // One-shot actions such as "Reset meter" or "Identify" belong in the readings, never lead a device.
  const LAUNCH = ["button", "scene", "script", "update"];
  // Values people glance at; everything else is still one tap away in the device details.
  const KEY_MEASUREMENTS = ["power", "temperature", "humidity", "illuminance", "carbon_dioxide", "carbon_monoxide", "pm25", "pm10", "moisture"];
  const DIAGNOSTIC_CLASSES = ["signal_strength", "power_factor", "voltage", "current", "frequency", "apparent_power", "reactive_power", "data_rate", "data_size", "duration"];
  const DIAGNOSTIC_UNITS = ["rssi", "dbm", "db", "pf", "lqi", "v", "a", "ma", "hz", "va", "var"];
  const CONTROL_DOMAINS = ["light", "switch", "fan", "input_boolean", "humidifier", "automation", "valve", "scene", "script", "button", "input_select", "select", "number", "input_number"];
  const LOW_BATTERY = 20;
  const isDiagnostic = (e) => DIAGNOSTIC_CLASSES.includes(e.deviceClass || "") || DIAGNOSTIC_UNITS.includes((e.unit || "").toLowerCase());

  /**
   * Lower comes first: controls, things that are on, key measurements, totals, then diagnostics.
   * Without `live` the rank ignores the current state so a list keeps its order while values
   * change; with it, active inputs and low batteries move up and unknown values drop to the end.
   */
  function readingPriority(e, live = false) {
    if (live && isUnavailable(e)) return 9;
    if (CONTROL_DOMAINS.includes(e.domain)) return 0;
    if (e.domain === "binary_sensor") return live && e.state === "on" ? 1 : 5;
    if (!isSensorLike(e)) return 4;
    if (e.deviceClass === "battery") return live && Number(e.state) <= LOW_BATTERY ? 1 : 6;
    if (isDiagnostic(e)) return 7;
    if (KEY_MEASUREMENTS.includes(e.deviceClass || "")) return 2;
    if (e.deviceClass === "energy") return 3;
    return 4;
  }

  const primaryTier = (e) => (LAUNCH.includes(e.domain) || e.domain === "input_button" ? 2 : isSensorLike(e) ? 1 : 0);
  const primaryRank = (e) => {
    const tier = primaryTier(e);
    // A sensor-only device leads with its key measurement (temperature) rather than its battery.
    return [tier, Number(!!(e.device && e.device.entityName !== null)), tier === 1 ? readingPriority(e) : 0, DOMAINS.indexOf(toDomain(e.domain))];
  };
  const comparePrimary = (a, b) => {
    const x = primaryRank(a), y = primaryRank(b);
    for (let i = 0; i < x.length; i++) if (x[i] !== y[i]) return x[i] - y[i];
    return 0;
  };

  /** The one-tap control a reading offers inside a device, if it's safe without a confirmation. */
  function readingControl(e) {
    if (e.domain === "input_select" || e.domain === "select") return (A(e).options || []).length ? { kind: "select" } : null;
    if (e.domain === "number" || e.domain === "input_number") return A(e).min !== undefined && A(e).max !== undefined ? { kind: "number" } : null;
    const action = primaryAction(e);
    if (!action) return null;
    // Locks, alarms and garage doors ask first (or need a code), so they stay in the details.
    if (["lock", "alarm_control_panel"].includes(toDomain(e.domain)) || (e.domain === "cover" && e.deviceClass === "garage")) return null;
    if (action.type === "toggle") return { kind: "toggle", action };
    if (action.type === "trigger") return { kind: "trigger", action };
    return null;
  }

  /** The rank used when a device has to leave readings out. */
  const readingRank = (device, e) => (device.readingOrder === "manual" ? device.readings.indexOf(e) : readingPriority(e, true));

  /** The measurement worth repeating next to the state, such as a plug's power. */
  const keyReading = (device) => device.readings
    .filter((e) => e.domain === "sensor" && KEY_MEASUREMENTS.includes(e.deviceClass || "") && !isUnavailable(e))
    .sort((a, b) => readingRank(device, a) - readingRank(device, b))[0] || null;

  /** A device's battery level, from its battery sensor or what its main entity reports. */
  function deviceBattery(device) {
    const sensor = [device.primary, ...device.readings].find((e) => e.domain === "sensor" && e.deviceClass === "battery" && !isUnavailable(e));
    const level = sensor ? Number(sensor.state) : A(device.primary).batteryLevel;
    return level !== undefined && Number.isFinite(level) ? level : null;
  }
  function hasLowBattery(device) {
    const level = deviceBattery(device);
    return (level !== null && level <= LOW_BATTERY)
      || [device.primary, ...device.readings].some((e) => e.domain === "binary_sensor" && e.deviceClass === "battery" && e.state === "on");
  }

  /** An entity's label inside its device: "Power" rather than "Living room plug Power". */
  const deviceEntityLabel = (e) => (e.device && e.device.entityName) || e.name;

  /**
   * Fold the entities of one device into one item, where the device's first entity was. The
   * controllable main entity leads; every other entity becomes a reading. Lone entities stay.
   */
  function toPanelItems(entities, groupByDevice, readingOrder = "automatic") {
    if (!groupByDevice) return entities.map((e) => ({ kind: "entity", id: e.id, entity: e }));
    const members = new Map();
    for (const e of entities) {
      if (!e.device) continue;
      if (members.has(e.device.id)) members.get(e.device.id).push(e);
      else members.set(e.device.id, [e]);
    }
    const emitted = new Set();
    return entities.flatMap((e) => {
      const group = e.device ? members.get(e.device.id) : null;
      if (!group || group.length < 2) return [{ kind: "entity", id: e.id, entity: e }];
      if (emitted.has(e.device.id)) return [];
      emitted.add(e.device.id);
      const primary = [...group].sort(comparePrimary)[0];
      const readings = group.filter((m) => m !== primary);
      return [{
        kind: "device", id: "device:" + e.device.id, name: primary.device.name || primary.name, primary, readingOrder,
        readings: readingOrder === "manual" ? readings : [...readings].sort((a, b) => readingPriority(a) - readingPriority(b)),
      }];
    });
  }

  return { ic, iconFor, toDomain, isUnavailable, isActive, isOn, isPassive, isSensorLike, tone, climateMode, stateText, domainIcon, primaryAction, spark, browse, browseButton, fmt, has, STATES,
    readingPriority, readingControl, readingRank, keyReading, deviceBattery, hasLowBattery, deviceEntityLabel, toPanelItems };
})();

/**
 * The custom card layout (Homarr's custom-layout): a check for the settings editor that
 * mirrors src/widgets/kinds/smarthome_controls/layout.rs (the server checks again on save),
 * and the pure parts of the view — rules, value formatting, card grids and stacking for narrow
 * widgets (rules.ts, card-grid.ts, responsive.ts).
 */
Hearth.SmartHome.Layout = (() => {
  const S = Hearth.SmartHome;
  const COLUMNS = 12, ROWS = 12;
  const VIEWS = ["control", "tile", "slider", "pill", "button", "camera", "value", "group", "chip", "row", "graph", "status", "battery", "progress", "heading", "divider", "spacer"];
  const STATIC_VIEWS = ["heading", "divider", "spacer"];
  const PARTS = ["icon", "cover", "artist", "progress", "skip", "volume", "power", "stepper", "modes", "currentTemperature", "status"];
  const COLORS = ["primary", "secondary", "red", "orange", "yellow", "green", "teal", "blue", "violet", "pink", "gray"];
  const OPS = ["gt", "lt", "eq", "ne"];
  const AGGREGATES = ["sum", "avg", "min", "max", "on"];
  const ALIGNS = ["start", "center", "end"];
  const RANGES = [1, 6, 24, 168];
  const HEX = /^#[0-9a-f]{6}([0-9a-f]{2})?$/i;
  const ICON = /^[a-z0-9]+(-[a-z0-9]+)*$/;

  // --- the check ------------------------------------------------------------------------------
  const fail = (m) => { throw new Error(m); };
  const isSet = (o, k) => o[k] !== undefined && o[k] !== null;
  const checkText = (v, k, min, max) => {
    if (typeof v !== "string") fail(`${k} must be text`);
    if (v.length < min) fail(`${k} can't be empty`);
    if (v.length > max) fail(`${k} is longer than ${max} characters`);
  };
  const text = (o, k, min, max, required) => {
    if (isSet(o, k)) checkText(o[k], k, min, max);
    else if (required) fail(`${k} is missing`);
  };
  const bool = (o, k) => { if (isSet(o, k) && typeof o[k] !== "boolean") fail(`${k} must be true or false`); };
  const int = (o, k, min, max, required) => {
    if (!isSet(o, k)) { if (required) fail(`${k} is missing`); return; }
    if (!Number.isInteger(o[k]) || o[k] < min || o[k] > max) fail(`${k} must be a whole number from ${min} to ${max}`);
  };
  const num = (o, k) => {
    if (!isSet(o, k)) return undefined;
    if (typeof o[k] !== "number" || !isFinite(o[k])) fail(`${k} must be a number`);
    return o[k];
  };
  const oneOf = (v, k, allowed) => { if (!allowed.includes(v)) fail(`${k} must be one of: ${allowed.join(", ")}`); };
  const choice = (o, k, allowed, required) => {
    if (isSet(o, k)) oneOf(o[k], k, allowed);
    else if (required) fail(`${k} is missing`);
  };
  const checkColor = (v, k, neutral) => {
    if (typeof v === "string" && (COLORS.includes(v) || HEX.test(v) || (neutral && v === "neutral"))) return;
    fail(`${k} must be ${neutral ? "neutral, " : ""}one of ${COLORS.join(", ")} or a color such as #3b82f6`);
  };
  const list = (o, k, max) => {
    if (!isSet(o, k)) return [];
    if (!Array.isArray(o[k])) fail(`${k} must be a list`);
    if (o[k].length > max) fail(`${k} has ${o[k].length} entries; the most is ${max}`);
    return o[k];
  };
  const obj = (v, what) => {
    if (!v || typeof v !== "object" || Array.isArray(v)) fail(`${what} must be an object`);
    return v;
  };
  const prefixed = (prefix, f) => { try { return f(); } catch (e) { return fail(prefix + e.message); } };

  function checkComparison(o, k) {
    prefixed(`${k}.`, () => { choice(o, "op", OPS, true); text(o, "value", 0, 64, true); });
  }

  function checkOptions(o) {
    choice(o, "view", VIEWS, true);
    if (isSet(o, "accent")) checkColor(o.accent, "accent", true);
    text(o, "label", 0, 80, false);
    ["hideLabel", "hideIcon", "readOnly", "showMinMax", "live"].forEach((k) => bool(o, k));
    if (isSet(o, "icon") && !(typeof o.icon === "string" && o.icon.length <= 64 && ICON.test(o.icon))) {
      fail("icon must be an icon name in lowercase words joined by dashes, such as air-conditioning");
    }
    list(o, "rules", 6).forEach((r, i) => {
      const k = `rules[${i + 1}]`;
      obj(r, k);
      checkComparison(r, k);
      if (!isSet(r, "color")) fail(`${k}.color is missing`);
      checkColor(r.color, `${k}.color`, false);
    });
    if (isSet(o, "condition")) {
      const c = obj(o.condition, "condition");
      checkComparison(c, "condition");
      prefixed("condition.", () => { text(c, "entityId", 1, 255, false); bool(c, "collapse"); });
    }
    list(o, "entityIds", 12).forEach((id, i) => checkText(id, `entityIds[${i + 1}]`, 1, 255));
    choice(o, "aggregate", AGGREGATES, false);
    if (isSet(o, "range") && !RANGES.includes(o.range)) fail("range must be 1, 6, 24 or 168 (hours)");
    num(o, "scaleMin");
    num(o, "scaleMax");
    list(o, "hide", PARTS.length).forEach((p, i) => oneOf(p, `hide[${i + 1}]`, PARTS));
    choice(o, "align", ALIGNS, false);
    int(o, "decimals", 0, 3, false);
    text(o, "unit", 0, 12, false);
    const factor = num(o, "factor");
    if (factor !== undefined && !(factor > 0 && factor <= 1e6)) fail("factor must be more than 0 and at most 1000000");
    int(o, "x", 0, COLUMNS - 1, false);
    int(o, "y", 0, ROWS - 1, false);
    int(o, "w", 1, COLUMNS, false);
    int(o, "h", 1, ROWS, false);
  }

  function checkElement(v) {
    const o = obj(v, "An element");
    text(o, "id", 1, 64, true);
    checkOptions(o);
    text(o, "source", 0, 64, true);
    text(o, "entityId", 0, 255, true);
  }

  function checkTemplate(v) {
    const o = obj(v, "A template");
    text(o, "id", 1, 64, true);
    text(o, "name", 1, 80, true);
    int(o, "w", 1, COLUMNS, true);
    int(o, "h", 1, ROWS, true);
    choice(o, "colors", ["state", "accent"], false);
    if (isSet(o, "accent")) checkColor(o.accent, "accent", false);
    bool(o, "readOnly");
    if (!isSet(o, "elements")) fail("elements is missing");
    if (!Array.isArray(o.elements)) fail("elements must be a list");
    if (o.elements.length > 40) fail(`elements has ${o.elements.length} entries; the most is 40`);
    o.elements.forEach((e, i) => prefixed(`element ${i + 1}: `, () => {
      const t = obj(e, "A template element");
      checkOptions(t);
      if (!isSet(t, "match")) fail("match is missing");
      const m = obj(t.match, "match");
      prefixed("match.", () => { text(m, "domain", 0, 64, true); text(m, "deviceClass", 0, 64, false); text(m, "name", 0, 120, false); });
      text(t, "binding", 0, 16, false);
    }));
  }

  const cardName = (i, c) => {
    const t = c && typeof c.title === "string" && c.title.trim() ? c.title : "";
    return t ? `Card ${i + 1} (“${[...t].slice(0, 40).join("")}”)` : `Card ${i + 1}`;
  };

  /** What's wrong with a layout, or null when the server will take it. */
  function check(v) {
    try {
      if (!v || typeof v !== "object" || Array.isArray(v)) fail("The layout must be a JSON object with version and cards.");
      if (v.version !== 1) fail("version must be 1.");
      if (!isSet(v, "cards")) fail("cards is missing.");
      if (!Array.isArray(v.cards)) fail("cards must be a list.");
      if (v.cards.length > 40) fail(`The layout has ${v.cards.length} cards; the most is 40.`);
      v.cards.forEach((c, i) => {
        const name = cardName(i, c);
        obj(c, name);
        prefixed(`${name}: `, () => {
          text(c, "id", 1, 64, true);
          int(c, "x", 0, COLUMNS - 1, true);
          int(c, "y", 0, ROWS - 1, true);
          int(c, "w", 1, COLUMNS, true);
          int(c, "h", 1, ROWS, true);
          text(c, "title", 0, 80, false);
          choice(c, "colors", ["state", "accent"], false);
          if (isSet(c, "accent")) checkColor(c.accent, "accent", false);
          bool(c, "readOnly");
          if (!isSet(c, "elements")) fail("elements is missing");
          if (!Array.isArray(c.elements)) fail("elements must be a list");
        });
        if (c.elements.length > 40) fail(`${name} has ${c.elements.length} elements; the most is 40.`);
        c.elements.forEach((e, j) => prefixed(`${name}, element ${j + 1}: `, () => checkElement(e)));
      });
      if (isSet(v, "templates")) {
        if (!Array.isArray(v.templates)) fail("templates must be a list.");
        if (v.templates.length > 20) fail(`The layout has ${v.templates.length} templates; the most is 20.`);
        v.templates.forEach((t, i) => prefixed(`Template ${i + 1}: `, () => checkTemplate(t)));
      }
      return null;
    } catch (e) {
      return /[.!?]$/.test(e.message) ? e.message : `${e.message}.`;
    }
  }

  // --- rules and values (rules.ts) -----------------------------------------------------------
  const toNumber = (value) => {
    if (typeof value !== "string" || value.trim() === "") return null;
    const n = Number(value.replace(",", "."));
    return isFinite(n) ? n : null;
  };

  /** Numbers compare as numbers; anything else only by (in)equality, ignoring case. */
  function compareState(state, op, expected) {
    const actual = toNumber(state), target = toNumber(expected);
    if (actual !== null && target !== null) {
      if (op === "gt") return actual > target;
      if (op === "lt") return actual < target;
      if (op === "eq") return actual === target;
      return actual !== target;
    }
    const same = String(state).trim().toLowerCase() === String(expected).trim().toLowerCase();
    if (op === "eq") return same;
    if (op === "ne") return !same;
    return false;
  }

  // Palette colors follow the board: primary is the scene's accent, the hues match the tones.
  const COLOR_CSS = {
    primary: "var(--shl-primary, var(--accent))", secondary: "var(--ink-2)", red: "hsl(355 85% 66%)", orange: "hsl(28 92% 60%)",
    yellow: "hsl(45 95% 62%)", green: "hsl(145 60% 55%)", teal: "hsl(170 65% 50%)", blue: "hsl(210 85% 66%)",
    violet: "hsl(265 75% 72%)", pink: "hsl(330 80% 72%)", gray: "hsl(220 8% 62%)",
  };
  const layoutColor = (c) => COLOR_CSS[c] || c;

  /** The color of the first rule the state matches, if any. */
  const ruleColor = (state, rules) => {
    if (state === null || state === undefined || !rules || !rules.length) return undefined;
    const match = rules.find((r) => compareState(state, r.op, r.value));
    return match ? layoutColor(match.color) : undefined;
  };

  const formatNumber = (v, digits = 1) => (v === null || v === undefined || !isFinite(v) ? "—" : new Intl.NumberFormat(undefined, { maximumFractionDigits: digits }).format(v));
  const hasFormat = (f) => f.decimals !== undefined || f.unit !== undefined || f.factor !== undefined;

  /** A number with the element's decimals, factor and unit; the entity's unit unless the element sets one. */
  function formatLayoutNumber(value, unit, f) {
    if (value === null || value === undefined) return "—";
    const scaled = value * (f.factor ?? 1);
    const shownUnit = f.unit ?? unit ?? "";
    const d = f.decimals === undefined ? null : Math.min(3, Math.max(0, Math.trunc(f.decimals)));
    const t = d === null ? formatNumber(scaled) : new Intl.NumberFormat(undefined, { minimumFractionDigits: d, maximumFractionDigits: d }).format(scaled);
    if (!shownUnit) return t;
    return shownUnit === "%" ? `${t}%` : `${t} ${shownUnit}`;
  }

  const numericState = (e) => (S.isUnavailable(e) ? null : toNumber(e.state));

  /** The state as the element shows it: as everywhere else unless the element formats it. */
  function formatElementState(e, f) {
    const value = numericState(e);
    if (value === null || !hasFormat(f)) return S.stateText(e) || S.STATES[e.state] || e.state;
    return formatLayoutNumber(value, e.unit, f);
  }

  /** Sum, average, minimum or maximum of the entities' numbers, or how many are on. */
  function aggregate(entities, how) {
    if (how === "on") return entities.filter((e) => !S.isUnavailable(e) && S.isActive(e)).length;
    const values = entities.map(numericState).filter((v) => v !== null);
    if (!values.length) return null;
    if (how === "sum") return values.reduce((a, b) => a + b, 0);
    if (how === "avg") return values.reduce((a, b) => a + b, 0) / values.length;
    if (how === "min") return Math.min(...values);
    return Math.max(...values);
  }

  const isPercentReading = (e) => e.unit === "%" && (e.domain === "sensor" || e.domain === "number");

  // --- grids (card-grid.ts, @homarr/boards/grid) ---------------------------------------------
  const overlap = (a, b) => a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y;

  /** The first free spot, row by row; the size shrinks (narrower, then lower) down to `min`. */
  function freeSlot(placed, columns, rows, wanted, min = wanted) {
    for (let hh = Math.min(wanted.h, rows); hh >= min.h; hh--) {
      for (let w = Math.min(wanted.w, columns); w >= min.w; w--) {
        for (let y = 0; y <= rows - hh; y++) {
          for (let x = 0; x <= columns - w; x++) {
            const c = { id: "", x, y, w, h: hh };
            if (!placed.some((o) => overlap(c, o))) return c;
          }
        }
      }
    }
    return null;
  }

  // Rows an element takes when placed automatically, and the fewest that still show it.
  const ELEMENT_ROWS = {
    control: [2, 2], tile: [3, 2], slider: [1, 1], pill: [4, 3], value: [2, 1], button: [2, 1], camera: [4, 2], group: [2, 1],
    chip: [1, 1], row: [1, 1], graph: [3, 2], status: [1, 1], battery: [1, 1], progress: [1, 1], heading: [1, 1], divider: [1, 1], spacer: [1, 1],
  };
  const defaultRows = (e) => (ELEMENT_ROWS[e.view] || [1, 1])[0];
  const minRows = (e) => (ELEMENT_ROWS[e.view] || [1, 1])[1];
  const innerRows = (card) => Math.max(1, card.h - (card.title ? 1 : 0));
  const isPlaced = (e) => [e.x, e.y, e.w, e.h].every((n) => n !== undefined && n !== null);

  /** Element positions on the card's own grid; unplaced elements take the first free space. */
  function placements(card, columns = card.w) {
    const placed = new Map();
    for (const e of card.elements) {
      if (!isPlaced(e)) continue;
      const w = Math.min(columns, Math.max(1, e.w));
      const x = Math.min(Math.max(0, e.x), columns - w);
      placed.set(e.id, { id: e.id, x, y: Math.max(0, e.y), w, h: Math.max(1, e.h) });
    }
    for (const e of card.elements) {
      if (placed.has(e.id)) continue;
      const hh = defaultRows(e);
      const slot = freeSlot([...placed.values()], columns, innerRows(card), { w: columns, h: hh }, { w: 1, h: minRows(e) });
      if (slot) { placed.set(e.id, { ...slot, id: e.id }); continue; }
      let y = 0;
      while ([...placed.values()].some((o) => overlap({ x: 0, y, w: columns, h: hh }, o))) y++;
      placed.set(e.id, { id: e.id, x: 0, y, w: columns, h: hh });
    }
    return card.elements.map((e) => placed.get(e.id)).filter(Boolean);
  }

  /** For a card shown narrower than laid out: elements stack at full width in reading order. */
  function stacked(card, columns) {
    let y = 0;
    return placements(card).sort((a, b) => a.y - b.y || a.x - b.x).map((p) => {
      const s = { id: p.id, x: 0, y, w: columns, h: p.h };
      y += p.h;
      return s;
    });
  }

  const storedInside = (e, card, rows) => !isPlaced(e) || (e.x >= 0 && e.y >= 0 && e.w >= 1 && e.x + e.w <= card.w && e.y + e.h <= rows);
  const elementsFit = (card) => {
    const rows = innerRows(card);
    return card.elements.every((e) => storedInside(e, card, rows)) && placements(card).every((p) => p.x + p.w <= card.w && p.y + p.h <= rows);
  };

  /** The card with every element inside it; null when they can't all fit. */
  function fitElements(card) {
    if (elementsFit(card)) return card;
    const rows = innerRows(card);
    const reflowed = {
      ...card,
      elements: card.elements.map((e) => {
        if (isPlaced(e) && storedInside(e, card, rows)) return e;
        const { x: _x, y: _y, w: _w, h: _h, ...rest } = e;
        return rest;
      }),
    };
    return elementsFit(reflowed) ? reflowed : null;
  }

  // --- narrow widgets (responsive.ts) --------------------------------------------------------
  const GAP = 8, ROW_HEIGHT = 32, MIN_CARD_WIDTH = 140, MIN_SHOWN_CARD_WIDTH = 48;

  /** Enough height for the title, padding and a usable control in the shortest card. */
  const minRowHeight = (cards) => Math.max(1, ...cards.map((c) => ((c.title ? 72 : 48) + GAP) / c.h - GAP));

  /** Whether one of the cards would be thinner than any control needs at this width. */
  function needsStacking(cards, width) {
    const col = (width - GAP * (COLUMNS - 1)) / COLUMNS;
    return cards.some((c) => c.w * col + (c.w - 1) * GAP < MIN_SHOWN_CARD_WIDTH);
  }

  const stackColumns = (width) => Math.min(COLUMNS, Math.max(1, Math.floor((width + GAP) / (MIN_CARD_WIDTH + GAP))));

  /** Card placements for a widget narrower than 12 columns, in reading order. Never stored. */
  function deriveLayout(cards, columns, width = Infinity) {
    if (columns >= COLUMNS) return cards.map(({ id, x, y, w, h }) => ({ id, x, y, w, h }));
    const scale = columns / COLUMNS;
    const col = (width - GAP * (columns - 1)) / columns;
    const minColumns = Math.min(columns, Math.ceil((MIN_CARD_WIDTH + GAP) / (col + GAP)));
    const placed = [];
    let cursor = 0;
    for (const card of [...cards].sort((a, b) => a.y - b.y || a.x - b.x)) {
      const w = Math.min(columns, Math.max(Math.min(2, columns), minColumns, Math.round(card.w * scale)));
      let slot = null;
      for (let y = cursor; slot === null; y++) {
        for (let x = 0; x <= columns - w; x++) {
          const c = { id: card.id, x, y, w, h: card.h };
          if (!placed.some((o) => overlap(c, o))) { slot = c; break; }
        }
      }
      placed.push(slot);
      cursor = slot.y;
    }
    return placed;
  }

  return {
    COLUMNS, ROWS, STATIC_VIEWS, check, compareState, layoutColor, ruleColor, formatLayoutNumber, formatElementState, numericState,
    aggregate, isPercentReading, placements, stacked, fitElements, innerRows, needsStacking, stackColumns, deriveLayout, minRowHeight,
    GAP, ROW_HEIGHT,
  };
})();

// The settings form checks a custom layout as it's typed (see options.js).
Hearth.jsonChecks = Hearth.jsonChecks || {};
Hearth.jsonChecks.smartHomeLayout = Hearth.SmartHome.Layout.check;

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
    const custom = o.layoutMode === "custom";
    const browse = custom
      ? S.browseButton(ctx, { label: "Entities", hint: "Click an entity to copy its ID, then use it as an element's entityId under Custom layout in this item's settings." })
      : S.browseButton(ctx, { label: "Rooms and entities", rooms: true, hint: "Click a room or entity to copy its block, then paste it into Blocks in this item's settings." });
    if (d.error) return Hearth.W.put(ctx.el, note(d.error, "error"));
    // Data loaded for the other layout mode: the next load brings the right one.
    if (custom !== (d.mode === "custom")) return Hearth.W.put(ctx.el, h("div.skeleton"));
    if (!custom && (!d.blocks || !d.blocks.length)) {
      return Hearth.W.put(ctx.el, h("div.sh-empty", note(d.otherSource ? "These blocks belong to another integration. Choose rooms from the selected integration." : "Add rooms or entities to this widget."), browse));
    }
    // A custom layout without entities (headings only, or none yet) still draws its cards.
    const r = (d.results || [])[0] || (custom ? { integration: { id: ctx.item.integrationIds[0], name: "", interact: false }, data: { snapshot: { entities: [], areas: [] } } } : null);
    if (!r) return Hearth.W.put(ctx.el, h("div.skeleton"));
    if (r.error) return Hearth.W.put(ctx.el, note("Could not load smart home states: " + r.error, "error"));
    const { snapshot, history = [], forecasts = {} } = r.data;
    const entities = new Map(snapshot.entities.map((e) => [e.id, e]));
    const areas = new Map(snapshot.areas.map((a) => [a.id, a]));
    const historyOf = new Map(history.map((s) => [s.entityId, s.points]));
    const canAct = r.integration.interact && !o.readOnly && !ctx.editing;
    const blockedWhy = ctx.editing ? "Finish editing to control devices." : o.readOnly ? "This widget is read-only." : "You don't have permission to control this integration.";

    /** Run an action on an entity, if this element may (`can`); otherwise say why not. */
    const act = async (e, action, can = canAct, why = blockedWhy) => {
      if (!can) { toast(why); return false; }
      try {
        await ctx.action({ integrationId: r.integration.id, entityId: e.id, action });
        return true;
      } catch (x) { toast(`Could not control ${e.name}: ${x.message}`); return false; }
    };
    const run = (e, action) => act(e, action);
    if (custom) return renderCustom();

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


    const headerTitle = o.title || (merged.length === 1 && merged[0].title) || "";

    // --- the detail sheet: every control the entity supports --------------------------------
    function details(e, can = canAct, why = blockedWhy) {
      const go = (x, action) => act(x, action, can, why);
      const a = e.attributes || {};
      const dom = S.toDomain(e.domain);
      const parts = [];
      const btn = (label, action, iconName, primary) => h("button.button.small" + (primary ? ".primary" : ""), { type: "button", disabled: !can, onclick: () => go(e, action) }, iconName ? ic(iconName) : null, label);
      const slider = (label, value, min, max, step, toAction, unit = "") => {
        const out = h("output", `${S.fmt(value)}${unit}`);
        const input = h("input", { type: "range", min, max, step, value: value ?? min, disabled: !can });
        input.addEventListener("input", () => { out.textContent = `${S.fmt(Number(input.value))}${unit}`; });
        input.addEventListener("change", () => go(e, toAction(Number(input.value))));
        return h("label.field.sh-slider", h("span", label, out), input);
      };
      const select = (label, value, options, toAction) => {
        const s = h("select", { disabled: !can }, options.map((x) => h("option", { value: x, selected: x === value }, S.STATES[x] || x.replace(/_/g, " "))));
        s.addEventListener("change", () => go(e, toAction(s.value)));
        return field(label, s);
      };
      const withCode = (label, type, extra = {}) => {
        if (!a.codeFormat && !a.codeRequired) return btn(label, { type, ...extra });
        return h("button.button.small", { type: "button", disabled: !can, onclick: () => {
          const input = h("input", { type: a.codeFormat === "number" ? "tel" : "password", autocomplete: "off", maxlength: 32 });
          sheet({ title: label, body: field("Code", input), actions: [{ label: "Cancel" }, { spacer: true }, { label, primary: true, onClick: async (close) => { if (await go(e, { type, ...extra, code: input.value })) close(); } }] });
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
            const input = h("input", { type: "color", value: "#" + rgb.map((c) => c.toString(16).padStart(2, "0")).join(""), disabled: !can });
            input.addEventListener("change", () => { const v = input.value.slice(1); go(e, { type: "setRgbColor", value: [0, 2, 4].map((i) => parseInt(v.slice(i, i + 2), 16)) }); });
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
            h("button.icon-button.tiny", { type: "button", disabled: !can, title: "Lower", onclick: () => go(e, key(value - step)) }, ic("minus")),
            h("b", `${S.fmt(value)}${unit}`),
            h("button.icon-button.tiny", { type: "button", disabled: !can, title: "Raise", onclick: () => go(e, key(value + step)) }, ic("plus")));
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
        body: [h("p.sh-detail-state.tone-" + S.tone(e), S.stateText(e) || (S.STATES[e.state] || e.state)), ...parts, !can && S.primaryAction(e) ? h("p.widget-note", why) : null, h("small.sh-meta", meta)].filter(Boolean),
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

    // --- devices (Homarr's device tiles and rows, with readings) -----------------------------
    /** A reading's one-tap control inside a device, or nothing when it has none. */
    function readingControl(e) {
      const c = S.readingControl(e);
      if (!c) return null;
      const a = e.attributes || {};
      const stop = (ev) => ev.stopPropagation();
      if (c.kind === "toggle") {
        const on = S.isActive(e);
        return h("button.sh-switch.no-drag" + (on ? ".on" : ""), { type: "button", role: "switch", "aria-checked": String(on), "aria-label": S.deviceEntityLabel(e),
          title: on ? "Turn off" : "Turn on", disabled: !canAct, onclick: (ev) => { stop(ev); run(e, c.action); } }, h("i"));
      }
      if (c.kind === "trigger") return h("button.icon-button.tiny.no-drag", { type: "button", title: "Run", disabled: !canAct, onclick: (ev) => { stop(ev); run(e, c.action); } }, ic("play"));
      if (c.kind === "select") {
        const sel = h("select.sh-reading-input.no-drag", { "aria-label": S.deviceEntityLabel(e), disabled: !canAct, onclick: stop },
          a.options.map((x) => h("option", { value: x, selected: x === e.state }, x)));
        sel.addEventListener("change", () => run(e, { type: "selectOption", value: sel.value }));
        return sel;
      }
      const input = h("input.sh-reading-input.no-drag", { type: "number", "aria-label": S.deviceEntityLabel(e), min: a.min, max: a.max, step: a.step || 1, value: e.state, disabled: !canAct, onclick: stop });
      input.addEventListener("change", () => run(e, { type: "setValue", value: Number(input.value) }));
      return input;
    }

    function readingRow(e) {
      return h("li.sh-reading.tone-" + S.tone(e) + (S.isUnavailable(e) ? ".off" : ""),
        h("button.sh-reading-main.no-drag", { type: "button", title: e.name, onclick: (ev) => { ev.stopPropagation(); details(e); } },
          h("span", S.deviceEntityLabel(e)), h("b", S.stateText(e) || S.STATES[e.state] || e.state)),
        readingControl(e));
    }

    /** The device's state line: its main entity's state, the key value if asked, a low battery. */
    function deviceState(dev, withKey) {
      const key = withKey ? S.keyReading(dev) : null;
      return [dev.primary.state === "unavailable" ? "Offline" : S.stateText(dev.primary), key ? S.stateText(key) : null, S.hasLowBattery(dev) ? "Low battery" : null]
        .filter(Boolean).join(" · ");
    }

    /** Every entity of a device, each with its control and a way to its own details. */
    function deviceDetails(dev) {
      sheet({
        title: dev.name,
        icon: ic(S.domainIcon(dev.primary)),
        body: [h("p.sh-detail-state.tone-" + S.tone(dev.primary), deviceState(dev, true)),
          h("ul.sh-readings.sh-readings-all", [dev.primary, ...dev.readings].map(readingRow)),
          !canAct ? h("p.widget-note", blockedWhy) : null].filter(Boolean),
        actions: [{ label: "Close" }],
      });
    }

    function deviceRow(dev) {
      const p = dev.primary;
      const key = S.keyReading(dev);
      return h("li.sh-row.sh-device-row.tone-" + S.tone(p) + (p.state === "unavailable" ? ".off" : ""),
        h("div.sh-device-line",
          h("button.sh-row-main.no-drag", { type: "button", onclick: () => deviceDetails(dev) },
            h("span.sh-icon", ic(S.domainIcon(p))),
            h("span.sh-text", h("b", { title: dev.name }, dev.name), h("small", deviceState(dev, false)))),
          key && historyOf.has(key.id) ? S.spark(historyOf.get(key.id)) : null,
          quick(p)),
        dev.readings.length ? h("ul.sh-readings", dev.readings.map(readingRow)) : null);
    }

    function deviceTile(dev) {
      const p = dev.primary;
      const pa = S.primaryAction(p);
      const on = S.isActive(p) && !S.isPassive(p);
      const key = S.keyReading(dev);
      const graph = o.showDeviceGraph && key && historyOf.has(key.id) ? S.spark(historyOf.get(key.id), "sh-device-graph") : null;
      // The readings that matter most, in their list order.
      const shown = [...dev.readings].sort((a, b) => S.readingRank(dev, a) - S.readingRank(dev, b)).slice(0, 4)
        .sort((a, b) => dev.readings.indexOf(a) - dev.readings.indexOf(b));
      return h("div.sh-tile.sh-device-tile.tone-" + S.tone(p) + (on ? ".on" : "") + (p.state === "unavailable" ? ".off" : ""),
        graph,
        h("button.sh-tile-hit.no-drag", { type: "button", title: pa && canAct ? "Tap to switch, hold for details" : dev.name,
          onclick: () => (pa && canAct ? run(p, pa) : deviceDetails(dev)), oncontextmenu: (ev) => { ev.preventDefault(); deviceDetails(dev); } },
          h("span.sh-icon", ic(S.domainIcon(p))),
          h("b", { title: dev.name }, dev.name),
          h("small", deviceState(dev, o.showDeviceKeyValue))),
        shown.length ? h("ul.sh-readings", shown.map(readingRow)) : null,
        h("button.icon-button.tiny.no-drag.sh-more", { type: "button", title: "Details", onclick: () => deviceDetails(dev) }, icon("chevron")));
    }

    /** A section's entities, with each device's entities folded together when asked. */
    const panelItems = (list) => S.toPanelItems(list, o.groupByDevice, o.readingOrder);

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
        h("div.sh-tiles.size-" + o.controlSize, panelItems(s.entities).map((it) => (it.kind === "device" ? deviceTile(it) : tile(it.entity))))));
    } else if (filter) {
      body = h("ul.sh-list", groups[filter].map((e) => row(e, true)));
    } else {
      body = merged.filter((s) => s.entities.length).map((s) => h("section.sh-section",
        s.title && merged.length > 1 ? h("header.sh-section-head", h("span", s.title), h("small", s.entities.length)) : null,
        h("ul.sh-list", panelItems(s.entities).map((it) => (it.kind === "device" ? deviceRow(it) : row(it.entity, false))))));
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

    // --- the custom card layout (Homarr's custom-layout view) -------------------------------
    function renderCustom() {
      const L = S.Layout;
      const A = (e) => e.attributes || {};
      const iconFor = S.iconFor;
      const layout = d.layout || { version: 1, cards: [] };
      const source = r.integration.id;
      const graphHistory = new Map((r.data.graphHistory || []).map((s) => [s.entityId, s.points]));
      const ownGraphs = r.data.ownGraphs || {};
      const readOnlyWhy = ctx.editing ? blockedWhy : "This control is read-only.";
      const vars = (el, map) => { for (const [k, v] of Object.entries(map)) if (v !== undefined && v !== null) el.style.setProperty(k, v); return el; };
      const width = ctx.el.clientWidth || 600;

      const cards = layout.cards || [];
      const header = o.title || browse ? h("header.sh-head", o.title ? h("b", o.title) : h("span"), browse) : null;
      if (!cards.length) {
        return Hearth.W.put(ctx.el, h("div.smarthome.sh-custom", header,
          h("div.sh-empty", note(ctx.canModify ? "This layout has no cards yet. Add them under Custom layout in this item's settings." : "This layout has no cards yet."))));
      }

      // Stack the cards only when one would be too thin for its controls (responsive.ts).
      const columns = L.needsStacking(cards, width) ? L.stackColumns(width) : L.COLUMNS;
      const stackedGrid = columns < L.COLUMNS;
      const byId = new Map(cards.map((c) => [c.id, c]));

      /** The entity an element shows, unless it belongs to another integration or is gone. */
      const entityOf = (el) => (el.source === source ? entities.get(el.entityId) : undefined);
      const conditionHolds = (el, e) => {
        const c = el.condition;
        if (!c) return true;
        const subject = c.entityId ? entities.get(c.entityId) : e;
        return !!subject && L.compareState(subject.state, c.op, c.value);
      };

      /** The chosen icon when Hearth draws one by that name, otherwise the entity's own. */
      const elementIcon = (el, e) => ic(iconFor(el.icon) || (e ? S.domainIcon(e) : "app"));
      const labelOf = (el) => {
        const iconNode = el.hideIcon ? null : elementIcon(el, el._entity);
        return h("span.shl-label", iconNode, el.hideLabel ? null : h("span.shl-label-text", { title: el._label }, el._label));
      };
      const valueSpan = (text, color, cls = "") => vars(h("span.shl-value" + cls, text), { color });

      /** Brightness, speed or position: the device card's slider (getSliderSpec). */
      function sliderSpec(e) {
        const a = A(e);
        switch (e.domain) {
          case "light": {
            const modes = a.colorModes || [];
            if (!modes.some((m) => ["brightness", "color_temp", "hs", "xy", "rgb", "rgbw", "rgbww", "white"].includes(m))) return null;
            return { value: e.state === "on" ? a.brightness ?? 100 : 0, step: 1, label: "brightness", toAction: (v) => ({ type: "setBrightness", value: v }) };
          }
          case "fan":
            if (!S.has(e, 1)) return null;
            return { value: e.state === "on" ? a.percentage ?? 0 : 0, step: a.percentageStep || 1, label: "speed", toAction: (v) => ({ type: "setFanPercentage", value: v }) };
          case "cover":
            if (e.deviceClass === "garage" || !S.has(e, 4)) return null;
            return { value: a.position ?? 0, step: 1, label: "position", toAction: (v) => ({ type: "setPosition", value: v }) };
          default:
            return null;
        }
      }

      function rangeInput(e, spec, can, vertical, onPreview) {
        const input = h("input.shl-range" + (vertical ? ".vertical" : ""), {
          type: "range", min: 0, max: 100, step: spec.step, value: spec.value, disabled: !can || S.isUnavailable(e),
          "aria-label": `${e.name} ${spec.label}`,
        });
        vars(input, { "--fill": `${spec.value}%` });
        input.addEventListener("input", () => { vars(input, { "--fill": `${input.value}%` }); onPreview && onPreview(Number(input.value)); });
        input.addEventListener("change", () => act(e, spec.toAction(Number(input.value)), can, readOnlyWhy));
        return input;
      }

      /** The one-tap switch beside a row, as in the automatic list. */
      function quickSwitch(e, can) {
        const p = S.primaryAction(e);
        if (!p) return null;
        const dom = S.toDomain(e.domain);
        const tap = (ev) => { ev.stopPropagation(); act(e, p, can, readOnlyWhy); };
        if (["scene", "script", "button"].includes(dom)) return h("button.icon-button.tiny.no-drag", { type: "button", title: "Run", disabled: !can, onclick: tap }, ic("play"));
        if (dom === "media_player") return h("button.icon-button.tiny.no-drag", { type: "button", title: e.state === "playing" ? "Pause" : "Play", disabled: !can, onclick: tap }, ic(e.state === "playing" ? "pause" : "play"));
        const on = S.isActive(e);
        return h("button.sh-switch.no-drag" + (on ? ".on" : ""), { type: "button", role: "switch", "aria-checked": String(on), title: on ? "Turn off" : "Turn on", disabled: !can, onclick: tap }, h("i"));
      }

      function rowView(el, e, can) {
        return h("div.shl-row",
          h("button.shl-row-main.no-drag", { type: "button", onclick: () => details(e, can, readOnlyWhy) }, labelOf(el), valueSpan(L.formatElementState(e, el), L.ruleColor(e.state, el.rules))),
          quickSwitch(e, can));
      }

      // What a button press does: run a runnable entity, otherwise the safe main action.
      const TRIGGER = ["automation", "scene", "script", "button"];
      function buttonView(el, e, can) {
        const action = S.isUnavailable(e) ? null : TRIGGER.includes(e.domain) ? { type: "trigger" } : S.primaryAction(e);
        const active = S.isActive(e) && !TRIGGER.includes(e.domain) && !S.isPassive(e);
        const b = h("button.shl-button.no-drag" + (active ? ".on" : ""), {
          type: "button",
          title: action && can ? e.name : `${e.name}: ${L.formatElementState(e, el)}`,
          onclick: async () => {
            if (!action || !can) return details(e, can, readOnlyWhy);
            b.classList.add("pending");
            const ok = await act(e, action, can, readOnlyWhy);
            b.classList.remove("pending");
            b.classList.add(ok ? "done" : "failed");
            setTimeout(() => b.classList.remove("done", "failed"), 1500);
          },
        }, el.hideIcon ? null : h("span.shl-button-icon", elementIcon(el, e)), el.hideLabel ? null : h("span.shl-button-label", el._label));
        return b;
      }

      function controlView(el, e, can) {
        const spec = sliderSpec(e);
        if (!spec) return rowView(el, e, can);
        const value = valueSpan(`${spec.value}%`);
        return h("div.shl-control", h("div.shl-head", labelOf(el), value),
          rangeInput(e, spec, can, false, (v) => (value.textContent = `${v}%`)));
      }

      function sliderView(el, e, can) {
        const spec = sliderSpec(e);
        if (!spec) return rowView(el, e, can);
        return h("div.shl-bar", rangeInput(e, spec, can, false), el.hideIcon ? null : h("span.shl-bar-icon", elementIcon(el, e)));
      }

      function pillView(el, e, can) {
        const spec = sliderSpec(e);
        if (!spec) return sliderView(el, e, can);
        const toggle = S.primaryAction(e);
        return h("div.shl-pill", rangeInput(e, spec, can, true),
          el.hideIcon ? null : h("button.shl-pill-icon.no-drag", { type: "button", title: toggle ? "Switch" : e.name, disabled: !toggle || !can,
            onclick: () => toggle && act(e, toggle, can, readOnlyWhy) }, elementIcon(el, e)));
      }

      /** A ring for a percentage (print progress, a program), as Homarr's large control. */
      function ringView(el, e) {
        const value = Math.min(100, Math.max(0, L.numericState(e) ?? 0));
        const color = L.ruleColor(e.state, el.rules);
        const shown = e.state === "unknown" ? "0%" : L.numericState(e) === null ? "—" : L.formatElementState(e, el);
        const ring = h("span.shl-ring", { html: `<svg viewBox="0 0 36 36"><circle cx="18" cy="18" r="15.5" pathLength="100"/><circle class="v" cx="18" cy="18" r="15.5" pathLength="100" stroke-dasharray="${value} 100"/></svg>` },
          valueSpan(shown, color, ".shl-ring-value"));
        if (color) vars(ring, { "--on": color });
        return h("div.shl-ring-tile" + (el.align ? ".align-" + el.align : ""), ring, labelOf(el));
      }

      function tileView(el, e, can) {
        if (!sliderSpec(e) && L.isPercentReading(e)) return ringView(el, e);
        const p = S.primaryAction(e);
        const on = S.isActive(e) && !S.isPassive(e);
        const spec = sliderSpec(e);
        return h("div.shl-tile" + (on ? ".on" : ""),
          h("button.shl-tile-hit.no-drag", { type: "button", title: p && can ? "Tap to switch, right-click for details" : e.name,
            onclick: () => (p && can ? act(e, p, can, readOnlyWhy) : details(e, can, readOnlyWhy)), oncontextmenu: (ev) => { ev.preventDefault(); details(e, can, readOnlyWhy); } },
            el.hideIcon ? null : h("span.sh-icon", elementIcon(el, e)),
            el.hideLabel ? null : h("b", { title: el._label }, el._label),
            h("small", L.formatElementState(e, el))),
          spec ? rangeInput(e, spec, can, false) : null,
          h("button.icon-button.tiny.no-drag.sh-more", { type: "button", title: "Details", onclick: () => details(e, can, readOnlyWhy) }, icon("chevron")));
      }

      function cameraView(el, e, can) {
        const src = A(e).pictureUrl;
        return h("button.shl-camera.no-drag", { type: "button", title: el._label, onclick: () => details(e, can, readOnlyWhy) },
          src ? h("img", { src, alt: "", referrerPolicy: "no-referrer", draggable: false }) : h("span.shl-camera-empty", ic("camera")),
          h("span.shl-camera-bar", el.icon && !el.hideIcon ? elementIcon(el, e) : null, el.hideLabel ? null : h("span", el._label)));
      }

      const bigValue = (el, text, color) => h("div.shl-big" + (el.align ? ".align-" + el.align : ""), labelOf(el),
        vars(h("span.shl-big-value", text), { color, "--chars": Math.max(8, text.length) }));

      const valueView = (el, e) => bigValue(el, L.formatElementState(e, el), L.ruleColor(e.state, el.rules));

      function groupView(el, e) {
        const ids = [...new Set([e.id, ...(el.entityIds || [])])];
        const members = ids.map((id) => entities.get(id)).filter(Boolean);
        const how = el.aggregate || "sum";
        const result = L.aggregate(members, how);
        const text = how === "on" ? `${result ?? 0} / ${members.length}`
          : L.formatLayoutNumber(result, e.unit, { ...el, decimals: el.decimals ?? (how === "avg" ? 1 : undefined) });
        return bigValue(el, text, L.ruleColor(result === null ? null : String(result), el.rules));
      }

      const chipView = (el, e, can) => h("div.shl-chip-wrap.align-" + (el.align || "start"),
        h("button.shl-chip.no-drag", { type: "button", title: e.name, onclick: () => details(e, can, readOnlyWhy) },
          el.hideIcon ? null : elementIcon(el, e), el.label ? h("span", el.label) : null,
          valueSpan(L.formatElementState(e, el), L.ruleColor(e.state, el.rules))));

      const statusView = (el, e) => h("div.shl-status" + (S.isActive(e) && !S.isPassive(e) ? ".on" : "") + (S.isUnavailable(e) ? ".off" : ""),
        labelOf(el), valueSpan(L.formatElementState(e, el), L.ruleColor(e.state, el.rules)));

      function batteryView(el, e) {
        const reported = e.domain === "sensor" ? L.numericState(e) : A(e).batteryLevel;
        const level = reported !== undefined && reported !== null && isFinite(reported) ? Math.round(reported) : null;
        const low = level !== null && level <= 20;
        const shownEl = el.icon ? el : { ...el, icon: low ? "battery-1" : "battery" };
        return h("div.shl-status" + (low ? ".low" : ""), labelOf(shownEl), valueSpan(level === null ? "—" : `${level}%`));
      }

      function progressView(el, e) {
        const value = Math.min(100, Math.max(0, L.numericState(e) ?? 0));
        const color = L.ruleColor(e.state, el.rules);
        const text = e.state === "unknown" ? "0%" : L.formatElementState(e, el);
        return h("div.shl-progress", h("div.shl-head", labelOf(el), valueSpan(text, color)),
          vars(h("span.shl-progress-bar", h("i", { style: { width: `${value}%` } })), { "--on": color }));
      }

      // Lines after the first get these colors (view.tsx SERIES_COLORS).
      const SERIES = ["orange", "teal", "pink", "violet", "yellow", "green"];
      function graphView(el, e) {
        const own = (el.range ?? 24) !== 24 || (el.entityIds || []).length > 0;
        const ids = [...new Set([e.id, ...(el.entityIds || [])])];
        const series = own ? ownGraphs[el.id] || [] : [];
        const color = L.ruleColor(e.state, el.rules);
        const lines = ids.map((id, i) => {
          const pts = own ? (series.find((s) => s.entityId === id) || {}).points : i === 0 ? graphHistory.get(id) || historyOf.get(id) : null;
          const lineEntity = entities.get(id);
          return { id, entity: lineEntity, unit: lineEntity ? lineEntity.unit : null, values: (pts || []).map((p) => p.value),
            color: i === 0 ? color || "var(--on)" : L.layoutColor(SERIES[(i - 1) % SERIES.length]) };
        });
        const primary = lines[0];
        // One scale for the lines in the first line's unit; a fixed end holds (scaleMin/scaleMax).
        const same = lines.filter((l) => (l.unit || "") === (primary.unit || ""));
        const allValues = same.flatMap((l) => l.values).filter((v) => v !== null && v !== undefined);
        let low = el.scaleMin ?? (allValues.length ? Math.min(...allValues) : 0);
        let high = el.scaleMax ?? (allValues.length ? Math.max(...allValues) : low + 1);
        if (el.scaleMax === undefined && high <= low) high = low + 1;
        if (el.scaleMin === undefined && low >= high) low = high - 1;
        const path = (line) => {
          const n = line.values.length;
          if (n < 2) return "";
          let lo = low, hi = high;
          if ((line.unit || "") !== (primary.unit || "")) {
            const vs = line.values.filter((v) => v !== null && v !== undefined);
            if (!vs.length) return "";
            lo = Math.min(...vs); hi = Math.max(...vs); if (hi <= lo) hi = lo + 1;
          }
          let dpath = "", pen = false;
          line.values.forEach((v, i) => {
            if (v === null || v === undefined) { pen = false; return; }
            const x = (i / (n - 1)) * 100, y = 30 - ((Math.min(hi, Math.max(lo, v)) - lo) / (hi - lo)) * 28 - 1;
            dpath += `${pen ? "L" : "M"}${x.toFixed(1)} ${y.toFixed(1)} `;
            pen = true;
          });
          return dpath;
        };
        const svg = h("span.shl-graph-area");
        svg.innerHTML = `<svg viewBox="0 0 100 30" preserveAspectRatio="none">${lines.map((l, i) => `<path data-line="${i}" d="${path(l)}"/>`).join("")}</svg>`;
        svg.querySelectorAll("path").forEach((p) => (p.style.stroke = lines[Number(p.dataset.line)].color));
        const fmtLine = (line, v) => L.formatLayoutNumber(v, line.unit, line === primary ? el : {});
        const legend = lines.length > 1 ? h("div.shl-legend", lines.map((l) => vars(h("span", h("i"), l.entity ? l.entity.name : l.id, " ",
          h("b", fmtLine(l, l.entity ? L.numericState(l.entity) : null))), { "--line": l.color }))) : null;
        const vals = primary.values.filter((v) => v !== null && v !== undefined);
        const stats = el.showMinMax && vals.length ? h("div.shl-graph-range",
          h("span", `↓ ${fmtLine(primary, Math.min(...vals))}`),
          h("span", `Ø ${fmtLine(primary, vals.reduce((a, b) => a + b, 0) / vals.length)}`),
          h("span", `↑ ${fmtLine(primary, Math.max(...vals))}`)) : null;
        return h("div.shl-graph",
          h("div.shl-head", labelOf(el), lines.length === 1 ? valueSpan(L.formatElementState(e, el), color) : null),
          legend, primary.values.length < 2 ? h("small.shl-graph-empty", "No history yet") : svg, stats);
      }

      const VIEWS = { control: controlView, tile: tileView, slider: sliderView, pill: pillView, button: buttonView, camera: cameraView, value: valueView,
        group: groupView, chip: chipView, row: rowView, graph: graphView, status: statusView, battery: batteryView, progress: progressView };

      function staticView(el) {
        if (el.view === "heading") {
          return h("div.shl-heading.align-" + (el.align || "start"), el.icon && !el.hideIcon ? ic(iconFor(el.icon) || "app") : null, h("span", el.label || ""));
        }
        if (el.view === "divider") return h("hr.shl-divider");
        return null;
      }

      /** One element, or null when its condition hides it (faded while editing). */
      function elementNode(el, card) {
        let node;
        let hidden = false;
        if (L.STATIC_VIEWS.includes(el.view)) node = staticView(el);
        else {
          const e = entityOf(el);
          if (!e) {
            node = h("div.shl-status.missing", h("span.shl-label", ic("info"), h("span.shl-label-text", el.label || el.entityId)), h("span.shl-value", "Not available"));
          } else {
            hidden = !conditionHolds(el, e);
            if (hidden && !ctx.editing) return null;
            const item = { ...el, _entity: e, _label: el.label || e.name };
            const can = canAct && !card.readOnly && !el.readOnly;
            node = (VIEWS[el.view] || valueView)(item, e, can);
            node.classList.add("tone-" + S.tone(e));
          }
        }
        if (!node) return null;
        const wrap = h("div.shl-element" + (hidden ? ".condition-hidden" : ""), node);
        // The element's own color, over its card's (inline, so it wins over the entity's tone).
        if (el.accent) vars(node, { "--on": el.accent === "neutral" ? "var(--shl-primary)" : L.layoutColor(el.accent) });
        return wrap;
      }

      function cardNode(card, p) {
        // Elements stored outside the card move into its free space; a card shown narrower than
        // laid out, or whose elements don't fit, stacks them instead.
        const fitted = L.fitElements(card);
        const shown = fitted || card;
        const stack = p.w !== card.w || !fitted;
        const places = stack ? L.stacked(shown, p.w) : L.placements(shown);
        // Rows that hold only hidden collapsing elements shrink away.
        const collapsed = new Set();
        if (!ctx.editing) {
          const gone = new Set(card.elements.filter((el) => el.condition && el.condition.collapse && el.source === source)
            .filter((el) => {
              const c = el.condition;
              const subject = entities.get(c.entityId || el.entityId);
              return !subject || !L.compareState(subject.state, c.op, c.value);
            }).map((el) => el.id));
          const rowCount = Math.max(0, ...places.map((q) => q.y + q.h));
          for (let line = 0; line < rowCount; line++) {
            const inRow = places.filter((q) => q.y <= line && line < q.y + q.h);
            if (inRow.length && inRow.every((q) => gone.has(q.id))) collapsed.add(line);
          }
        }
        const elements = new Map(shown.elements.map((el) => [el.id, el]));
        const cells = places.map((q) => {
          let { y, h: span } = q;
          for (const line of collapsed) {
            if (line < q.y) y--;
            else if (line < q.y + q.h) span--;
          }
          const el = elements.get(q.id);
          if (!span || !el) return null;
          const node = elementNode(el, card);
          return node && vars(node, { "grid-column": `${q.x + 1} / span ${q.w}`, "grid-row": `${y + 1} / span ${span}` });
        });
        const rows = stack ? null : Math.max(1, L.innerRows(card) - collapsed.size);
        const cardBody = vars(h("div.shl-card-body" + (stack ? ".stacked" : ""), cells, card.elements.length ? null : h("span.shl-empty-card", "No elements yet")), {
          "grid-template-columns": `repeat(${p.w}, minmax(0, 1fr))`,
          ...(rows === null ? { "grid-auto-rows": "30px" } : { "grid-template-rows": `repeat(${rows}, minmax(0, 1fr))` }),
        });
        // "By device": the card takes its first entity's color while that entity is on.
        const first = card.colors === "state" ? card.elements.map(entityOf).find(Boolean) : null;
        const tint = first && S.isActive(first) && !S.isPassive(first) ? ".tinted.tone-" + S.tone(first) : "";
        const node = h("section.shl-card.palette-" + (card.colors === "state" ? "colorful" : "boring") + (card.colors === "accent" ? ".colored" : "") + tint,
          { "aria-label": card.title || null }, card.title ? h("h4.shl-card-title", card.title) : null, cardBody);
        vars(node, { "grid-column": `${p.x + 1} / span ${p.w}`, "grid-row": `${p.y + 1} / span ${p.h}` });
        if (card.colors === "accent") vars(node, { "--card-color": L.layoutColor(card.accent || "blue"), "--on": L.layoutColor(card.accent || "blue") });
        return node;
      }

      const grid = vars(h("div.shl-grid" + (stackedGrid ? ".stacked" : ""), L.deriveLayout(cards, columns, width).map((p) => cardNode(byId.get(p.id), p))), {
        "grid-template-columns": `repeat(${columns}, minmax(0, 1fr))`,
        ...(stackedGrid ? { "grid-auto-rows": `${L.ROW_HEIGHT}px` } : { "grid-template-rows": `repeat(${L.ROWS}, minmax(${L.minRowHeight(cards)}px, 1fr))` }),
        gap: `${L.GAP}px`,
      });
      Hearth.W.put(ctx.el, h("div.smarthome.sh-custom", header, grid));

      // Redraw when the widget is resized across the width where its cards stack differently.
      if (ctx.el._shlResize) ctx.el._shlResize.disconnect();
      if (window.ResizeObserver) {
        let frame = 0;
        const ro = new ResizeObserver(() => {
          cancelAnimationFrame(frame);
          frame = requestAnimationFrame(() => {
            const wNow = ctx.el.clientWidth;
            if (!wNow) return;
            const cols = L.needsStacking(cards, wNow) ? L.stackColumns(wNow) : L.COLUMNS;
            if (cols !== columns || (cols < L.COLUMNS && Math.abs(wNow - width) > 40)) Hearth.widgets["smartHome-controls"].render(ctx);
          });
        });
        ro.observe(ctx.el);
        ctx.el._shlResize = ro;
        ctx.onCleanup(() => { cancelAnimationFrame(frame); ro.disconnect(); });
      }
    }
  },
});
