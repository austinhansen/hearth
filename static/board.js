// Hearth: a board. Draws sections and their grid of items from the page's JSON, loads each
// widget's data, and (for people who may change the board) runs edit mode: drag and resize
// with gridstack, add and configure items, add categories. Changes save themselves.
"use strict";

(() => {
  const { h, $, $$, api, toast, icon, sheet, field, iconImg } = Hearth;
  const D = Hearth.data();
  const board = D.board;
  const canModify = D.access === "modify" || D.access === "full";
  const defs = Object.fromEntries((D.widgets || []).map((w) => [w.kind, w]));
  const apps = Object.fromEntries((D.apps || []).map((a) => [a.id, a]));
  const integrations = Object.fromEntries((D.integrations || []).map((i) => [i.id, i]));
  const columns = board.appearance.columnCount || 10;
  /** Grid rows per square cell: rows are half a column wide. Matches src/widgets/mod.rs. */
  const ROWS_PER_CELL = 2;
  let content = D.content; // { sections, items }
  let editing = false;
  const grids = new Map(); // section id -> GridStack
  const mounted = new Map(); // item id -> { el, body, timer, cleanup, data }
  let status = {};

  Hearth.board = { D, apps, integrations, defs, get editing() { return editing; } };

  const newId = () => Array.from(crypto.getRandomValues(new Uint8Array(15)), (b) => "abcdefghijklmnopqrstuvwxyz234567"[b & 31]).join("");

  // --- header ------------------------------------------------------------------------------

  function header() {
    const a = board.appearance;
    const title = a.pageTitle || board.name;
    const logo = a.logoImageUrl ? h("img.board-logo", { src: a.logoImageUrl, alt: "" }) : h("span.board-logo.mark", icon("home2"));
    const editBtn = canModify
      ? h("button.icon-button.glass", { type: "button", title: "Edit the board (E)", "aria-pressed": "false", data: { editToggle: "" }, onclick: () => setEditing(!editing) }, icon("edit"))
      : null;
    // Board settings choose how much of the header shows: the title full, compact or hidden,
    // search as a bar, an icon or not at all (F, ⌘K and / open it either way), and whether
    // the title sits on the left or in the middle.
    const titleMode = a.headerTitle || "full";
    const searchMode = a.headerSearch || "bar";
    const searchBar = searchMode === "bar"
      ? h("button.search-trigger.glass", { type: "button", onclick: openSpotlight },
        icon("search"), h("span", "Search"), h("kbd", navigator.platform.includes("Mac") ? "⌘K" : "Ctrl K"))
      : null;
    const searchIcon = searchMode === "icon"
      ? h("button.icon-button.glass", { type: "button", title: "Search (F)", "aria-label": "Search", onclick: openSpotlight }, icon("search"))
      : null;
    // The weather sits by the buttons, or on the left: after the title, or beside the search
    // bar when the title is in the middle.
    const weather = headerWeather();
    const left = a.headerWeatherSide === "left";
    const centred = a.headerAlign === "center";
    const start = left && centred && weather ? h("div.header-start", searchBar, weather) : null;
    return h(`header.board-header.title-${titleMode}.search-${searchMode}` + (centred ? ".centred" : "") + (a.headerSize === "slim" ? ".slim" : ""),
      titleMode === "hidden" ? null : h("a.board-title", { href: "/" }, logo, h("span", title)),
      start || (left ? weather : null),
      start ? null : searchBar,
      h("div.header-tools", left ? null : weather, searchIcon, editBtn, userMenu()),
    );
  }

  /** Keep the header on one line with the title whole: show every weather detail, then drop
   *  them one at a time (last forecast day first, the high and low last) while it's crowded. */
  let fitWeather = null;
  function fitHeaderWeather(el, droppable) {
    const head = el.closest(".board-header");
    if (!head) return;
    const title = head.querySelector(".board-title > span:last-child");
    const side = el.parentElement; // the buttons, the title's row, or the centred header's left column
    const crowded = () => head.scrollWidth > head.clientWidth + 1 || side.scrollWidth > side.clientWidth + 1
      || (title && title.scrollWidth > title.clientWidth + 1);
    droppable.forEach((p) => (p.hidden = false));
    for (const p of droppable) {
      if (!crowded()) break;
      p.hidden = true;
    }
  }
  let fitQueued = false;
  window.addEventListener("resize", () => {
    if (fitQueued || !fitWeather) return;
    fitQueued = true;
    requestAnimationFrame(() => { fitQueued = false; fitWeather && fitWeather(); });
  });

  /** The UV index, coloured by the WHO bands: low, moderate, high, very high, extreme. */
  function uvBadge(uv, peak) {
    const n = Math.round(uv);
    const [band, label] = n >= 11 ? ["extreme", "Extreme"] : n >= 8 ? ["very-high", "Very high"] : n >= 6 ? ["high", "High"] : n >= 3 ? ["moderate", "Moderate"] : ["low", "Low"];
    const title = `UV index ${n} (${label})` + (peak != null ? `. Today's peak: ${Math.round(peak)}` : "");
    return h("span.hw-uv.uv-" + band, { title }, h("small", "UV"), h("b", String(n)));
  }

  /** The weather in the header, when the board asks for it: now, or now and the days ahead.
   *  It loads after the page and refreshes every ten minutes, as the weather widget does.
   *  Its options are the weather widget's (see header_options in widgets/kinds/weather.rs, whose
   *  test fails until a new widget option is used here), already filled in with defaults. */
  let weatherTimer = null;
  function headerWeather() {
    const a = board.appearance;
    if (!a.headerWeather || a.headerWeather === "off") return null;
    const { WEATHER, WEATHER_TEXT, WEATHER_DATE, WEATHER_ANIMATION, icon: wicon } = Hearth.W;
    const el = h("div.header-weather.glass", { "aria-live": "polite" });
    const o = a.headerWeatherOptions || {};
    // As in the weather widget (Homarr's formatTemperatureValue): no "-0.0°", "?" when missing.
    const t = (v) => {
      if (typeof v !== "number" || !Number.isFinite(v)) return "?";
      const digits = o.disableTemperatureDecimals ? 0 : 1;
      const s = v.toFixed(digits);
      return (Number(s) === 0 ? (0).toFixed(digits) : s) + "°";
    };
    // As in the weather widget: animated when asked for (weather.css stops it for reduced motion).
    const wx = (code, isDay) => {
      const svg = wicon(WEATHER(code, isDay), "hw-icon");
      const anim = o.animateIcons ? WEATHER_ANIMATION(code, isDay) : null;
      return anim ? h("span.wx-anim.wx-anim-" + anim, svg) : svg;
    };
    const load = async () => {
      try {
        const { data: d } = await api("GET", `/api/boards/${board.id}/header-weather`);
        const c = d.current;
        const today = d.forecast[0] || {};
        el.title = `${d.place ? String(d.place).split(",")[0] + ": " : ""}${WEATHER_TEXT(c.code)}, ${t(today.max)} / ${t(today.min)}`;
        const days = a.headerWeather === "forecast"
          ? d.forecast.slice(1, 1 + Math.max(1, Math.min(7, o.forecastDayCount || 3))).map((f) => h("span.hw-day",
            h("small", WEATHER_DATE(f.date, o.dateFormat || "ddd")),
            wx(f.code, true), h("b", t(f.max))))
          : [];
        const range = o.showTodayRange !== false && today.max != null
          ? h("span.hw-range", { title: "Today's high and low" }, h("span", "↑" + t(today.max)), h("span", "↓" + t(today.min)))
          : null;
        const uv = o.showUv !== false && c.uv != null ? uvBadge(c.uv, today.uvMax) : null;
        const city = o.showCity && d.place ? h("span.hw-place", String(d.place).split(",")[0]) : null;
        const humidity = o.showHumidity && c.humidity != null
          ? h("span.hw-wind", { title: "Humidity" }, wicon("drop", "hw-icon"), h("b", `${c.humidity}%`))
          : null;
        const wind = o.showCurrentWindSpeed && c.wind != null
          ? h("span.hw-wind", { title: "Wind speed" }, wicon("wind", "hw-icon"), h("b", String(Math.round(c.wind))), ` ${d.speedUnit}`)
          : null;
        const feels = o.showFeelsLike !== false && c.feels != null
          ? h("span.hw-feels", { title: "Feels like" }, "feels ", h("b", t(c.feels)))
          : null;
        // replaceChildren writes a null as the text "null", so leave out the parts that are off.
        el.replaceChildren(...[h("span.hw-now", wx(c.code, c.isDay), h("b", t(c.temp))), city, feels, range, humidity, wind, uv, ...days].filter(Boolean));
        el.hidden = false;
        fitWeather = () => fitHeaderWeather(el, [...days].reverse().concat([uv, wind, humidity, feels, range, city].filter(Boolean)));
        fitWeather();
      } catch {
        el.hidden = true; // No place set yet, or Open-Meteo can't be reached: leave the header as it was.
      }
    };
    el.hidden = true;
    load();
    clearInterval(weatherTimer);
    weatherTimer = setInterval(() => { if (!document.hidden) load(); }, 600_000);
    return el;
  }

  function userMenu() {
    const v = D.viewer;
    if (!v.signedIn) return h("a.icon-button.glass", { href: "/login", title: "Log in" }, icon("login"));
    const menu = h("div.menu.glass", { hidden: true },
      h("p.menu-label", v.name),
      h("a.menu-item", { href: "/manage" }, icon("settings"), "Manage"),
      h("a.menu-item", { href: "/profile" }, icon("user"), "Your profile"),
      canModify ? h("a.menu-item", { href: `/boards/${board.name}/settings` }, icon("board"), "Board settings") : null,
      h("form", { method: "post", action: "/logout" }, h("button.menu-item", icon("logout"), "Log out")),
    );
    const btn = h("button.icon-button.glass.avatar", { type: "button", title: v.name, onclick: (e) => { e.stopPropagation(); menu.hidden = !menu.hidden; } },
      v.name.charAt(0).toUpperCase());
    document.addEventListener("click", (e) => { if (!menu.contains(e.target)) menu.hidden = true; });
    return h("div.menu-wrap", btn, menu);
  }

  // --- sections ------------------------------------------------------------------------------

  const collapsedKey = (id) => `hearth-collapsed-${id}`;
  function isCollapsed(s) {
    try { const v = localStorage.getItem(collapsedKey(s.id)); if (v !== null) return v === "1"; } catch {}
    return s.collapsed;
  }

  function sectionEl(s) {
    const grid = h("div.grid-stack", { data: { section: s.id } });
    if (s.kind !== "category") return h("section.board-section.plain", { data: { sectionId: s.id } }, grid);
    const collapsed = isCollapsed(s);
    const head = h("header.category-head",
      h("button.collapse", { type: "button", "aria-expanded": String(!collapsed), onclick: () => toggleCollapse(s) },
        icon("chevron-down"), h("h2", s.name || "Untitled")),
      h("div.edit-only.category-tools",
        h("button.ghost", { type: "button", onclick: () => renameCategory(s) }, "Rename"),
        h("button.ghost", { type: "button", title: "Move up", onclick: () => moveCategory(s, -1) }, "Up"),
        h("button.ghost", { type: "button", title: "Move down", onclick: () => moveCategory(s, 1) }, "Down"),
        h("button.ghost", { type: "button", onclick: () => removeCategory(s) }, "Remove"),
      ),
    );
    return h("section.board-section.category" + (collapsed ? ".collapsed" : ""), { data: { sectionId: s.id } }, head, grid);
  }

  function toggleCollapse(s) {
    const now = !isCollapsed(s);
    try { localStorage.setItem(collapsedKey(s.id), now ? "1" : "0"); } catch {}
    const el = $(`[data-section-id="${s.id}"]`);
    el.classList.toggle("collapsed", now);
    $(".collapse", el).setAttribute("aria-expanded", String(!now));
  }

  // --- items ---------------------------------------------------------------------------------

  function itemShell(item) {
    const def = defs[item.kind];
    const adv = item.advancedOptions || {};
    const body = h("div.item-body");
    const tools = h("div.item-tools.edit-only",
      h("button.icon-button.small", { type: "button", title: "Settings", onclick: () => editItem(item.id) }, icon("settings")),
      h("button.icon-button.small", { type: "button", title: "Duplicate", onclick: () => duplicateItem(item.id) }, icon("copy")),
      h("button.icon-button.small", { type: "button", title: "Remove", onclick: () => removeItem(item.id) }, icon("trash")),
    );
    const classes = (adv.customCssClasses || []).map((c) => "." + c).join("");
    const card = h("div.grid-stack-item-content.item.glass" + classes + `.kind-${item.kind}`,
      { style: adv.borderColor ? { borderColor: adv.borderColor } : null },
      adv.title ? h("header.item-title", adv.title) : null,
      body,
      tools,
    );
    if (!def) body.append(h("p.widget-note", `This widget (${item.kind}) isn't available in this version of Hearth.`));
    const el = h("div.grid-stack-item", { "gs-id": item.id, "gs-x": item.x, "gs-y": item.y, "gs-w": item.w, "gs-h": item.h }, card);
    if (def) {
      el.setAttribute("gs-min-w", def.minSize[0]);
      el.setAttribute("gs-min-h", def.minSize[1]);
    }
    return { el, body };
  }

  function mountItem(item, gridEl) {
    const { el, body } = itemShell(item);
    gridEl.append(el);
    const m = { el, body, item, data: undefined, error: null, cleanups: [] };
    mounted.set(item.id, m);
    renderItem(m);
    loadData(m);
    return el;
  }

  function widgetCtx(m) {
    const def = defs[m.item.kind];
    const opts = Object.assign({}, ...(def ? def.options.map((o) => ({ [o.key]: o.default })) : []), m.item.options);
    return {
      el: m.body,
      // Widgets get their current size in square cells (so a height can be 1.5).
      // A fitted item (see fitGrid) draws as if it had its saved height, so fitting it doesn't
      // make it drop details and shrink again.
      item: { ...m.item, w: m.el.gridstackNode?.w ?? m.item.w, h: ((m.fitted ? savedH(m.item.id) : m.el.gridstackNode?.h) ?? m.item.h) / ROWS_PER_CELL },
      options: opts,
      data: m.data,
      error: m.error,
      loading: m.data === undefined && !m.error && !!(def && def.refresh),
      apps,
      status,
      board,
      viewer: D.viewer,
      editing,
      canModify,
      integrations: m.item.integrationIds.map((id) => integrations[id]).filter(Boolean),
      integrationDefs: D.integrationDefs,
      refresh: () => loadData(m, true),
      action: async (payload) => {
        const r = await api("POST", `/api/items/${m.item.id}/action`, payload);
        loadData(m, true);
        return r;
      },
      saveOptions: (changes) => saveItemOptions(m, changes),
      onCleanup: (fn) => m.cleanups.push(fn),
      // Keep loading while the tab is hidden (the notifications widget, when it may chime).
      pollInBackground: (on) => { m.background = !!on; },
    };
  }

  /** Change some of an item's options from inside its widget, like a table's column layout.
   *  It shows at once; for people who may modify the board it's saved for everyone too. */
  function saveItemOptions(m, changes) {
    m.item.options = { ...m.item.options, ...changes };
    const it = content.items.find((i) => i.id === m.item.id);
    if (it && it !== m.item) it.options = { ...it.options, ...changes };
    renderItem(m);
    if (!canModify || !m.item.id) return;
    // Dragging can change things quickly: send the last state once it settles.
    m.pendingOptions = { ...m.pendingOptions, ...changes };
    clearTimeout(m.optionsTimer);
    m.optionsTimer = setTimeout(async () => {
      const options = m.pendingOptions;
      m.pendingOptions = null;
      try {
        await api("PATCH", `/api/boards/${board.id}/items/${m.item.id}`, { options });
      } catch (e) {
        toast(`Not saved: ${e.message}`, 6000);
      }
    }, 350);
  }

  function renderItem(m) {
    const spec = Hearth.widgets[m.item.kind];
    m.cleanups.splice(0).forEach((f) => { try { f(); } catch {} });
    if (!spec) {
      if (defs[m.item.kind]) m.body.replaceChildren(h("p.widget-note", "Loading…"));
      return;
    }
    try {
      spec.render(widgetCtx(m));
    } catch (e) {
      console.error(e);
      m.body.replaceChildren(h("p.widget-note.error", "This widget couldn't be drawn."));
    }
  }

  /** Seconds between data loads: the item's refresh interval, for kinds that offer one
   *  (src/widgets/mod.rs, refresh_interval), within the option's bounds; else the kind's own. */
  function refreshSecs(m, def) {
    const o = def.refreshOption && def.options.find((x) => x.key === "refreshInterval");
    const v = Number((m.item.options || {}).refreshInterval);
    return o && v > 0 ? Math.min(o.max, Math.max(o.min, v)) : def.refresh;
  }

  async function loadData(m, now) {
    const def = defs[m.item.kind];
    if (!def || !def.refresh) return;
    clearTimeout(m.timer);
    if (document.hidden && !now && !m.background) { m.timer = setTimeout(() => loadData(m), 2000); return; }
    try {
      const r = await api("GET", `/api/items/${m.item.id}/data`);
      m.data = r.data;
      m.error = null;
    } catch (e) {
      m.error = e.message;
    }
    if (mounted.get(m.item.id) === m) renderItem(m);
    m.timer = setTimeout(() => loadData(m), refreshSecs(m, def) * 1000);
  }

  function unmountAll() {
    for (const m of mounted.values()) {
      clearTimeout(m.timer);
      m.cleanups.forEach((f) => { try { f(); } catch {} });
    }
    mounted.clear();
    for (const g of grids.values()) g.destroy(false);
    grids.clear();
  }

  // --- the whole board -----------------------------------------------------------------------

  const app = $("#app");
  const main = h("main.board-main");

  function draw() {
    unmountAll();
    main.replaceChildren();
    for (const s of content.sections) main.append(sectionEl(s));
    if (!content.items.length && !editing) {
      main.append(h("div.empty.glass",
        h("h2", "This board is empty"),
        canModify
          ? h("p", "Choose Edit (or press E), then add apps, a calendar, your downloads and anything else you'd like to see here.")
          : h("p", "Nothing has been added here yet."),
        canModify ? h("button.button.primary", { type: "button", onclick: () => { setEditing(true); openPicker(); } }, "Add your first item") : null,
      ));
    }
    for (const s of content.sections) {
      const gridEl = $(`.grid-stack[data-section="${s.id}"]`, main);
      for (const item of content.items.filter((i) => i.sectionId === s.id)) mountItem(item, gridEl);
      const g = GridStack.init({
        column: columns,
        // Rows are half a column wide; kept that way by the observer below.
        cellHeight: gridEl.offsetWidth / columns / ROWS_PER_CELL || 60,
        margin: 7,
        float: false,
        staticGrid: !editing,
        acceptWidgets: true,
        animate: true,
        draggable: { cancel: "button, input, a, textarea, select, .no-drag" },
        resizable: { handles: "se" },
        columnOpts: { columnMax: columns, breakpointForWindow: true, breakpoints: [{ w: 640, c: Math.min(columns, 2) }, { w: 960, c: Math.min(columns, 6) }] },
      }, gridEl);
      new ResizeObserver(() => {
        const rowH = rowHeight(g);
        if (!fitted.has(g) && rowH > 0 && Math.abs(rowH - g.getCellHeight()) >= 0.5) g.cellHeight(rowH);
        scheduleFit(g);
      }).observe(gridEl);
      // Widgets draw (and redraw) after their data arrives, so fit again when they do.
      new MutationObserver(() => scheduleFit(g)).observe(gridEl, { childList: true, subtree: true, characterData: true });
      gridEl.addEventListener("load", () => scheduleFit(g), true);
      g.on("change added removed", () => { if (editing) scheduleSave(); });
      g.on("resizestop", (_e, el) => { const m = mounted.get(el.getAttribute("gs-id")); if (m) renderItem(m); });
      grids.set(s.id, g);
    }
  }

  // --- fitting items on narrow screens ---------------------------------------------------------
  //
  // On a phone the grid drops to two columns, so most items span the full width while keeping
  // their row count, and rows there are much taller than on the desktop the board was laid out
  // on. Items end up far taller than what they show. So on a narrowed grid (outside edit mode)
  // rows become a few pixels tall and each item takes the height of its content, never more
  // than it would have had (except bookmarks, which reflow into more rows and grow to show every
  // link). The saved layout is untouched, and comes back at full width or in edit mode.

  const FIT_ROW = 4; // px
  const rowHeight = (g) => Math.round((g.cellWidth() / ROWS_PER_CELL) * 10) / 10;
  const savedH = (id) => content.items.find((i) => i.id === id)?.h;
  const fitted = new Set(); // grids drawn with fitted rows
  const fitPending = new Set();

  function scheduleFit(g) {
    if (!fitPending.size) requestAnimationFrame(() => {
      const gs = [...fitPending];
      fitPending.clear();
      gs.forEach((grid) => fitGrid(grid));
    });
    fitPending.add(g);
  }

  function fitGrid(g, editMode = editing) {
    if (!g.el.isConnected) return;
    const narrow = g.getColumn() < columns && !editMode;
    if (!narrow && !fitted.has(g)) return; // at full width the grid's own sizes stand
    const rowH = rowHeight(g);
    if (!(rowH > 0)) return;
    g.batchUpdate();
    if (!narrow) {
      fitted.delete(g);
      g.cellHeight(rowH);
      for (const n of g.engine.nodes) {
        const m = mounted.get(n.id);
        if (m) m.fitted = false;
        g.update(n.el, { h: savedH(n.id) ?? n.h, minH: defs[m?.item.kind]?.minSize[1] });
      }
    } else {
      fitted.add(g);
      if (g.getCellHeight() !== FIT_ROW) g.cellHeight(FIT_ROW);
      for (const n of g.engine.nodes) {
        const m = mounted.get(n.id);
        const card = n.el.firstElementChild;
        const most = (savedH(n.id) ?? 1) * rowH; // what it would have had
        let px = most;
        // Frames, videos and the like have no height of their own to fit to.
        if (card && !card.querySelector("iframe, video, .embed, .video")) {
          const gap = n.el.offsetHeight - card.offsetHeight; // the grid's margin around the card
          card.classList.add("measuring");
          const natural = card.offsetHeight;
          card.classList.remove("measuring");
          // Bookmarks reflow into more rows when narrow, so they may grow to show every link.
          if (natural > 0) px = m?.item.kind === "bookmarks" ? natural + gap : Math.min(most, natural + gap);
        }
        const rows = Math.max(1, Math.ceil(px / FIT_ROW));
        if (m) m.fitted = true;
        if (n.h !== rows || n.minH !== 1) g.update(n.el, { h: rows, minH: 1 });
      }
    }
    g.batchUpdate(false);
  }

  function render() {
    app.replaceChildren(header(), main, editBar());
    draw();
  }

  // --- edit mode -------------------------------------------------------------------------------

  const saveState = h("span.save-state");
  function editBar() {
    if (!canModify) return null;
    return h("div.edit-bar.glass.edit-only",
      h("button.button.primary", { type: "button", onclick: openPicker }, icon("plus"), "Add item"),
      h("button.button", { type: "button", onclick: addCategory }, icon("section"), "Add category"),
      h("a.button", { href: `/boards/${board.name}/settings` }, icon("settings"), "Board settings"),
      saveState,
      h("button.button", { type: "button", onclick: () => setEditing(false) }, "Done"),
    );
  }

  function setEditing(on) {
    // Back to the grid's own sizes before edit mode starts, so that isn't taken as a change.
    if (on) for (const g of grids.values()) fitGrid(g, true);
    editing = on;
    document.body.classList.toggle("editing", on);
    $$("[data-edit-toggle]").forEach((b) => b.setAttribute("aria-pressed", String(on)));
    for (const g of grids.values()) g.setStatic(!on);
    if (!on) for (const g of grids.values()) fitGrid(g);
    for (const m of mounted.values()) renderItem(m);
    if (!on) flushSave();
    if (on && !content.items.length) draw();
  }

  /** Read positions back from the grids (the source of truth while editing). */
  function collect() {
    const items = [];
    const byId = Object.fromEntries(content.items.map((i) => [i.id, i]));
    for (const [sectionId, g] of grids) {
      // On narrow screens the grid shows fewer columns; its positions aren't the board's, so
      // keep the saved ones (moves still change the section and order on the next wide save).
      const full = g.getColumn() === columns;
      for (const n of g.engine.nodes) {
        const it = byId[n.id];
        if (!it) continue;
        items.push(full ? { ...it, sectionId, x: n.x, y: n.y, w: n.w, h: n.h } : { ...it, sectionId });
      }
    }
    // Items in collapsed categories still count.
    for (const it of content.items) if (!items.find((i) => i.id === it.id)) items.push(it);
    content = { sections: content.sections.map((s, i) => ({ ...s, position: i })), items };
    return content;
  }

  let saveTimer;
  let saving = Promise.resolve();
  // Only send the board when this tab changed something. Saving sends the whole board, so a
  // tab left in edit mode must never re-save its stale copy over changes made elsewhere.
  let dirty = false;
  function scheduleSave() {
    dirty = true;
    saveState.textContent = "Saving…";
    clearTimeout(saveTimer);
    saveTimer = setTimeout(flushSave, 500);
  }
  /** Save pending changes now. `changed` marks a change made just before calling. */
  function flushSave(changed = false) {
    clearTimeout(saveTimer);
    if (changed) dirty = true;
    if (!canModify || !dirty) return saving;
    dirty = false;
    const body = collect();
    saving = saving.then(async () => {
      try {
        const saved = await api("PUT", `/api/boards/${board.id}/content`, body);
        // Keep what the server normalized (sizes, options), without redrawing.
        const byId = Object.fromEntries(saved.items.map((i) => [i.id, i]));
        content.items = content.items.map((i) => byId[i.id] ? { ...i, options: byId[i.id].options, advancedOptions: byId[i.id].advancedOptions, integrationIds: byId[i.id].integrationIds } : i);
        saveState.textContent = "Saved";
        setTimeout(() => { if (saveState.textContent === "Saved") saveState.textContent = ""; }, 1500);
      } catch (e) {
        dirty = true;
        saveState.textContent = "";
        toast(`Not saved: ${e.message}`, 6000);
      }
    });
    return saving;
  }

  document.addEventListener("keydown", (e) => {
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName) || e.target.isContentEditable || e.target.closest("dialog[open]");
    const bare = !typing && !e.metaKey && !e.ctrlKey && !e.altKey;
    if ((e.key === "k" && (e.metaKey || e.ctrlKey)) || (bare && (e.key === "/" || e.key === "f"))) { e.preventDefault(); openSpotlight(); return; }
    if (typing || e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === "e" && canModify) setEditing(!editing);
    else if (e.key === "Escape" && editing) setEditing(false);
  });
  window.addEventListener("beforeunload", () => { if (dirty) flushSave(); });

  // --- adding and editing items --------------------------------------------------------------

  function openPicker() {
    const list = h("div.picker-list");
    const search = h("input", { type: "search", placeholder: "Find a widget", autocomplete: "off" });
    const drawList = () => {
      const q = search.value.trim().toLowerCase();
      list.replaceChildren(...Object.values(defs)
        .filter((d) => !q || d.name.toLowerCase().includes(q) || d.description.toLowerCase().includes(q) || d.kind.toLowerCase().includes(q))
        .map((d) => {
          const usable = !d.integrationsRequired || (D.integrations || []).some((i) => i.usable && d.integrations.includes(i.kind));
          return h("button.picker-item", { type: "button", onclick: () => { s.close(); addItem(d); } },
            icon(d.icon), h("span", h("b", d.name), h("small", d.description || ""),
              !usable ? h("small.warn", "Add an integration for it under Manage first.") : null));
        }));
    };
    search.addEventListener("input", drawList);
    const s = sheet({ title: "Add an item", body: [search, list], wide: true, actions: [{ label: "Close" }] });
    drawList();
  }

  function addItem(def) {
    const first = content.sections[0];
    const item = {
      id: newId(), sectionId: first.id, kind: def.kind,
      options: Object.fromEntries(def.options.map((o) => [o.key, o.default])),
      advancedOptions: { title: "", customCssClasses: [], borderColor: "" },
      x: 0, y: 0, w: Math.min(def.size[0], columns), h: def.size[1], integrationIds: [],
    };
    // Pre-select integrations of the kinds this widget takes (all of them, like Homarr).
    if (def.integrations.length) {
      item.integrationIds = (D.integrations || []).filter((i) => i.usable && def.integrations.includes(i.kind)).map((i) => i.id).slice(0, def.maxIntegrations || 99);
    }
    content.items.push(item);
    const g = grids.get(first.id);
    const el = mountItem(item, $(`.grid-stack[data-section="${first.id}"]`, main));
    g.makeWidget(el, { autoPosition: true });
    el.scrollIntoView({ behavior: "smooth", block: "center" });
    scheduleSave();
    if (def.options.length || def.integrations.length) setTimeout(() => editItem(item.id, true), 200);
  }

  function duplicateItem(id) {
    collect();
    const src = content.items.find((i) => i.id === id);
    const copy = { ...structuredClone(src), id: newId() };
    content.items.push(copy);
    const el = mountItem(copy, $(`.grid-stack[data-section="${copy.sectionId}"]`, main));
    grids.get(copy.sectionId).makeWidget(el, { autoPosition: true });
    scheduleSave();
  }

  function removeItem(id) {
    const m = mounted.get(id);
    if (m) {
      clearTimeout(m.timer);
      m.cleanups.forEach((f) => { try { f(); } catch {} });
      for (const g of grids.values()) if (m.el.parentElement === g.el) g.removeWidget(m.el);
      mounted.delete(id);
    }
    content.items = content.items.filter((i) => i.id !== id);
    scheduleSave();
  }

  /** The settings dialog for an item: its options, integrations and advanced settings. */
  function editItem(id, isNew) {
    collect();
    const item = content.items.find((i) => i.id === id);
    const def = defs[item.kind];
    const values = { ...Object.fromEntries(def.options.map((o) => [o.key, o.default])), ...item.options };
    let chosen = [...item.integrationIds];
    const form = Hearth.optionsForm(def.options, values, {
      apps: D.apps, onAppsChanged: (list) => { D.apps = list; list.forEach((a) => (apps[a.id] = a)); },
      // For option editors that look at the integrations being chosen (the stats metrics…).
      kind: item.kind, boardId: board.id, integrations: D.integrations || [], integrationDefs: D.integrationDefs || {},
      chosenIntegrations: () => chosen,
    });
    let integrationField = null;
    if (def.integrations.length) {
      const choices = (D.integrations || []).filter((i) => def.integrations.includes(i.kind) && (i.usable || chosen.includes(i.id)));
      const boxes = choices.map((i) => {
        const cb = h("input", { type: "checkbox", checked: chosen.includes(i.id), disabled: !i.usable && !chosen.includes(i.id) });
        cb.addEventListener("change", () => { chosen = cb.checked ? [...chosen, i.id] : chosen.filter((x) => x !== i.id); });
        const d = D.integrationDefs[i.kind] || {};
        return h("label.check.integration-choice", cb, iconImg(d.icon, i.name, "small"), h("span", i.name, h("small", d.name || i.kind)));
      });
      integrationField = h("fieldset.group",
        h("legend", def.maxIntegrations === 1 ? "Integration" : "Integrations"),
        boxes.length ? boxes : h("p.hint", "None yet. Add one under Manage → Integrations, then come back."),
      );
    }
    const adv = item.advancedOptions || {};
    const title = h("input", { value: adv.title || "", maxLength: 80, placeholder: "None" });
    const classes = h("input", { value: (adv.customCssClasses || []).join(" "), placeholder: "Space-separated, for custom CSS" });
    const border = h("input", { value: adv.borderColor || "", placeholder: "e.g. #ffb48c" });
    const advanced = h("details.advanced", h("summary", "Advanced"),
      field("Title above the item", title), field("CSS classes", classes), field("Border colour", border));

    sheet({
      title: `${isNew ? "New" : "Edit"} ${def.name.toLowerCase()}`,
      icon: icon(def.icon),
      wide: def.options.length > 6,
      body: [integrationField, form.node, advanced],
      actions: [
        { label: isNew ? "Remove it" : "Cancel", onClick: (close) => { if (isNew) removeItem(id); close(); } },
        { spacer: true },
        {
          label: "Save", primary: true,
          onClick: async (close) => {
            if (def.integrationsRequired && !chosen.length && (D.integrations || []).some((i) => def.integrations.includes(i.kind))) {
              throw new Error("Choose at least one integration.");
            }
            item.options = form.values();
            item.integrationIds = chosen;
            item.advancedOptions = {
              title: title.value.trim(),
              customCssClasses: classes.value.split(/\s+/).filter(Boolean),
              borderColor: border.value.trim(),
            };
            close();
            await flushSave(true);
            redrawItem(item);
          },
        },
      ],
    });
  }

  function redrawItem(item) {
    const m = mounted.get(item.id);
    if (!m) return;
    const { el, body } = itemShell(item);
    m.el.querySelector(".grid-stack-item-content").replaceWith(el.querySelector(".grid-stack-item-content"));
    m.body = body;
    m.item = item;
    m.data = undefined;
    m.error = null;
    renderItem(m);
    loadData(m, true);
  }

  // --- categories ----------------------------------------------------------------------------

  function addCategory() {
    const name = h("input", { required: true, maxLength: 80, placeholder: "Media, Network, Home…" });
    sheet({
      title: "Add a category",
      body: field("Name", name),
      actions: [{ label: "Cancel" }, { spacer: true }, {
        label: "Add category", primary: true,
        onClick: async (close) => {
          if (!name.value.trim()) throw new Error("Give the category a name.");
          collect();
          // A category, then an empty section after it (as Homarr does), so items can sit below.
          content.sections.push({ id: newId(), kind: "category", name: name.value.trim(), position: 0, collapsed: false });
          content.sections.push({ id: newId(), kind: "empty", name: "", position: 0, collapsed: false });
          close();
          await flushSave(true);
          draw();
        },
      }],
    });
  }

  function renameCategory(s) {
    const name = h("input", { value: s.name, required: true, maxLength: 80 });
    sheet({
      title: "Rename category",
      body: field("Name", name),
      actions: [{ label: "Cancel" }, { spacer: true }, {
        label: "Rename", primary: true,
        onClick: async (close) => {
          collect();
          content.sections.find((x) => x.id === s.id).name = name.value.trim() || s.name;
          close();
          await flushSave(true);
          draw();
        },
      }],
    });
  }

  async function moveCategory(s, dir) {
    collect();
    const cats = content.sections.filter((x) => x.kind === "category");
    const i = cats.findIndex((x) => x.id === s.id);
    const j = i + dir;
    if (j < 0 || j >= cats.length) return;
    // Swap the two categories' positions among all sections.
    const a = content.sections.indexOf(cats[i]);
    const b = content.sections.indexOf(cats[j]);
    [content.sections[a], content.sections[b]] = [content.sections[b], content.sections[a]];
    await flushSave(true);
    draw();
  }

  function removeCategory(s) {
    const n = content.items.filter((i) => i.sectionId === s.id).length;
    sheet({
      title: `Remove ${s.name || "this category"}?`,
      body: h("p.hint", n ? `Its ${n} item${n === 1 ? "" : "s"} will be removed too.` : "It has no items."),
      actions: [{ label: "Cancel" }, { spacer: true }, {
        label: "Remove", danger: true,
        onClick: async (close) => {
          collect();
          content.items = content.items.filter((i) => i.sectionId !== s.id);
          content.sections = content.sections.filter((x) => x.id !== s.id);
          if (!content.sections.length) content.sections.push({ id: newId(), kind: "empty", name: "", position: 0, collapsed: false });
          close();
          await flushSave(true);
          draw();
        },
      }],
    });
  }

  // --- search (Ctrl K) -----------------------------------------------------------------------

  function openSpotlight() {
    if ($("dialog.spotlight")) return;
    const engines = D.searchEngines || [];
    const def = engines.find((e) => e.id === D.defaultSearchEngineId) || engines[0];
    const input = h("input.spotlight-input", { type: "search", placeholder: def ? `Search apps, boards, or the web with ${def.name}` : "Search apps and boards", autocomplete: "off", spellcheck: false });
    const results = h("div.spotlight-results");
    const dialog = h("dialog.spotlight.glass", h("div.spotlight-bar", icon("search"), input), results);
    dialog.addEventListener("close", () => dialog.remove());
    dialog.addEventListener("click", (e) => { if (e.target === dialog) dialog.close(); });
    document.body.append(dialog);
    dialog.showModal();
    input.focus();
    let active = 0;
    let items = [];
    let seq = 0;

    const go = (href) => {
      if (!href) return;
      if (D.openSearchInNewTab || /^https?:/.test(href) && !href.startsWith(location.origin)) window.open(href, "_blank", "noopener");
      else location.href = href;
      dialog.close();
    };
    const paint = () => {
      results.replaceChildren(...items.map((it, i) => h("button.spotlight-item" + (i === active ? ".active" : ""), { type: "button", onclick: () => go(it.href) },
        it.icon ? iconImg(it.icon, it.title, "small") : icon(it.glyph || "search"),
        h("span", h("b", it.title), it.subtitle ? h("small", it.subtitle) : null), h("small.group", it.group))));
    };
    const update = async () => {
      const q = input.value.trim();
      const mine = ++seq;
      items = [];
      // "g cats" searches with the engine whose short name is "g".
      const m = /^(\S+)\s+(.+)$/.exec(q);
      const engine = m && engines.find((e) => e.short.toLowerCase() === m[1].toLowerCase());
      if (engine) {
        if (engine.type === "integration") {
          try {
            const hits = await api("GET", `/api/search?engine=${encodeURIComponent(engine.id)}&q=${encodeURIComponent(m[2])}`);
            if (mine !== seq) return;
            items = hits.map((x) => ({ ...x, group: engine.name }));
          } catch (e) { items = [{ title: e.message, group: engine.name }]; }
        } else {
          items = [{ title: `Search ${engine.name} for “${m[2]}”`, href: engine.urlTemplate.replace("%s", encodeURIComponent(m[2])), icon: engine.iconUrl, group: "web" }];
        }
      } else if (q) {
        const local = (D.apps || []).filter((a) => (a.name + " " + a.description).toLowerCase().includes(q.toLowerCase()))
          .slice(0, 8).map((a) => ({ title: a.name, subtitle: a.description, href: a.href, icon: a.iconUrl, group: "app" }));
        items = local;
        if (def) items.push({ title: `Search ${def.name} for “${q}”`, href: def.urlTemplate ? def.urlTemplate.replace("%s", encodeURIComponent(q)) : "", icon: def.iconUrl, group: "web" });
        try {
          const hits = await api("GET", `/api/search?q=${encodeURIComponent(q)}`);
          if (mine !== seq) return;
          const boards = hits.filter((x) => x.group === "boards").map((x) => ({ ...x, glyph: "board", group: "board" }));
          items = [...local, ...boards, ...items.slice(local.length)];
        } catch {}
      } else {
        items = engines.map((e) => ({ title: e.name, subtitle: `Type “${e.short} ” then your search`, icon: e.iconUrl, group: "engine" }));
      }
      active = 0;
      paint();
    };
    input.addEventListener("input", update);
    input.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown") { active = Math.min(items.length - 1, active + 1); paint(); e.preventDefault(); }
      else if (e.key === "ArrowUp") { active = Math.max(0, active - 1); paint(); e.preventDefault(); }
      else if (e.key === "Enter") { e.preventDefault(); go(items[active] && items[active].href); }
    });
    update();
  }

  // --- status lights -------------------------------------------------------------------------

  async function pollStatus() {
    if (!document.hidden && Object.keys(apps).length && !board.appearance.disableStatus) {
      try {
        status = await api("GET", "/api/status");
        for (const m of mounted.values()) if (m.item.kind === "app" || m.item.kind === "bookmarks") renderItem(m);
      } catch {}
    }
    setTimeout(pollStatus, 20_000);
  }

  // --- random background ---------------------------------------------------------------------

  /** With a random background, move on to the next scene when its time slot ends. */
  function shuffleBackground() {
    const a = board.appearance;
    if (a.scene !== "random" || !a.shuffleMinutes) return;
    const len = a.shuffleMinutes * 60_000;
    const next = () => {
      const at = (Math.floor(Date.now() / len) + 1) * len;
      setTimeout(async () => {
        try {
          const q = new URLSearchParams({ group: a.shuffleGroup || "", minutes: a.shuffleMinutes, at });
          await Hearth.showScene(await api("GET", `/api/scenes/pick?${q}`), a);
        } catch {}
        next();
      }, Math.max(1000, at - Date.now()));
    };
    next();
  }

  render();
  pollStatus();
  shuffleBackground();
})();
