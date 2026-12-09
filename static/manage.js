// Hearth: the Manage area, board settings and profile pages, drawn from the page's JSON.
"use strict";

(() => {
  const { h, $, api, toast, icon, sheet, field, check, iconImg, iconInput, confirmButton } = Hearth;
  const D = Hearth.data();
  const V = D.viewer;
  const has = (p) => (V.permissions || []).includes(p);
  const app = $("#app");
  const reload = () => location.reload();

  // --- frame -------------------------------------------------------------------------------

  const NAV = [
    ["overview", "Overview", "home", true],
    ["boards", "Boards", "board", true],
    ["apps", "Apps", "app", true],
    ["integrations", "Integrations", "plug", true],
    ["search-engines", "Search engines", "search", true],
    ["users", "Users", "user", V.isAdmin],
    ["groups", "Groups", "users", V.isAdmin],
    ["settings", "Settings", "settings", V.isAdmin],
    ["about", "About", "info", true],
  ];

  function frame(title, intro, ...body) {
    const current = D.page;
    const nav = h("nav.manage-nav.glass",
      h("a.manage-brand", { href: "/" }, icon("chevron-left"), "Back to your board"),
      NAV.filter((n) => n[3]).map(([id, label, ic]) => h("a.nav-item" + (current === id ? ".active" : ""), { href: id === "overview" ? "/manage" : `/manage/${id}` }, icon(ic), label)),
      h("div.nav-foot",
        h("a.nav-item" + (current === "profile" ? ".active" : ""), { href: "/profile" }, icon("user"), V.name),
        h("form", { method: "post", action: "/logout" }, h("button.nav-item", icon("logout"), "Log out"))));
    app.replaceChildren(nav, h("main.manage-main", h("header.manage-head", h("h1", title), intro ? h("p.hint", intro) : null), ...body));
  }

  const panel = (...children) => h("section.panel.glass", ...children);
  const empty = (text, action) => h("div.empty-state", h("p", text), action || null);
  const row = (...children) => h("div.list-row", ...children);

  // --- overview ----------------------------------------------------------------------------

  function overview() {
    const tile = (href, ic, n, label) => h("a.overview-tile.glass", { href }, icon(ic), h("b", n), h("span", label));
    frame(`Hello, ${V.name}`, "Everything your boards are made from: apps to link to, integrations to read from, and the people who can see them.",
      h("div.overview-grid",
        tile("/manage/boards", "board", D.boards.length, D.boards.length === 1 ? "board" : "boards"),
        tile("/manage/apps", "app", D.apps.length, D.apps.length === 1 ? "app" : "apps"),
        tile("/manage/integrations", "plug", D.integrations.length, D.integrations.length === 1 ? "integration" : "integrations"),
        V.isAdmin ? tile("/manage/users", "user", (D.users || []).length, (D.users || []).length === 1 ? "user" : "users") : null,
        tile("/manage/search-engines", "search", D.searchEngines.length, "search engines")),
      panel(h("h2", "Getting started"), h("ol.steps",
        h("li", h("a", { href: "/manage/apps" }, "Add your apps"), ": the services you run, with their address and icon."),
        h("li", h("a", { href: "/manage/integrations" }, "Connect integrations"), " to services with an API (Sonarr, qBittorrent, Pi-hole…) so widgets can show their data."),
        h("li", "Open a board, choose ", h("b", "Edit"), " (or press E), and add items: apps, a calendar, your downloads, the weather."))));
  }

  // --- boards ------------------------------------------------------------------------------

  function boards() {
    const home = D.homeBoardId;
    const list = D.boards.map((b) => row(
      h("span.row-icon", b.appearance.logoImageUrl ? h("img", { src: b.appearance.logoImageUrl, alt: "" }) : icon("board")),
      h("div.row-main", h("a.row-title", { href: `/boards/${b.name}` }, b.name),
        h("small", [b.isPublic ? "Public" : "Private", b.id === home ? "home board" : null, `you can ${b.access === "view" ? "view" : b.access === "modify" ? "change" : "manage"} it`].filter(Boolean).join(", "))),
      h("div.row-actions",
        h("a.button.small", { href: `/boards/${b.name}` }, "Open"),
        b.access !== "view" ? h("a.button.small", { href: `/boards/${b.name}/settings` }, "Settings") : null,
        V.isAdmin && b.id !== home ? h("button.button.small", { type: "button", onclick: async () => {
          await api("PUT", "/api/server-settings", { ...D.serverSettings, homeBoardId: b.id }); toast(`${b.name} is now the home board`); setTimeout(reload, 600);
        } }, "Make home") : null,
        has("board-create") ? h("button.button.small", { type: "button", onclick: () => nameDialog("Duplicate board", `${b.name}-copy`, "Duplicate", async (name) => {
          const r = await api("POST", `/api/boards/${b.id}/duplicate`, { name }); location.href = `/boards/${r.name}`;
        }) }, "Duplicate") : null,
        b.access === "full" ? confirmButton("Delete", "Delete for good", async () => { await api("DELETE", `/api/boards/${b.id}`); reload(); }, "button small danger") : null)));
    frame("Boards", "Each board is a page of items. The home board is what people see first.",
      has("board-create") ? h("div.toolbar", h("button.button.primary", { type: "button", onclick: newBoard }, icon("plus"), "New board")) : null,
      panel(list.length ? list : empty("No boards yet.")));
  }

  function nameDialog(title, value, label, done) {
    const name = h("input", { value, required: true, maxLength: 64, pattern: "[A-Za-z0-9_-]+" });
    sheet({ title, body: field("Name", name, "Letters, numbers, - and _. It becomes the board's address."),
      actions: [{ label: "Cancel" }, { spacer: true }, { label, primary: true, onClick: async (close) => { await done(name.value.trim()); close(); } }] });
  }

  function newBoard() {
    const name = h("input", { required: true, maxLength: 64, placeholder: "media" });
    const pub = h("input", { type: "checkbox" });
    sheet({ title: "New board", body: [field("Name", name, "Letters, numbers, - and _. It becomes the board's address."), check("Anyone can view it, even without logging in", pub)],
      actions: [{ label: "Cancel" }, { spacer: true }, { label: "Create board", primary: true, onClick: async () => {
        const r = await api("POST", "/api/boards", { name: name.value.trim(), public: pub.checked }); location.href = `/boards/${r.name}`;
      } }] });
  }

  // --- board settings ----------------------------------------------------------------------

  function boardSettings() {
    const b = D.board;
    const a = { ...b.appearance };
    const full = b.access === "full";
    const body = document.body;

    const tabs = [["general", "General"], ["appearance", "Appearance"], ["layout", "Layout"], ["css", "Custom CSS"], ...(full ? [["access", "Access"], ["danger", "Delete or rename"]] : [])];
    let tab = location.hash.slice(1) || "general";
    const content = h("div");
    const tabBar = h("nav.tabs", tabs.map(([id, label]) => h("a.tab", { href: "#" + id, onclick: () => setTimeout(draw), class: id === tab ? "active" : null, "data-label": label }, label)));

    const text = (key, label, help, attrs = {}) => {
      const i = h("input", { value: a[key] || "", ...attrs });
      i.addEventListener("input", () => (a[key] = i.value));
      return field(label, i, help);
    };
    const imageField = (key, label, help) => {
      const i = h("input", { value: a[key] || "", placeholder: "https://… or upload" });
      i.addEventListener("input", () => (a[key] = i.value));
      const up = h("label.button.small", "Upload", h("input", { type: "file", accept: "image/*", hidden: true, onchange: async (e) => {
        const f = e.target.files[0]; if (!f) return;
        const fd = new FormData(); fd.append("file", f);
        try { const r = await api("POST", "/api/media", fd); i.value = r.url; a[key] = r.url; i.dispatchEvent(new Event("change")); toast("Uploaded"); } catch (x) { toast(x.message); }
      } }));
      return { node: field(label, h("div.inline", i, up), help), input: i };
    };
    const save = async () => {
      const saved = await api("PUT", `/api/boards/${b.id}/appearance`, a);
      Object.assign(a, saved);
      toast("Saved");
    };

    // The scene behind the page now: its colours and, unless the board has its own, its glass.
    let shown = null;
    let onScene = () => {};
    const applyVars = () => { if (shown) for (const [k, v] of Hearth.sceneVars(shown, a)) body.style.setProperty(k, v); };
    function applyScene(s) {
      shown = s;
      applyVars();
      onScene();
      const art = $("[data-scene-art]");
      if (s.id === "custom") art.innerHTML = `<div class="layer photo" style="background-image:url(${JSON.stringify(a.backgroundImageUrl)})"></div>`;
      else art.innerHTML = s.markup;
    }

    function draw() {
      tab = location.hash.slice(1) || "general";
      tabBar.querySelectorAll(".tab").forEach((t) => t.classList.toggle("active", t.getAttribute("href") === "#" + tab));
      let node;
      if (tab === "general") {
        node = panel(h("h2", "General"),
          text("pageTitle", "Title", "Shown at the top of the board. The board's name when empty."),
          text("metaTitle", "Browser tab title", "The title when empty."),
          imageField("logoImageUrl", "Logo").node,
          imageField("faviconImageUrl", "Tab icon").node,
          h("div.toolbar", h("button.button.primary", { type: "button", onclick: () => save().catch((x) => toast(x.message)) }, "Save")));
      } else if (tab === "appearance") {
        const scenes = [...D.scenes, { id: "custom", label: "Your image", group: "Custom", tint: "22 22 30", shadow: "0 0 6", accent: "#a9d1ff", ink: "#f6f7fb", base: "#15161c", glass: D.customGlass, markup: "" }];
        shown = scenes.find((s) => s.id === a.scene) || scenes[0];
        // Thumbnails load as they scroll into view; the page background itself loads at once.
        const lazy = (markup) => markup.replace(/<img /g, '<img loading="lazy" decoding="async" ');
        const scenePick = (s) => {
          const thumb = h("span.thumb", { html: s.id === "custom" ? (a.backgroundImageUrl ? `<span class="layer photo" style="background-image:url(${JSON.stringify(a.backgroundImageUrl)})"></span>` : '<span class="thumb-empty">Your image</span>') : lazy(s.markup) });
          const radio = h("input", { type: "radio", name: "scene", value: s.id, checked: a.scene === s.id, disabled: s.id === "custom" && !a.backgroundImageUrl });
          radio.addEventListener("change", () => { a.scene = s.id; applyScene(s); $(".shuffle-options").hidden = true; });
          return h("label.scene-pick", { style: { "--base": s.base } }, radio, thumb, h("span.scene-name", s.label));
        };
        // Random: a built-in scene picked for you, from every section or one, changing on a timer.
        const sections = [...new Set(D.scenes.map((s) => s.group))];
        const mosaic = sections.slice(1).map((g) => D.scenes.find((s) => s.group === g)).filter(Boolean).slice(0, 4);
        const randomThumb = h("span.thumb.thumb-random",
          h("span.thumb-mosaic", mosaic.map((s) => h("span", { html: lazy(s.markup) }))),
          h("span.thumb-badge", icon("shuffle")));
        const preview = async () => {
          try {
            const q = new URLSearchParams({ group: a.shuffleGroup || "", minutes: a.shuffleMinutes || 0 });
            applyScene(await api("GET", `/api/scenes/pick?${q}`));
          } catch (x) { toast(x.message); }
        };
        const randomRadio = h("input", { type: "radio", name: "scene", value: "random", checked: a.scene === "random" });
        const randomPick = h("label.scene-pick", { style: { "--base": "#15161c" } }, randomRadio, randomThumb, h("span.scene-name", "Random"));
        const from = h("select", h("option", { value: "", selected: !a.shuffleGroup }, "Every wallpaper"),
          ...sections.map((g) => h("option", { value: g, selected: a.shuffleGroup === g }, g)));
        const every = h("select", ...[[0, "Every visit"], [15, "Every 15 minutes"], [60, "Every hour"], [360, "Every 6 hours"], [1440, "Every day"]]
          .map(([v, l]) => h("option", { value: v, selected: a.shuffleMinutes === v }, l)));
        from.addEventListener("change", () => { a.shuffleGroup = from.value; preview(); });
        every.addEventListener("change", () => { a.shuffleMinutes = Number(every.value); });
        const shuffleOptions = h("div.shuffle-options", field("Pick from", from), field("Change", every));
        shuffleOptions.hidden = a.scene !== "random";
        randomRadio.addEventListener("change", () => { a.scene = "random"; shuffleOptions.hidden = false; preview(); });
        const sceneGroups = [...new Set(scenes.map((s) => s.group))].map((group) => h("section.scene-group",
          h("h3", group),
          h("div.scenes", scenes.filter((s) => s.group === group).map(scenePick))));
        sceneGroups.splice(-1, 0, h("section.scene-group", h("h3", "Random"), h("div.scenes", randomPick), shuffleOptions));
        const bg = imageField("backgroundImageUrl", "Background image", "Paste an image address or upload a file, then choose “Your image” above.");
        bg.input.addEventListener("change", () => { if (a.backgroundImageUrl) { a.scene = "custom"; draw(); applyScene(scenes.at(-1)); } });
        // Frost, tint and dim follow the scene, each set so text stays readable on it, until the
        // board chooses its own: moving a slider keeps all three as they are now.
        const glassKeys = ["blur", "glass", "dim"];
        const ownGlass = h("input", { type: "checkbox", checked: glassKeys.some((k) => a[k] != null) });
        const sliders = [];
        const showSliders = () => sliders.forEach(({ key, i, out }) => { const v = a[key] ?? shown.glass[key]; i.value = v; out.textContent = v; });
        const setOwnGlass = (on) => {
          ownGlass.checked = on;
          for (const k of glassKeys) a[k] = on ? (a[k] ?? shown.glass[k]) : null;
          applyVars();
          showSliders();
        };
        ownGlass.addEventListener("change", () => setOwnGlass(ownGlass.checked));
        onScene = showSliders;
        const slider = (key, label, min, max) => {
          const out = h("output");
          const i = h("input", { type: "range", min, max });
          i.addEventListener("input", () => {
            if (!ownGlass.checked) setOwnGlass(true);
            a[key] = Number(i.value);
            out.textContent = i.value;
            applyVars();
          });
          sliders.push({ key, i, out });
          return h("label.slider", h("span", label), out, i);
        };
        const accent = h("input", { type: "color", value: /^#[0-9a-f]{6}$/i.test(a.accent) ? a.accent : "#ffb48c" });
        const useAccent = h("input", { type: "checkbox", checked: !!a.accent });
        const syncAccent = () => { a.accent = useAccent.checked ? accent.value : ""; applyVars(); };
        accent.addEventListener("input", () => { useAccent.checked = true; syncAccent(); });
        useAccent.addEventListener("change", syncAccent);
        // The display font: each choice shows the clock and a title in its own face.
        const fontPick = (f) => {
          const radio = h("input", { type: "radio", name: "font", value: f.id, checked: a.font === f.id });
          radio.addEventListener("change", () => {
            a.font = f.id;
            body.style.setProperty("--display", f.family);
            body.style.setProperty("--fig", f.figureWidth);
          });
          const sample = h("span.font-sample", { style: { fontFamily: f.family } }, h("b", ...Hearth.figures("22:17")), h("span", "home"));
          sample.style.setProperty("--fig", f.figureWidth);
          return h("label.font-pick", radio, sample, h("span.scene-name", f.label));
        };
        const radius = h("select", ...[["xs", "Square"], ["sm", "Small"], ["md", "Medium"], ["lg", "Large"], ["xl", "Round"]].map(([v, l]) => h("option", { value: v, selected: a.itemRadius === v }, l)));
        radius.addEventListener("change", () => (a.itemRadius = radius.value));
        const status = h("input", { type: "checkbox", checked: a.disableStatus });
        status.addEventListener("change", () => (a.disableStatus = status.checked));
        node = panel(h("h2", "Appearance"),
          h("div.wallpaper-heading", h("h3", "Wallpaper theme"),
            h("a", { href: "/assets/wallpapers/credits.txt", target: "_blank", rel: "noopener" }, "Image credits")),
          h("div.wallpaper-groups", sceneGroups), bg.node,
          check("Use my own glass settings", ownGlass, "Each wallpaper has its own frost, tint and dim, set so text on the glass stays easy to read. Moving a slider switches this on."),
          h("div.sliders", slider("blur", "Frost", 0, 40), slider("glass", "Glass tint", 0, 90), slider("dim", "Dim the background", 0, 90)),
          h("div.row", check("Use my own accent colour", useAccent), accent),
          h("section.scene-group", h("h3", "Font"),
            h("p.hint", "For the board's title, the clock, headings and big numbers. Everything else stays in Inter."),
            h("div.fonts", (D.fonts || []).map(fontPick))),
          field("Item corners", radius),
          check("Hide whether apps are up", status),
          h("div.toolbar", h("button.button.primary", { type: "button", onclick: () => save().catch((x) => toast(x.message)) }, "Save")));
        showSliders();
      } else if (tab === "layout") {
        const cols = h("input", { type: "number", min: 1, max: 24, value: a.columnCount });
        cols.addEventListener("input", () => (a.columnCount = Number(cols.value)));
        // Like field(), but a div: a label would pass clicks on its text to the first button.
        const fieldRow = (label, input, help) => h("div.field", h("span", label), input, help ? h("small", help) : null);
        // One choice from a few, as a row of buttons.
        const choice = (key, options) => {
          const group = h("div.segmented", { role: "radiogroup" }, options.map(([v, l]) => {
            const btn = h("button", { type: "button", role: "radio", "aria-checked": String(a[key] === v), class: a[key] === v ? "active" : null }, l);
            btn.addEventListener("click", () => {
              a[key] = v;
              group.querySelectorAll("button").forEach((x) => { x.classList.toggle("active", x === btn); x.setAttribute("aria-checked", String(x === btn)); });
            });
            return btn;
          }));
          return group;
        };
        // Weather beside the header buttons: the weather widget's own place picker and units.
        const wo = a.headerWeatherOptions || {};
        const weatherChoice = choice("headerWeather", [["off", "Off"], ["now", "Now"], ["forecast", "Now + forecast"]]);
        const weatherForm = Hearth.optionsForm([
          { key: "location", input: "location", label: "Place", help: "Where the header's weather is for." },
          { key: "showFeelsLike", input: "switch", label: "Show what it feels like", default: true },
          { key: "showTodayRange", input: "switch", label: "Show today's high and low", default: true },
          { key: "showUv", input: "switch", label: "Show the UV index", default: true },
          { key: "showCurrentWindSpeed", input: "switch", label: "Show wind speed", default: false },
          { key: "useImperialSpeed", input: "switch", label: "Wind in mph", default: false, when: "showCurrentWindSpeed" },
          { key: "isFormatFahrenheit", input: "switch", label: "Fahrenheit", default: false },
          { key: "animateIcons", input: "switch", label: "Animate weather icons", default: false },
          { key: "forecastDayCount", input: "slider", label: "Forecast days", min: 1, max: 7, step: 1, default: 3 },
          // The header is one line, so its forecast days default to the short weekday alone.
          { key: "dateFormat", input: "select", label: "Forecast date format", default: "ddd", choices: [
            ["ddd", "Mon"], ["dddd, MMMM D", "Monday, January 31"], ["dddd, D MMMM", "Monday, 31 January"], ["MMM D", "Jan 31"],
            ["D MMM", "31 Jan"], ["DD/MM/YYYY", "31/01/2026"], ["MM/DD/YYYY", "01/31/2026"], ["DD/MM", "31/01"], ["MM/DD", "01/31"],
          ] },
        ], { location: wo.location || null, showFeelsLike: wo.showFeelsLike !== false, showTodayRange: wo.showTodayRange !== false, showUv: wo.showUv !== false, showCurrentWindSpeed: !!wo.showCurrentWindSpeed, useImperialSpeed: !!wo.useImperialSpeed, isFormatFahrenheit: !!wo.isFormatFahrenheit, animateIcons: !!wo.animateIcons, forecastDayCount: wo.forecastDayCount || 3, dateFormat: wo.dateFormat || "ddd" });
        // Title position only matters while there's a title to place.
        const titleChoice = choice("headerTitle", [["full", "Full"], ["compact", "Compact"], ["hidden", "Hidden"]]);
        const titlePosition = fieldRow("Title position", choice("headerAlign", [["left", "Left"], ["center", "Centre"]]));
        titlePosition.hidden = a.headerTitle === "hidden";
        titleChoice.addEventListener("click", () => { titlePosition.hidden = a.headerTitle === "hidden"; });
        const weatherMore = h("div.fields-group",
          fieldRow("Weather position", choice("headerWeatherSide", [["left", "Left"], ["right", "Right"]]), "Left puts it after the title, or beside the search bar when the title is in the middle."),
          weatherForm.node);
        node = panel(h("h2", "Layout"), field("Columns on wide screens", cols, "Items are sized in columns. Narrow screens use fewer."),
          h("h3", "Header"),
          fieldRow("Height", choice("headerSize", [["normal", "Normal"], ["slim", "Slim"]]), "Slim uses smaller buttons and less space, so the board starts higher."),
          fieldRow("Board title", titleChoice),
          titlePosition,
          fieldRow("Search", choice("headerSearch", [["bar", "Bar"], ["icon", "Icon only"], ["hidden", "Hidden"]]), "F, ⌘K or / opens search however it's shown."),
          fieldRow("Weather", weatherChoice), weatherMore,
          h("div.toolbar", h("button.button.primary", { type: "button", onclick: () => {
            a.headerWeatherOptions = { ...(a.headerWeatherOptions || {}), ...weatherForm.values() };
            save().catch((x) => toast(x.message));
          } }, "Save")));
        weatherMore.hidden = a.headerWeather === "off" || !a.headerWeather;
        weatherChoice.addEventListener("click", () => { weatherMore.hidden = a.headerWeather === "off"; });
      } else if (tab === "css") {
        const css = h("textarea.code", { rows: 16, spellcheck: false, value: a.customCss || "", placeholder: ".kind-clock { … }" });
        css.addEventListener("input", () => (a.customCss = css.value));
        node = panel(h("h2", "Custom CSS"), h("p.hint", "Applied to this board only. Items carry the class kind-<widget> plus any classes you give them under Advanced."), css,
          h("div.toolbar", h("button.button.primary", { type: "button", onclick: () => save().then(() => toast("Saved. Reload the board to see it.")).catch((x) => toast(x.message)) }, "Save")));
      } else if (tab === "access") {
        node = h("div", accessPanel(b), grantsPanel(`/api/boards/${b.id}/permissions`, [["view", "View"], ["modify", "Change"], ["full", "Full access"]], "Who else can see and change this board."));
      } else if (tab === "danger") {
        node = panel(h("h2", "Rename or delete"),
          h("div.toolbar", h("button.button", { type: "button", onclick: () => nameDialog("Rename board", b.name, "Rename", async (name) => { await api("PUT", `/api/boards/${b.id}/name`, { name }); location.href = `/boards/${name}/settings`; }) }, "Rename"),
            confirmButton("Delete this board", "Delete it for good", async () => { await api("DELETE", `/api/boards/${b.id}`); location.href = "/manage/boards"; })));
      }
      content.replaceChildren(node);
    }
    window.addEventListener("hashchange", draw);
    app.replaceChildren(h("main.manage-main.solo",
      h("header.manage-head", h("a.button.small", { href: `/boards/${b.name}` }, icon("chevron-left"), "Back to the board"), h("h1", `${b.name} settings`)),
      tabBar, content));
    draw();
  }

  function accessPanel(b) {
    const pub = h("input", { type: "checkbox", checked: b.isPublic });
    pub.addEventListener("change", async () => {
      try { await api("PUT", `/api/boards/${b.id}/visibility`, { public: pub.checked }); toast(pub.checked ? "Anyone can view it now" : "Only people with access can view it now"); }
      catch (x) { pub.checked = !pub.checked; toast(x.message); }
    });
    return panel(h("h2", "Visibility"), check("Public: anyone can view it, even without logging in", pub));
  }

  /** Per-user and per-group permissions for a board or integration. */
  function grantsPanel(url, levels, intro) {
    const box = panel(h("h2", "People and groups"), h("p.hint", intro), h("div.skeleton"));
    const allUsers = D.users || [];
    const allGroups = D.groups || [];
    api("GET", url).then((grants) => {
      const rows = h("div.grants");
      const add = (g) => {
        const who = h("select",
          h("optgroup", { label: "Groups" }, allGroups.map((x) => h("option", { value: "g:" + (x.id || x.group?.id), selected: g.groupId === (x.id || x.group?.id) }, x.name || x.group?.name))),
          h("optgroup", { label: "Users" }, allUsers.map((u) => h("option", { value: "u:" + u.id, selected: g.userId === u.id }, u.name))));
        const level = h("select", levels.map(([v, l]) => h("option", { value: v, selected: g.permission === v }, l)));
        const r = h("div.grant-row", who, level, h("button.icon-button.small", { type: "button", title: "Remove", onclick: () => r.remove() }, icon("x")));
        rows.append(r);
      };
      grants.forEach(add);
      const save = async () => {
        const out = [...rows.children].map((r) => {
          const [kind, id] = r.children[0].value.split(":");
          return { userId: kind === "u" ? id : null, groupId: kind === "g" ? id : null, permission: r.children[1].value };
        });
        await api("PUT", url, out);
        toast("Saved");
      };
      box.replaceChildren(h("h2", "People and groups"), h("p.hint", intro), rows,
        h("div.toolbar", h("button.button", { type: "button", onclick: () => add({ permission: levels[0][0] }) }, icon("plus"), "Add"),
          h("button.button.primary", { type: "button", onclick: () => save().catch((x) => toast(x.message)) }, "Save")));
    }).catch((x) => box.replaceChildren(h("p.form-error", x.message)));
    return box;
  }

  // --- apps --------------------------------------------------------------------------------

  function apps() {
    const list = D.apps.map((a) => row(
      iconImg(a.iconUrl, a.name),
      h("div.row-main", h("b.row-title", a.name), h("small", a.href || "No address"), a.description ? h("small", a.description) : null),
      h("div.row-actions",
        has("app-modify-all") ? h("button.button.small", { type: "button", onclick: () => appDialog(a) }, "Edit") : null,
        has("app-full-all") ? confirmButton("Delete", "Delete for good", async () => { await api("DELETE", `/api/apps/${a.id}`); reload(); }, "button small danger") : null)));
    frame("Apps", "The services you run. Put them on boards with the App or Bookmarks widgets.",
      has("app-create") ? h("div.toolbar", h("button.button.primary", { type: "button", onclick: () => appDialog(null) }, icon("plus"), "New app")) : null,
      panel(list.length ? list : empty("No apps yet. Add the services you run, like Jellyfin or Home Assistant.")));
  }

  function appDialog(a) {
    const name = h("input", { value: a ? a.name : "", required: true, maxLength: 80 });
    const href = h("input", { type: "url", value: a ? a.href : "", placeholder: "https://jellyfin.home.lan" });
    const ic = iconInput("icon", a ? a.iconUrl : "");
    const desc = h("input", { value: a ? a.description : "", maxLength: 300, placeholder: "Optional" });
    const ping = h("input", { type: "url", value: a ? a.pingUrl : "", placeholder: "Same as the address" });
    let touched = !!(a && a.iconUrl);
    ic.input.addEventListener("keydown", () => (touched = true));
    name.addEventListener("input", async () => {
      if (touched) return;
      const slug = name.value.toLowerCase().trim().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
      const names = await Hearth.iconNames();
      ic.input.value = names.includes(slug) ? slug : "";
      ic.input.dispatchEvent(new Event("input"));
    });
    sheet({
      title: a ? `Edit ${a.name}` : "New app",
      body: [field("Name", name), field("Address", href), field("Icon", ic.node, "A Dashboard Icons name, or an image address."), field("Description", desc), field("Check this address to see whether it's up", ping, "Leave empty to check the app's own address.")],
      actions: [{ label: "Cancel" }, { spacer: true }, { label: a ? "Save app" : "Create app", primary: true, onClick: async () => {
        const body = { name: name.value, href: href.value, iconUrl: ic.input.value, description: desc.value, pingUrl: ping.value };
        if (a) await api("PUT", `/api/apps/${a.id}`, body); else await api("POST", "/api/apps", body);
        reload();
      } }],
    });
  }

  // --- integrations --------------------------------------------------------------------------

  const defsByKind = Object.fromEntries((D.integrationDefs || []).map((d) => [d.kind, d]));
  const CATEGORY = {
    dnsHole: "DNS blocking", mediaService: "Media server", calendar: "Calendar", mediaOrganizer: "Media organiser", mediaSearch: "Media search",
    mediaRelease: "Releases", mediaRequest: "Requests", downloadClient: "Downloads", usenet: "Usenet", torrent: "Torrent", miscellaneous: "Other",
    smartHomeServer: "Smart home", indexerManager: "Indexers", healthMonitoring: "Health", search: "Search", mediaTranscoding: "Transcoding",
    networkController: "Network", notifications: "Notifications", firewall: "Firewall", photoService: "Photos", notes: "Notes",
    mediaMonitoring: "Media monitoring", speedtest: "Speed test", analytics: "Analytics", vpn: "VPN", archiving: "Archiving", ups: "UPS",
    documents: "Documents", mediaLibrary: "Media library", uptimeMonitoring: "Uptime", subtitleManager: "Subtitles", reverseProxy: "Reverse proxy",
    systemMonitoring: "System monitoring", security: "Security", serviceVersion: "Versions", beszel: "Server monitoring", timetable: "Timetable",
  };

  function integrations() {
    if (D.sub === "new") return integrationKindPicker();
    const list = D.integrations.map((i) => {
      const d = defsByKind[i.kind] || { name: i.kind, icon: "", capabilities: [] };
      return row(iconImg(d.icon, i.name),
        h("div.row-main", h("b.row-title", i.name), h("small", `${d.name} · ${i.url}`),
          d.capabilities && d.capabilities.length ? h("small.caps", d.capabilities.join(", ")) : null),
        h("div.row-actions", i.access === "full" ? [
          h("button.button.small", { type: "button", onclick: () => integrationDialog(defsByKind[i.kind], i) }, "Edit"),
          h("button.button.small", { type: "button", onclick: () => grantsDialog(i) }, "Access"),
          confirmButton("Delete", "Delete for good", async () => { await api("DELETE", `/api/integrations/${i.id}`); reload(); }, "button small danger"),
        ] : h("small", i.access === "modify" ? "You can use and control it" : "You can use it")));
    });
    frame("Integrations", "Connections to the services you run, so widgets can show their data and control them. Secrets are encrypted on the server and never sent back to the browser.",
      has("integration-create") ? h("div.toolbar", h("a.button.primary", { href: "/manage/integrations/new" }, icon("plus"), "New integration")) : null,
      panel(list.length ? list : empty("No integrations yet.", has("integration-create") ? h("a.button", { href: "/manage/integrations/new" }, "Connect your first service") : null)));
  }

  function integrationKindPicker() {
    const search = h("input", { type: "search", placeholder: "Find a service: Sonarr, Pi-hole, Jellyfin…", autocomplete: "off", autofocus: true });
    const grid = h("div.kind-grid");
    const draw = () => {
      const q = search.value.trim().toLowerCase();
      const defs = [...D.integrationDefs].sort((a, b) => a.name.localeCompare(b.name)).filter((d) => !q || d.name.toLowerCase().includes(q) || d.kind.toLowerCase().includes(q) || d.categories.some((c) => (CATEGORY[c] || c).toLowerCase().includes(q)));
      grid.replaceChildren(...defs.map((d) => h("button.kind-card.glass", { type: "button", onclick: () => integrationDialog(d, null) },
        iconImg(d.icon, d.name), h("b", d.name), h("small", d.categories.map((c) => CATEGORY[c] || c).join(", ")),
        d.capabilities.length ? h("small.caps", d.capabilities.join(", ")) : h("small.caps.muted", "Stats and custom API only"))));
    };
    search.addEventListener("input", draw);
    frame("New integration", `Pick the service to connect. ${D.integrationDefs.length} kinds, the same as Homarr's.`, h("div.toolbar", search), grid);
    draw();
  }

  async function integrationDialog(def, existing) {
    let form = null;
    if (existing) {
      try { form = await api("GET", `/api/integrations/${existing.id}`); } catch (x) { return toast(x.message); }
    }
    const name = h("input", { value: form ? form.name : def.name, required: true, maxLength: 80 });
    const url = h("input", { type: "url", value: form ? form.url : "", required: true, placeholder: def.defaultPort ? `http://192.168.1.10:${def.defaultPort}` : "https://" });
    const ext = h("input", { type: "url", value: form ? form.externalUrl : "", placeholder: "Optional: the address people click" });
    const appSel = h("select", h("option", { value: "" }, "None"), D.apps.map((a) => h("option", { value: a.id, selected: form && form.appId === a.id }, a.name)));

    // Secrets: the kind offers one or more alternative sets (an API key, or a username and password).
    const saved = form ? form.secrets : {};
    const sets = def.secrets;
    let chosen = Math.max(0, sets.findIndex((s) => s.length && s.every((k) => k in saved)));
    const inputs = {};
    const secretBox = h("div.secret-fields");
    const drawSecrets = () => {
      const kinds = [...new Set([...sets[chosen], ...def.optionalSecrets])];
      secretBox.replaceChildren(...kinds.map((k) => {
        const meta = D.secretKinds[k] || { label: k };
        const isSaved = k in saved;
        const opt = !sets[chosen].includes(k);
        const input = inputs[k] || (meta.multiline ? h("textarea", { rows: 4 }) : h("input", { type: meta.public ? "text" : "password", autocomplete: "new-password" }));
        if (!inputs[k] && meta.public && saved[k]) input.value = saved[k];
        input.placeholder = isSaved && !meta.public ? "Saved. Leave empty to keep it" : opt ? "Optional" : "";
        inputs[k] = input;
        return field(meta.label + (opt ? " (optional)" : ""), input);
      }));
      if (!kinds.length) secretBox.append(h("p.hint", "No credentials needed."));
    };
    const setChooser = sets.length > 1 ? h("div.segmented", sets.map((s, i) => {
      const b = h("button", { type: "button", class: i === chosen ? "active" : null }, s.length ? s.map((k) => (D.secretKinds[k] || {}).label || k).join(" + ") : "No login");
      b.addEventListener("click", () => { chosen = i; [...setChooser.children].forEach((c, j) => c.classList.toggle("active", j === i)); drawSecrets(); });
      return b;
    })) : null;
    drawSecrets();

    const result = h("p.test-result", { hidden: true });
    const payload = () => {
      const kinds = [...new Set([...sets[chosen], ...def.optionalSecrets])];
      const secrets = {};
      for (const k of kinds) if (inputs[k] && inputs[k].value) secrets[k] = inputs[k].value;
      return { name: name.value, kind: def.kind, url: url.value, externalUrl: ext.value, appId: appSel.value || null, secrets };
    };
    const test = async () => {
      result.hidden = false;
      result.className = "test-result";
      result.textContent = "Testing…";
      try {
        const r = await api("POST", "/api/integrations/test", { id: existing ? existing.id : null, ...payload() });
        result.className = "test-result " + (r.ok ? "ok" : "bad");
        result.textContent = r.ok ? "Connected." : r.message;
      } catch (x) { result.className = "test-result bad"; result.textContent = x.message; }
    };
    sheet({
      title: existing ? `Edit ${existing.name}` : `Connect ${def.name}`,
      icon: iconImg(def.icon, def.name),
      body: [field("Name", name), field("Address", url, "Where Hearth reaches it, including any base path (http://host:port/sonarr)."),
        field("External address", ext, "Used for links, when people reach it at a different address."),
        setChooser ? field("Log in with", setChooser) : null, secretBox,
        field("Belongs to app", appSel), result],
      actions: [{ label: "Test connection", onClick: test }, { spacer: true }, { label: "Cancel" }, {
        label: existing ? "Save" : "Create integration", primary: true,
        onClick: async () => {
          if (existing) await api("PUT", `/api/integrations/${existing.id}`, payload());
          else await api("POST", "/api/integrations", payload());
          location.href = "/manage/integrations";
        },
      }],
    });
  }

  function grantsDialog(i) {
    sheet({ title: `Who can use ${i.name}`, wide: true,
      body: grantsPanel(`/api/integrations/${i.id}/permissions`, [["use", "Use (pick it for widgets)"], ["interact", "Interact (pause, toggle…)"], ["full", "Full access (edit, delete)"]],
        "Administrators, and groups with integration permissions, have access anyway."),
      actions: [{ label: "Close" }] });
  }

  // --- search engines ------------------------------------------------------------------------

  function searchEngines() {
    const list = D.searchEngines.map((e) => row(iconImg(e.iconUrl, e.name),
      h("div.row-main", h("b.row-title", e.name), h("small", `Type “${e.short} ” then your search`), h("small", e.type === "integration" ? "Searches an integration" : e.urlTemplate),
        D.serverSettings.defaultSearchEngineId === e.id ? h("small.caps", "Default") : null),
      h("div.row-actions",
        has("search-engine-modify-all") ? h("button.button.small", { type: "button", onclick: () => engineDialog(e) }, "Edit") : null,
        V.isAdmin && D.serverSettings.defaultSearchEngineId !== e.id ? h("button.button.small", { type: "button", onclick: async () => { await api("PUT", "/api/server-settings", { ...D.serverSettings, defaultSearchEngineId: e.id }); reload(); } }, "Make default") : null,
        has("search-engine-full-all") ? confirmButton("Delete", "Delete for good", async () => { await api("DELETE", `/api/search-engines/${e.id}`); reload(); }, "button small danger") : null)));
    frame("Search engines", "Used by the search on every board (Ctrl K). Type an engine's short name and a space to use it.",
      has("search-engine-create") ? h("div.toolbar", h("button.button.primary", { type: "button", onclick: () => engineDialog(null) }, icon("plus"), "New search engine")) : null,
      panel(list.length ? list : empty("No search engines.")));
  }

  function engineDialog(e) {
    const name = h("input", { value: e ? e.name : "", required: true });
    const short = h("input", { value: e ? e.short : "", required: true, maxLength: 8 });
    const ic = iconInput("icon", e ? e.iconUrl : "");
    const type = h("select", h("option", { value: "generic", selected: !e || e.type !== "integration" }, "A web address"), h("option", { value: "integration", selected: e && e.type === "integration" }, "An integration (Overseerr, Jellyseerr…)"));
    const tpl = h("input", { value: e ? e.urlTemplate : "", placeholder: "https://duckduckgo.com/?q=%s" });
    const searchable = D.integrations.filter((i) => (D.searchableKinds || []).includes(i.kind));
    const integ = h("select", searchable.map((i) => h("option", { value: i.id, selected: e && e.integrationId === i.id }, i.name)));
    const tplRow = field("Address", tpl, "Put %s where the search goes.");
    const integRow = field("Integration", integ, searchable.length ? null : "None of your integrations can search yet.");
    const sync = () => { tplRow.hidden = type.value !== "generic"; integRow.hidden = type.value === "generic"; };
    type.addEventListener("change", sync);
    sync();
    sheet({ title: e ? `Edit ${e.name}` : "New search engine",
      body: [field("Name", name), field("Short name", short, "The letters you type before a search, like “g”."), field("Icon", ic.node), field("Searches", type), tplRow, integRow],
      actions: [{ label: "Cancel" }, { spacer: true }, { label: "Save", primary: true, onClick: async () => {
        const body = { name: name.value, short: short.value, iconUrl: ic.input.value, type: type.value, urlTemplate: tpl.value, integrationId: integ.value || null };
        if (e) await api("PUT", `/api/search-engines/${e.id}`, body); else await api("POST", "/api/search-engines", body);
        reload();
      } }] });
  }

  // --- users and groups ----------------------------------------------------------------------

  function users() {
    const groupsOf = (uid) => D.groups.filter((g) => g.members.includes(uid)).map((g) => g.name);
    const list = D.users.map((u) => row(h("span.avatar-dot", u.name.charAt(0).toUpperCase()),
      h("div.row-main", h("b.row-title", u.name, u.id === V.id ? " (you)" : ""), h("small", [u.email, groupsOf(u.id).join(", ") || "No groups"].filter(Boolean).join(" · "))),
      h("div.row-actions",
        h("button.button.small", { type: "button", onclick: () => userDialog(u) }, "Edit"),
        h("button.button.small", { type: "button", onclick: () => passwordDialog(u) }, "Set password"),
        u.id !== V.id ? confirmButton("Delete", "Delete for good", async () => { await api("DELETE", `/api/users/${u.id}`); reload(); }, "button small danger") : null)));
    frame("Users", "People who can log in. What they may do comes from their groups.",
      h("div.toolbar", h("button.button.primary", { type: "button", onclick: () => userDialog(null) }, icon("plus"), "New user")),
      panel(list));
  }

  function userDialog(u) {
    const name = h("input", { value: u ? u.name : "", required: true, minLength: 2, maxLength: 40, autocomplete: "off" });
    const email = h("input", { type: "email", value: u && u.email ? u.email : "", placeholder: "Optional" });
    const pw = h("input", { type: "password", minLength: 8, autocomplete: "new-password" });
    const groupBoxes = D.groups.filter((g) => g.id !== "everyone").map((g) => {
      const cb = h("input", { type: "checkbox", value: g.id, checked: u && g.members.includes(u.id) });
      return h("label.check", cb, h("span", g.name));
    });
    sheet({ title: u ? `Edit ${u.name}` : "New user",
      body: [field("Username", name), field("Email", email), u ? null : field("Password", pw, "At least 8 characters. They can change it under their profile."),
        u ? h("p.hint", "Change group membership on the Groups page.") : h("fieldset.group", h("legend", "Groups"), groupBoxes.length ? groupBoxes : h("p.hint", "No groups yet."))],
      actions: [{ label: "Cancel" }, { spacer: true }, { label: u ? "Save" : "Create user", primary: true, onClick: async () => {
        const memberOf = groupBoxes.map((l) => l.querySelector("input")).filter((c) => c.checked).map((c) => c.value);
        if (u) await api("PUT", `/api/users/${u.id}`, { name: name.value, email: email.value });
        else await api("POST", "/api/users", { name: name.value, email: email.value, password: pw.value, groups: memberOf });
        reload();
      } }] });
  }

  function passwordDialog(u) {
    const pw = h("input", { type: "password", minLength: 8, required: true, autocomplete: "new-password" });
    sheet({ title: `New password for ${u.name}`, body: field("Password", pw, "At least 8 characters. It signs them out everywhere."),
      actions: [{ label: "Cancel" }, { spacer: true }, { label: "Set password", primary: true, onClick: async (close) => { await api("PUT", `/api/users/${u.id}/password`, { password: pw.value }); close(); toast("Password changed"); } }] });
  }

  function groups() {
    const list = D.groups.map((g) => row(icon("users"),
      h("div.row-main", h("b.row-title", g.name),
        h("small", g.id === "everyone" ? "Every user belongs to this group" : `${g.members.length} member${g.members.length === 1 ? "" : "s"}`),
        h("small.caps", g.permissions.length ? g.permissions.join(", ") : "No permissions")),
      h("div.row-actions",
        h("button.button.small", { type: "button", onclick: () => groupDialog(g) }, "Edit"),
        g.id !== "everyone" ? confirmButton("Delete", "Delete for good", async () => { await api("DELETE", `/api/groups/${g.id}`); reload(); }, "button small danger") : null)));
    frame("Groups", "Groups hold permissions. Give someone a permission by adding them to a group that has it.",
      h("div.toolbar", h("button.button.primary", { type: "button", onclick: () => groupDialog(null) }, icon("plus"), "New group")),
      panel(list));
  }

  function groupDialog(g) {
    const name = h("input", { value: g ? g.name : "", required: true, disabled: g && g.id === "everyone" });
    const members = D.users.map((u) => {
      const cb = h("input", { type: "checkbox", value: u.id, checked: g && g.members.includes(u.id) });
      return h("label.check", cb, h("span", u.name));
    });
    const perms = (D.permissionCatalogue || []).map((sec) => h("fieldset.group", h("legend", sec.group),
      sec.permissions.map((p) => h("label.check", h("input", { type: "checkbox", value: p.key, checked: g && g.permissions.includes(p.key) }), h("span", p.label)))));
    sheet({ title: g ? `Edit ${g.name}` : "New group", wide: true,
      body: [field("Name", name),
        g && g.id === "everyone" ? h("p.hint", "Every user is in this group, so these permissions apply to everyone who can log in.") : h("fieldset.group", h("legend", "Members"), h("div.choice-grid", members)),
        h("h3", "Permissions"), h("div.perm-grid", perms)],
      actions: [{ label: "Cancel" }, { spacer: true }, { label: g ? "Save group" : "Create group", primary: true, onClick: async () => {
        const body = {
          name: name.value,
          members: members.map((l) => l.querySelector("input")).filter((c) => c.checked).map((c) => c.value),
          permissions: perms.flatMap((f) => [...f.querySelectorAll("input")]).filter((c) => c.checked).map((c) => c.value),
        };
        if (g) await api("PUT", `/api/groups/${g.id}`, body); else await api("POST", "/api/groups", body);
        reload();
      } }] });
  }

  // --- server settings, about, profile -------------------------------------------------------

  function settings() {
    const s = { ...D.serverSettings };
    const home = h("select", h("option", { value: "" }, "None (the first board people can see)"), D.boards.map((b) => h("option", { value: b.id, selected: s.homeBoardId === b.id }, b.name)));
    const engine = h("select", h("option", { value: "" }, "The first one"), D.searchEngines.map((e) => h("option", { value: e.id, selected: s.defaultSearchEngineId === e.id }, e.name)));
    const newTab = h("input", { type: "checkbox", checked: s.openSearchInNewTab });
    const interval = h("input", { type: "number", min: 10, max: 3600, value: s.statusInterval });
    frame("Settings", "Settings for everyone on this Hearth.",
      panel(h("h2", "Boards"), field("Home board", home, "What people see at the address of this Hearth, unless they chose their own."),
        field("Check whether apps are up every (seconds)", interval)),
      panel(h("h2", "Search"), field("Default search engine", engine, "Used when a search doesn't start with an engine's short name."), check("Open search results in a new tab", newTab)),
      h("div.toolbar", h("button.button.primary", { type: "button", onclick: async () => {
        try {
          await api("PUT", "/api/server-settings", { homeBoardId: home.value || null, defaultSearchEngineId: engine.value || null, openSearchInNewTab: newTab.checked, statusInterval: Number(interval.value) });
          toast("Saved");
        } catch (x) { toast(x.message); }
      } }, "Save settings")));
  }

  function about() {
    frame("About Hearth", null, panel(
      h("p", "Hearth is a start page for your home server: boards of apps and widgets, wired to the services you run. It follows Homarr's design and integrations, rewritten in Rust as a single small binary."),
      h("p", `${D.integrationDefs.length} integration kinds and ${D.widgetCount} widgets are available in this build.`),
      h("p.hint", "Icons come from Dashboard Icons (homarr-labs). Weather and place search come from Open-Meteo. The fonts are Inter and Fraunces.")));
  }

  function profile() {
    const u = D.user;
    const name = h("input", { value: u.name, required: true });
    const email = h("input", { type: "email", value: u.email || "" });
    const home = h("select", h("option", { value: "" }, "The server's home board"), D.boards.map((b) => h("option", { value: b.id, selected: u.homeBoardId === b.id }, b.name)));
    const current = h("input", { type: "password", autocomplete: "current-password" });
    const next = h("input", { type: "password", autocomplete: "new-password", minLength: 8 });
    frame("Your profile", null,
      panel(h("h2", "You"), field("Username", name), field("Email", email), field("Your home board", home),
        h("div.toolbar", h("button.button.primary", { type: "button", onclick: async () => {
          try { await api("PUT", "/api/profile", { name: name.value, email: email.value, homeBoardId: home.value || null }); toast("Saved"); } catch (x) { toast(x.message); }
        } }, "Save"))),
      panel(h("h2", "Password"), field("Current password", current), field("New password", next, "At least 8 characters. Changing it signs you out on other devices."),
        h("div.toolbar", h("button.button", { type: "button", onclick: async () => {
          try { await api("PUT", "/api/profile/password", { current: current.value, newPassword: next.value }); current.value = next.value = ""; toast("Password changed"); } catch (x) { toast(x.message); }
        } }, "Change password"))),
      tokensPanel());
  }

  /** API tokens: for scripts and the `hearth` command line. Each acts as you. */
  function tokensPanel() {
    const list = h("div");
    const fresh = h("div");
    const tokenName = h("input", { placeholder: "What will use it, such as “laptop” or “Claude”", maxLength: 60 });
    const when = (t) => t ? new Date(t * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" }) : "never";
    async function load() {
      try {
        const tokens = await api("GET", "/api/tokens");
        list.replaceChildren(...(tokens.length ? tokens.map((t) => row(icon("key"),
          h("div.row-main", h("b.row-title", t.name), h("small", `Made ${when(t.createdAt)} · last used ${when(t.lastUsedAt)}`)),
          h("div.row-actions", confirmButton("Revoke", "Revoke for good", async () => { await api("DELETE", `/api/tokens/${t.id}`); load(); }, "button small danger"))))
          : [h("p.hint", "No tokens yet.")]));
      } catch (x) { list.replaceChildren(h("p.hint", x.message)); }
    }
    async function create() {
      try {
        const t = await api("POST", "/api/tokens", { name: tokenName.value || "hearth command line" });
        tokenName.value = "";
        const command = `hearth login ${location.origin} --token ${t.token}`;
        const box = h("input.token-value", { readOnly: true, value: command, onfocus: (e) => e.target.select() });
        fresh.replaceChildren(h("div.token-new",
          h("p", h("b", `Token “${t.name}” made.`), " Copy it now: Hearth keeps only a fingerprint of it and can't show it again."),
          h("div.row", box, h("button.button.small", { type: "button", onclick: async () => {
            try { await navigator.clipboard.writeText(command); toast("Copied"); } catch { box.focus(); }
          } }, icon("copy"), "Copy"))));
        load();
      } catch (x) { toast(x.message); }
    }
    load();
    return panel(h("h2", "API tokens"),
      h("p.hint", "For scripts and the hearth command line, so they (or an AI assistant) can set up your boards. A token can do anything you can, until you revoke it."),
      fresh, list,
      h("div.row", tokenName, h("button.button", { type: "button", onclick: create }, icon("plus"), "New token")));
  }

  const pages = { overview, boards, apps, integrations, "search-engines": searchEngines, users, groups, settings, about, profile, "board-settings": boardSettings };
  (pages[D.page] || overview)();
})();
