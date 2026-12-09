// Hearth: builds a widget's settings form from its option definitions (see src/widgets/mod.rs).
"use strict";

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

  function appList(value) {
    const ids = Array.isArray(value) ? [...value] : [];
    const list = h("ul.sortable");
    const draw = () => {
      list.replaceChildren(...ids.map((id, i) => {
        const a = (ctx.apps || []).find((x) => x.id === id);
        return h("li", iconImg(a && a.iconUrl, a ? a.name : "?", "small"), h("span", a ? a.name : "(deleted app)"),
          h("button.icon-button.small", { type: "button", title: "Move up", disabled: i === 0, onclick: () => { [ids[i - 1], ids[i]] = [ids[i], ids[i - 1]]; draw(); } }, icon("arrowUp")),
          h("button.icon-button.small", { type: "button", title: "Move down", disabled: i === ids.length - 1, onclick: () => { [ids[i + 1], ids[i]] = [ids[i], ids[i + 1]]; draw(); } }, icon("arrowDown")),
          h("button.icon-button.small", { type: "button", title: "Remove", onclick: () => { ids.splice(i, 1); draw(); } }, icon("x")));
      }));
    };
    const picker = appSelect(null, (id) => { if (id && !ids.includes(id)) { ids.push(id); draw(); } picker.refill(null); });
    draw();
    return { node: h("div.app-list", list, picker.node), get: () => ids };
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
      case "apps": { const x = appList(v); node = field(o.label, x.node, o.help); get = x.get; break; }
      case "timezone": { const x = timezone(v); node = field(o.label, x.node, o.help); get = x.get; break; }
      case "dateTime": {
        const local = v ? new Date(v) : null;
        const pad = (n) => String(n).padStart(2, "0");
        const str = local && !isNaN(local) ? `${local.getFullYear()}-${pad(local.getMonth() + 1)}-${pad(local.getDate())}T${pad(local.getHours())}:${pad(local.getMinutes())}` : "";
        const i = h("input", { type: "datetime-local", value: str });
        node = field(o.label, i, o.help);
        get = () => (i.value ? new Date(i.value).toISOString() : null);
        break;
      }
      default:
        continue;
    }
    rows[o.key] = node;
    getters[o.key] = get;
  }

  // Options that only apply while a switch is on ("key") or a select has a value ("key=value",
  // "key!=value"). Hidden options keep their values.
  const holds = (cond) => {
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
