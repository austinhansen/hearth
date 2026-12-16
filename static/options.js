// Hearth: builds a widget's settings form from its option definitions (see src/widgets/mod.rs).
"use strict";

/** Wall-clock times in an IANA zone, with Intl only (Homarr's countdown/recurrence.ts, which
 *  uses dayjs). Shared by the countdown's settings and its renderer. */
Hearth.zoned = (() => {
  const MIN = 60000;
  const DAY = 86400000;
  const fmts = new Map();
  const fmt = (tz) => {
    if (!fmts.has(tz)) {
      let f;
      try {
        f = new Intl.DateTimeFormat("en-US", { timeZone: tz, hourCycle: "h23", year: "numeric", month: "numeric", day: "numeric", hour: "numeric", minute: "numeric", second: "numeric" });
      } catch { f = null; }
      fmts.set(tz, f);
    }
    return fmts.get(tz);
  };
  const supported = (tz) => !!tz && !!fmt(tz);
  /** The wall clock in `tz` at instant `ms`: { year, month, day, hour, minute, second }. */
  function wall(ms, tz) {
    const p = {};
    for (const x of fmt(tz).formatToParts(new Date(ms))) if (x.type !== "literal") p[x.type] = Number(x.value);
    return { year: p.year, month: p.month, day: p.day, hour: p.hour % 24, minute: p.minute, second: p.second };
  }
  const naive = (w) => Date.UTC(w.year, w.month - 1, w.day, w.hour, w.minute, w.second);
  /** The zone's offset from UTC at instant `ms`, in minutes. */
  const offset = (ms, tz) => Math.round((naive(wall(ms, tz)) - Math.floor(ms / 1000) * 1000) / MIN);
  const same = (a, b) => a.year === b.year && a.month === b.month && a.day === b.day && a.hour === b.hour && a.minute === b.minute && a.second === b.second;
  function exact(w, tz) {
    const n = naive(w);
    const offsets = new Set([-2, -1, 0, 1, 2].map((d) => offset(n + d * DAY, tz)));
    return [...offsets].map((o) => n - o * MIN).filter((ms) => same(w, wall(ms, tz))).sort((a, b) => a - b);
  }
  /** A wall-clock time in `tz` as an instant (ms): the earlier one when the time repeats, the
   *  first valid minute after a DST gap. null when the zone is unknown. */
  function resolve(w, tz) {
    if (!supported(tz)) return null;
    const hit = exact(w, tz);
    if (hit.length) return hit[0];
    const n = Date.UTC(w.year, w.month - 1, w.day, w.hour, w.minute);
    for (let m = 1; m <= 180; m += 1) {
      const d = new Date(n + m * MIN);
      const c = exact({ year: d.getUTCFullYear(), month: d.getUTCMonth() + 1, day: d.getUTCDate(), hour: d.getUTCHours(), minute: d.getUTCMinutes(), second: d.getUTCSeconds() }, tz);
      if (c.length) return c[0];
    }
    return null;
  }
  /** "YYYY-MM-DDTHH:mm[:ss]" (a datetime-local value) to its parts, or null when invalid. */
  function parse(value) {
    const m = /^(\d{4})-(\d{2})-(\d{2})[ T](\d{2}):(\d{2})(?::(\d{2}))?$/.exec(value || "");
    if (!m) return null;
    const w = { year: +m[1], month: +m[2], day: +m[3], hour: +m[4], minute: +m[5], second: +(m[6] || 0) };
    const d = new Date(naive(w));
    return d.getUTCFullYear() === w.year && d.getUTCMonth() === w.month - 1 && d.getUTCDate() === w.day && w.hour < 24 && w.minute < 60 ? w : null;
  }
  const pad = (n) => String(n).padStart(2, "0");
  /** An instant as a datetime-local value on the wall clock in `tz`. */
  function local(instant, tz) {
    const ms = new Date(instant).getTime();
    if (!supported(tz) || Number.isNaN(ms)) return "";
    const w = wall(ms, tz);
    return `${w.year}-${pad(w.month)}-${pad(w.day)}T${pad(w.hour)}:${pad(w.minute)}`;
  }
  return { supported, wall, resolve, parse, local };
})();

Hearth.optionsForm = (options, values, ctx = {}) => {
  const { h, field, check, api, icon, iconImg } = Hearth;
  const getters = {};
  const rows = {};
  // Switches and selects other options can depend on (see `when` in src/widgets/mod.rs).
  const deciders = {};

  const appLabel = (a) => a ? a.name : "";

  function appSelect(value, onChange) {
    const sel = h("select");
    const fill = (selected) => {
      sel.replaceChildren(h("option", { value: "" }, "Choose an app"),
        ...(ctx.apps || []).map((a) => h("option", { value: a.id, selected: a.id === selected }, appLabel(a))));
    };
    fill(value);
    sel.addEventListener("change", () => onChange && onChange(sel.value));
    const add = h("button.button.small", { type: "button", onclick: () => quickApp((a) => { fill(a.id); onChange && onChange(a.id); }) }, icon("plus"), "New app");
    return { node: h("div.inline", sel, add), get: () => sel.value || null, refill: fill };
  }

  /** Create an app without leaving the board. */
  function quickApp(done) {
    const name = h("input", { required: true, maxLength: 80 });
    const href = h("input", { type: "url", placeholder: "https://jellyfin.home.lan" });
    const iconField = Hearth.iconInput("icon", "");
    const desc = h("input", { maxLength: 300, placeholder: "Optional" });
    name.addEventListener("input", async () => {
      if (iconField.input.dataset.touched) return;
      const slug = name.value.toLowerCase().trim().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
      const names = await Hearth.iconNames();
      iconField.input.value = names.includes(slug) ? slug : "";
      iconField.input.dispatchEvent(new Event("input"));
    });
    iconField.input.addEventListener("keydown", () => (iconField.input.dataset.touched = "1"));
    Hearth.sheet({
      title: "New app",
      body: [field("Name", name), field("Address", href), field("Icon", iconField.node), field("Description", desc)],
      actions: [{ label: "Cancel" }, { spacer: true }, {
        label: "Create app", primary: true,
        onClick: async (close) => {
          const body = { name: name.value, href: href.value, iconUrl: iconField.input.value, description: desc.value };
          const r = await api("POST", "/api/apps", body);
          const created = { id: r.id, ...body, iconUrl: Hearth.resolveIcon(body.iconUrl), pingUrl: "" };
          ctx.apps = [...(ctx.apps || []), created].sort((a, b) => a.name.localeCompare(b.name));
          ctx.onAppsChanged && ctx.onAppsChanged(ctx.apps);
          close();
          done(created);
        },
      }],
    });
  }

  // Bookmarks can hold direct links as well as apps, stored as "url:<href>" (Homarr's
  // bookmark-item.ts), and sort them under groups ([{ id, name, itemIds }]).
  const URL_PREFIX = "url:";
  const normalizeUrl = (raw) => {
    const v = String(raw || "").trim();
    if (!v || /\s/.test(v)) return null;
    const safe = (s) => { try { const u = new URL(s); return /^https?:$/.test(u.protocol) && u.hostname ? s : null; } catch { return null; } };
    if (/^https?:\/\//i.test(v)) return safe(v);
    if (/^(?:localhost(?::\d+)?|(?:[\w-]+\.)+[\w-]+(?::\d+)?)(?:[/?#].*)?$/i.test(v)) return safe("https://" + v);
    return null;
  };
  // One per line; a line of comma-separated addresses counts as several (splitBookmarkUrls).
  const splitUrls = (text) => text.split(/\r?\n+/).flatMap((line) => {
    const t = line.trim();
    if (!t) return [];
    const parts = t.split(",").map((p) => p.trim());
    return parts.length > 1 && parts.every(normalizeUrl) ? parts : [t];
  });

  function appList(value, groupsValue) {
    const ids = Array.isArray(value) ? [...value] : [];
    const withGroups = groupsValue !== undefined;
    const groups = (Array.isArray(groupsValue) ? groupsValue : []).map((g) => ({ id: g.id, name: g.name, itemIds: [...(g.itemIds || [])] }));
    const groupOf = (id) => groups.find((g) => g.itemIds.includes(id));
    const setGroup = (id, gid) => {
      groups.forEach((g) => (g.itemIds = g.itemIds.filter((x) => x !== id)));
      const g = groups.find((x) => x.id === gid);
      if (g) g.itemIds.push(id);
    };
    const list = h("ul.sortable");
    const groupList = h("div.multi-text");
    const describe = (id) => {
      if (id.startsWith(URL_PREFIX)) {
        const href = id.slice(URL_PREFIX.length);
        try {
          const u = new URL(href);
          return { name: u.hostname, iconUrl: u.origin + "/favicon.ico", sub: href };
        } catch { return { name: href, iconUrl: "", sub: href }; }
      }
      const a = (ctx.apps || []).find((x) => x.id === id);
      return a ? { name: a.name, iconUrl: a.iconUrl } : { name: "(deleted app)", iconUrl: "" };
    };
    const draw = () => {
      list.replaceChildren(...ids.map((id, i) => {
        const d = describe(id);
        let pick = null;
        if (withGroups && groups.length) {
          const cur = groupOf(id);
          pick = h("select.small", { title: "Group", onchange: (e) => setGroup(id, e.target.value) },
            h("option", { value: "" }, "No group"),
            ...groups.map((g) => h("option", { value: g.id, selected: !!cur && cur.id === g.id }, g.name || "(unnamed)")));
        }
        return h("li", iconImg(d.iconUrl, d.name, "small"), h("span", { title: d.sub || null }, d.name), pick,
          h("button.icon-button.small", { type: "button", title: "Move up", disabled: i === 0, onclick: () => { [ids[i - 1], ids[i]] = [ids[i], ids[i - 1]]; draw(); } }, icon("arrowUp")),
          h("button.icon-button.small", { type: "button", title: "Move down", disabled: i === ids.length - 1, onclick: () => { [ids[i + 1], ids[i]] = [ids[i], ids[i + 1]]; draw(); } }, icon("arrowDown")),
          h("button.icon-button.small", { type: "button", title: "Remove", onclick: () => { setGroup(id, null); ids.splice(i, 1); draw(); } }, icon("x")));
      }));
      if (!withGroups) return;
      groupList.replaceChildren(...groups.map((g, i) => {
        const inp = h("input", { value: g.name, maxLength: 64, placeholder: "Group name" });
        inp.addEventListener("input", () => (g.name = inp.value));
        inp.addEventListener("change", draw);
        return h("div.inline", inp, h("button.icon-button.small", { type: "button", title: "Remove group", onclick: () => { groups.splice(i, 1); draw(); } }, icon("x")));
      }), h("button.button.small", { type: "button", onclick: () => {
        groups.push({ id: "g" + Date.now().toString(36) + Math.random().toString(36).slice(2, 6), name: "", itemIds: [] });
        draw();
        groupList.querySelector("div.inline:last-of-type input")?.focus();
      } }, icon("plus"), "Add group"));
    };
    const picker = appSelect(null, (id) => { if (id && !ids.includes(id)) { ids.push(id); draw(); } picker.refill(null); });
    draw();
    const node = h("div.app-list", list, picker.node);
    if (!withGroups) return { node, get: () => ids };

    const linkBox = h("textarea", { rows: 3, placeholder: "https://example.com\nwiki.home.lan" });
    const linkNote = h("small");
    const addLinks = () => {
      const bad = [];
      for (const line of splitUrls(linkBox.value)) {
        const href = normalizeUrl(line);
        if (!href) { bad.push(line); continue; }
        const id = URL_PREFIX + href;
        if (!ids.includes(id)) ids.push(id);
      }
      linkBox.value = bad.join("\n");
      linkNote.textContent = bad.length ? "These aren't web addresses: fix or remove them." : "";
      draw();
    };
    const links = h("div.bookmark-links", linkBox,
      h("div.inline", h("button.button.small", { type: "button", onclick: addLinks }, icon("plus"), "Add links"), linkNote));
    return {
      node,
      extra: [field("Direct links, one per line", links), field("Groups", groupList)],
      get: () => ids,
      groups: () => groups
        .map((g) => ({ id: g.id, name: g.name.trim(), itemIds: g.itemIds.filter((x) => ids.includes(x)) }))
        .filter((g) => g.name),
    };
  }

  function multiText(value) {
    const vals = Array.isArray(value) ? [...value] : [];
    const list = h("div.multi-text");
    const draw = () => {
      list.replaceChildren(...vals.map((v, i) => {
        const inp = h("input", { value: v });
        inp.addEventListener("input", () => (vals[i] = inp.value));
        return h("div.inline", inp, h("button.icon-button.small", { type: "button", title: "Remove", onclick: () => { vals.splice(i, 1); draw(); } }, icon("x")));
      }), h("button.button.small", { type: "button", onclick: () => { vals.push(""); draw(); list.querySelector("div.inline:last-of-type input")?.focus(); } }, icon("plus"), "Add"));
    };
    draw();
    return { node: list, get: () => vals.map((v) => v.trim()).filter(Boolean) };
  }

  function location(value) {
    let loc = value && typeof value === "object" ? { ...value } : null;
    const name = h("input", { value: loc ? loc.name : "", placeholder: "Search for a town or city", autocomplete: "off" });
    const results = h("div.results.glass", { hidden: true });
    const coords = h("small", loc ? `${(+loc.latitude).toFixed(3)}, ${(+loc.longitude).toFixed(3)}` : "");
    let t;
    name.addEventListener("input", () => {
      clearTimeout(t);
      t = setTimeout(async () => {
        if (name.value.trim().length < 2) return (results.hidden = true);
        try {
          const places = await api("GET", `/api/geocode?q=${encodeURIComponent(name.value.trim())}`);
          results.replaceChildren(...places.map((p) => h("button", { type: "button", onclick: () => {
            loc = p; name.value = p.name; coords.textContent = `${p.latitude.toFixed(3)}, ${p.longitude.toFixed(3)}`; results.hidden = true;
          } }, p.name)));
          results.hidden = !places.length;
        } catch (e) { Hearth.toast(e.message); }
      }, 300);
    });
    return { node: h("div.place", name, results, coords), get: () => loc };
  }

  /** A JSON value as text, checked as it's typed. Renderers can register a deeper check as
   *  `Hearth.jsonChecks[name] = (value) => message or null`; the server checks again on save. */
  function json(o, value) {
    const text = (x) => (x === null || x === undefined ? "" : JSON.stringify(x, null, 2));
    const area = h("textarea.code", { rows: 14, spellcheck: false }, text(value));
    const error = h("p.form-error", { role: "alert", hidden: true });
    const problem = () => {
      if (!area.value.trim()) return null;
      let parsed;
      try { parsed = JSON.parse(area.value); } catch (e) { return `This isn't valid JSON: ${e.message}`; }
      const deep = (Hearth.jsonChecks || {})[o.check];
      return deep ? deep(parsed) : null;
    };
    let t;
    const show = () => { const p = problem(); error.textContent = p || ""; error.hidden = !p; };
    area.addEventListener("input", () => { clearTimeout(t); t = setTimeout(show, 400); });
    show();
    const node = h("div.json-option", field(o.label, area, o.help), error);
    return {
      node,
      get: () => {
        const p = problem();
        // A hidden option keeps what it had rather than blocking the save.
        if (p) { if (node.hidden) return value; throw new Error(`${o.label}: ${p}`); }
        return area.value.trim() ? JSON.parse(area.value) : o.default;
      },
    };
  }

  let zones = null;
  function timezone(value) {
    zones = zones || (Intl.supportedValuesOf ? Intl.supportedValuesOf("timeZone") : ["UTC"]);
    const sel = h("select", ...zones.map((z) => h("option", { value: z, selected: z === value }, z.replace(/_/g, " "))));
    return { node: sel, get: () => sel.value };
  }

  /** Countdown events (Homarr's dateTimeEventList input): a name, a date and time on the wall
   *  clock of the event's own zone, a yearly repeat, and an optional start for progress. */
  function eventList(o, value) {
    const Z = Hearth.zoned;
    zones = zones || (Intl.supportedValuesOf ? Intl.supportedValuesOf("timeZone") : ["UTC"]);
    const choices = zones.includes("UTC") ? zones : ["UTC", ...zones];
    const here = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
    const newId = () => (crypto.randomUUID ? crypto.randomUUID() : Math.random().toString(36).slice(2));
    // Kept as wall-clock text, so changing an event's zone keeps its time of day (as upstream).
    const evs = (Array.isArray(value) ? value : []).map((e) => {
      const tz = e.timeZone || "UTC";
      return {
        id: e.id || newId(), label: e.label || "", timeZone: tz, recurrence: e.recurrence === "yearly" ? "yearly" : "none",
        target: Z.local(e.targetUtc, tz), start: e.startUtc ? Z.local(e.startUtc, tz) : null,
      };
    });
    const list = h("div.event-list");
    const count = h("small");
    const add = h("button.button.small", { type: "button", onclick: () => {
      const t = new Date(Date.now() + 86400000);
      t.setMinutes(0, 0, 0);
      evs.push({ id: newId(), label: "New event", timeZone: here, recurrence: "none", target: Z.local(t, here), start: null });
      draw();
      list.querySelector(".event-card:last-child input")?.select();
    } }, icon("plus"), "Add event");
    const zoneSelect = (e) => {
      const known = choices.includes(e.timeZone);
      const sel = h("select", known ? null : h("option", { value: e.timeZone, selected: true }, `${e.timeZone} (not supported here)`),
        ...choices.map((z) => h("option", { value: z, selected: z === e.timeZone }, z.replace(/_/g, " "))));
      sel.addEventListener("change", () => (e.timeZone = sel.value));
      return sel;
    };
    const when = (e, key) => {
      const i = h("input", { type: "datetime-local", value: e[key] || "" });
      i.addEventListener("input", () => (e[key] = i.value));
      return i;
    };
    function draw() {
      list.replaceChildren(...evs.map((e, i) => {
        const name = h("input", { value: e.label, maxLength: 64, "aria-label": "Event name" });
        name.addEventListener("input", () => (e.label = name.value));
        const rep = h("select", h("option", { value: "none", selected: e.recurrence === "none" }, "Once"),
          h("option", { value: "yearly", selected: e.recurrence === "yearly" }, "Every year"));
        const track = h("input", { type: "checkbox", checked: e.start !== null });
        const startRow = h("div", e.start !== null ? field("Progress starts", when(e, "start")) : null);
        const progress = h("div", { hidden: e.recurrence === "yearly" }, check("Track progress from a start date", track), startRow);
        rep.addEventListener("change", () => { e.recurrence = rep.value; progress.hidden = e.recurrence === "yearly"; });
        track.addEventListener("change", () => {
          e.start = track.checked ? Z.local(new Date(), e.timeZone) : null;
          startRow.replaceChildren(...(e.start !== null ? [field("Progress starts", when(e, "start"))] : []));
        });
        return h("fieldset.group.event-card",
          h("div.inline", name,
            h("button.icon-button.small", { type: "button", title: "Move up", disabled: i === 0, onclick: () => { [evs[i - 1], evs[i]] = [evs[i], evs[i - 1]]; draw(); } }, icon("arrowUp")),
            h("button.icon-button.small", { type: "button", title: "Move down", disabled: i === evs.length - 1, onclick: () => { [evs[i + 1], evs[i]] = [evs[i], evs[i + 1]]; draw(); } }, icon("arrowDown")),
            h("button.icon-button.small", { type: "button", title: "Remove", onclick: () => { evs.splice(i, 1); draw(); } }, icon("x"))),
          field("Date and time", when(e, "target")),
          h("div.inline", field("Time zone", zoneSelect(e)), field("Repeat", rep)),
          progress);
      }));
      add.disabled = evs.length >= o.max;
      count.textContent = `${evs.length} of ${o.max} events`;
    }
    draw();
    const node = h("fieldset.group", h("legend", o.label), o.help ? h("small", o.help) : null, list, h("div.inline", add, count));
    return {
      node,
      get: () => evs.map((e) => {
        const name = e.label.trim();
        if (!name) throw new Error("Every event needs a name.");
        const at = (text, what) => {
          const w = Z.parse(text);
          const ms = w ? Z.resolve(w, e.timeZone) : null;
          if (ms === null) throw new Error(`“${name}” needs a valid ${what}.`);
          return new Date(ms).toISOString();
        };
        const out = { id: e.id, label: name, targetUtc: at(e.target, "date and time"), timeZone: e.timeZone, recurrence: e.recurrence };
        if (e.recurrence === "none" && e.start !== null) out.startUtc = at(e.start, "start date");
        return out;
      }),
    };
  }

  for (const o of options) {
    const v = values[o.key] ?? o.default;
    // Set by the widget itself (a table's column layout, …): keep it as it is.
    if (o.hidden) { getters[o.key] = () => v; continue; }
    let node;
    let get;
    switch (o.input) {
      case "switch": {
        const cb = h("input", { type: "checkbox", checked: !!v });
        deciders[o.key] = cb;
        node = check(o.label, cb, o.help);
        get = () => cb.checked;
        break;
      }
      case "text": {
        const i = h("input", { value: v ?? "" });
        node = field(o.label, i, o.help);
        get = () => i.value;
        break;
      }
      case "textarea": {
        const i = h("textarea", { rows: 8 }, v ?? "");
        node = field(o.label, i, o.help);
        get = () => i.value;
        break;
      }
      case "number": {
        const i = h("input", { type: "number", min: o.min, max: o.max, step: o.step, value: v ?? 0 });
        node = field(o.label, i, o.help);
        get = () => Math.min(o.max, Math.max(o.min, Number(i.value) || 0));
        break;
      }
      case "slider": {
        const out = h("output", String(v));
        const i = h("input", { type: "range", min: o.min, max: o.max, step: o.step, value: v });
        i.addEventListener("input", () => (out.textContent = i.value));
        node = h("label.slider", h("span", o.label), out, i);
        get = () => Number(i.value);
        break;
      }
      case "select": {
        const s = h("select", ...o.choices.map(([val, label]) => h("option", { value: val, selected: val === v }, label)));
        deciders[o.key] = s;
        node = field(o.label, s, o.help);
        get = () => s.value;
        break;
      }
      case "multiSelect": {
        const chosen = new Set(Array.isArray(v) ? v : []);
        const boxes = o.choices.map(([val, label]) => {
          const cb = h("input", { type: "checkbox", checked: chosen.has(val) });
          cb.addEventListener("change", () => (cb.checked ? chosen.add(val) : chosen.delete(val)));
          return h("label.check", cb, h("span", label));
        });
        node = h("fieldset.group.choice", h("legend", o.label), h("div.choice-grid", boxes));
        get = () => o.choices.map(([val]) => val).filter((val) => chosen.has(val));
        break;
      }
      case "orderedMultiSelect": {
        // Ticked choices, in the order shown: the saved ones first, the rest after them.
        const labels = new Map(o.choices);
        const saved = (Array.isArray(v) ? v : []).filter((val, i, a) => labels.has(val) && a.indexOf(val) === i);
        const chosen = new Set(saved);
        const order = [...saved, ...o.choices.map(([val]) => val).filter((val) => !chosen.has(val))];
        const list = h("ul.ordered-choices");
        const draw = () => list.replaceChildren(...order.map((val, i) => {
          const cb = h("input", { type: "checkbox", checked: chosen.has(val) });
          cb.addEventListener("change", () => (cb.checked ? chosen.add(val) : chosen.delete(val)));
          // After moving, focus stays on the moved row's button (or its other one at an end).
          const move = (by) => {
            [order[i], order[i + by]] = [order[i + by], order[i]];
            draw();
            const buttons = list.children[i + by].querySelectorAll("button");
            const [up, down] = buttons;
            const target = by < 0 ? (up.disabled ? down : up) : (down.disabled ? up : down);
            target.focus();
          };
          const name = labels.get(val);
          return h("li", h("label.check", cb, h("span", name)),
            h("button.icon-button.small", { type: "button", title: `Move ${name} up`, disabled: i === 0, onclick: () => move(-1) }, icon("arrowUp")),
            h("button.icon-button.small", { type: "button", title: `Move ${name} down`, disabled: i === order.length - 1, onclick: () => move(1) }, icon("arrowDown")));
        }));
        draw();
        node = h("fieldset.group.choice", h("legend", o.label), o.help ? h("small", o.help) : null, list);
        get = () => order.filter((val) => chosen.has(val));
        break;
      }
      case "json": {
        // Renderers can offer a proper editor for their JSON option:
        // `Hearth.jsonEditors[check] = (option, value, ctx) => ({ node, get })`.
        const editor = (Hearth.jsonEditors || {})[o.check];
        const x = editor ? editor(o, v, ctx) : json(o, v);
        node = editor ? field(o.label, x.node, o.help) : x.node;
        get = x.get;
        break;
      }
      case "multiText": { const x = multiText(v); node = field(o.label, x.node, o.help); get = x.get; break; }
      case "location": { const x = location(v); node = field(o.label, x.node, o.help); get = x.get; break; }
      case "app": { const x = appSelect(v); node = field(o.label, x.node, o.help); get = x.get; break; }
      case "apps": {
        // A bookmarks list also edits the (hidden) groups option.
        const hasGroups = options.some((x) => x.key === "groups");
        const x = appList(v, hasGroups ? (values.groups ?? []) : undefined);
        node = field(o.label, x.node, o.help);
        if (x.extra) node = h("div.bookmark-options", node, ...x.extra);
        get = x.get;
        if (x.groups) getters.groups = x.groups;
        break;
      }
      case "timezone": { const x = timezone(v); node = field(o.label, x.node, o.help); get = x.get; break; }
      case "dateTimeEventList": { const x = eventList(o, v); node = x.node; get = x.get; break; }
      default:
        continue;
    }
    rows[o.key] = node;
    getters[o.key] = get;
  }

  // Options that only apply while a switch is on ("key") or a select has a value ("key=value",
  // "key!=value"), or several of these joined by "&". Hidden options keep their values.
  const holds = (cond) => cond.split("&").every(holdsOne);
  const holdsOne = (cond) => {
    const m = /^([^!=]+)(!=|=)(.*)$/.exec(cond);
    const el = deciders[m ? m[1] : cond];
    if (!el) return true;
    if (!m) return el.checked;
    return (el.value === m[3]) === (m[2] === "=");
  };
  const sync = () => {
    for (const o of options) if (o.when && rows[o.key]) rows[o.key].hidden = !holds(o.when);
  };
  Object.values(deciders).forEach((el) => el.addEventListener("change", sync));
  sync();

  return {
    node: h("div.options", Object.values(rows)),
    values: () => Object.fromEntries(Object.entries(getters).map(([k, g]) => [k, g()])),
  };
};
