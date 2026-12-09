// The "metricGraph" widget: up to four values from your integrations over time, as cards
// with a line each or one combined chart. Ported from Homarr's metric-graph widget.
"use strict";

(() => {
  const { h } = Hearth;
  const SVG = "http://www.w3.org/2000/svg";
  const s = (tag, attrs = {}) => {
    const el = document.createElementNS(SVG, tag);
    for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
    return el;
  };
  // Homarr's eight colours.
  const COLORS = { blue: "#4dabf7", red: "#ff6b6b", yellow: "#ffd43b", green: "#69db7c", violet: "#9775fa", orange: "#ffa94d", cyan: "#3bc9db", pink: "#f783ac" };
  const fmt = (v, unit) => (Hearth.Stats ? Hearth.Stats.format(v, unit || "count", false) : String(v ?? "—"));

  /** An SVG line chart of several series sharing one time axis. */
  function lines(series, height) {
    const W = 320, H = height;
    const values = series.flatMap((x) => x.points.map((p) => p.value).filter((v) => v !== null && v !== undefined));
    if (!values.length) return h("p.widget-note", "Collecting values…");
    let min = Math.min(...values), max = Math.max(...values);
    if (min === max) { min -= 1; max += 1; }
    const pad = (max - min) * 0.08;
    min -= pad; max += pad;
    const svg = s("svg", { viewBox: `0 0 ${W} ${H}`, preserveAspectRatio: "none", class: "mg-svg" });
    for (const x of series) {
      const n = x.points.length;
      let d = "";
      let pen = false;
      x.points.forEach((p, i) => {
        if (p.value === null || p.value === undefined) { pen = false; return; }
        const px = n <= 1 ? W / 2 : (i / (n - 1)) * W;
        const py = H - ((p.value - min) / (max - min)) * H;
        d += `${pen ? "L" : "M"}${px.toFixed(1)},${py.toFixed(1)}`;
        pen = true;
      });
      if (d) svg.append(s("path", { d, fill: "none", stroke: COLORS[x.color] || COLORS.blue, "stroke-width": 2, "vector-effect": "non-scaling-stroke", "stroke-linejoin": "round" }));
    }
    return svg;
  }

  Hearth.widget("metricGraph", {
    render(ctx) {
      const { pending, needsIntegrations, iconImg, note } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      const o = ctx.options;
      const series = (ctx.data && ctx.data.series) || [];
      if (!series.length) return Hearth.W.put(ctx.el, note(ctx.canModify ? "Choose values to graph in this item's settings." : "No values chosen yet."));
      const integrations = Object.fromEntries((ctx.integrations || []).map((i) => [i.id, i]));
      const mode = o.labelDisplayMode || "textWithIcon";
      const label = (x) => {
        const i = integrations[x.integrationId];
        const d = i ? ctx.integrationDefs[i.kind] || {} : {};
        const name = x.label || x.name || "";
        if (mode === "hidden") return null;
        return h("span.mg-label",
          mode !== "text" && i ? iconImg(d.icon, i.name, "tiny") : null,
          mode !== "icon" ? h("span", name) : null);
      };
      const value = (x) => h("b.mg-value", { style: { color: COLORS[x.color] } }, x.error && x.current === null ? "—" : fmt(x.current, x.unit));
      const cls = `div.metric-graph${o.hasShadow ? ".shadow" : ""}`;
      if (o.layout === "combined") {
        const legend = h("div.mg-legend", series.map((x) => h("span.mg-key", { title: x.error || "" }, h("i", { style: { background: COLORS[x.color] } }), label(x), value(x))));
        return Hearth.W.put(ctx.el, h(cls + ".combined", h("div.mg-card", legend, h("div.mg-chart", lines(series, 100)))));
      }
      const cards = series.map((x) => h("div.mg-card", { title: x.error || "" },
        h("div.mg-head", label(x), value(x)), h("div.mg-chart", lines([x], 60))));
      Hearth.W.put(ctx.el, h(`${cls}.cards.${o.cardLayout || "vertical"}`, cards));
    },
  });

  /** The settings editor for `entries`: up to four stats metrics or smart home entities. */
  Hearth.jsonEditors = Hearth.jsonEditors || {};
  Hearth.jsonEditors.metricGraphEntries = (o, value, ctx) => {
    const { icon, api } = Hearth;
    const list = Array.isArray(value) ? value.map((e) => ({ label: "", color: "blue", ...e })) : [];
    const all = Object.fromEntries((ctx.integrations || []).map((i) => [i.id, i]));
    let catalog = {};
    const newId = () => (crypto.randomUUID ? crypto.randomUUID() : Math.random().toString(36).slice(2));
    const chosen = () => (ctx.chosenIntegrations ? ctx.chosenIntegrations() : []);
    const select = (choices, selected, onChange) => {
      const el = h("select", ...choices.map(([v, l]) => h("option", { value: v, selected: v === selected }, l)));
      el.addEventListener("change", () => onChange(el.value));
      return el;
    };

    const rows = h("ul.sortable.mg-entries");
    const draw = () => {
      rows.replaceChildren(...list.map((e, i) => {
        const ids = [...new Set([...chosen(), e.integrationId].filter(Boolean))];
        const integration = select(ids.map((id) => [id, all[id] ? all[id].name : "Unknown integration"]), e.integrationId, (v) => { e.integrationId = v; draw(); });
        const source = select([["stats", "Stats metric"], ["smartHome", "Smart home entity"]], e.source, (v) => { e.source = v; draw(); });
        let what;
        if (e.source === "smartHome") {
          what = h("input", { value: e.entityId || "", placeholder: "sensor.living_room_temperature" });
          what.addEventListener("input", () => (e.entityId = what.value.trim()));
        } else {
          const metrics = (catalog[e.integrationId] || []).map((m) => [m.key, m.label]);
          if (e.metric && !metrics.some(([k]) => k === e.metric)) metrics.unshift([e.metric, e.metric]);
          what = select([["", "Choose a metric"], ...metrics], e.metric || "", (v) => (e.metric = v));
        }
        const name = h("input", { value: e.label, maxLength: 128, placeholder: "Label (optional)" });
        name.addEventListener("input", () => (e.label = name.value));
        const color = select(Object.keys(COLORS).map((c) => [c, c[0].toUpperCase() + c.slice(1)]), e.color, (v) => (e.color = v));
        return h("li", h("div.mg-entry", h("div.inline", source, integration), what, h("div.inline", name, color)),
          h("button.icon-button.small", { type: "button", title: "Remove", onclick: () => { list.splice(i, 1); draw(); } }, icon("x")));
      }));
      add.disabled = list.length >= 4;
    };
    const add = h("button.button.small", { type: "button", onclick: () => {
      const first = chosen()[0];
      if (!first) return Hearth.toast("Choose an integration above first.");
      list.push({ id: newId(), integrationId: first, label: "", color: Object.keys(COLORS)[list.length % 8], source: "stats", metric: "" });
      draw();
    } }, icon("plus"), "Add a value");
    const status = h("small.hint");
    async function load() {
      const ids = chosen();
      if (!ids.length || !ctx.boardId) { draw(); return; }
      status.textContent = "Loading metrics…";
      try {
        const { data } = await api("POST", `/api/boards/${ctx.boardId}/preview`, { kind: "stats", options: { entries: [] }, integrationIds: ids });
        catalog = Object.fromEntries((data || []).map((r) => [r.integration.id, (r.data || []).filter((m) => m.unit !== "text")]));
        status.textContent = "";
      } catch (err) { status.textContent = err.message; }
      draw();
    }
    const reload = h("button.button.small", { type: "button", onclick: load }, icon("refresh"), "Reload metrics");
    draw();
    load();
    return {
      node: h("div.mg-entries-editor", rows, h("div.inline", add, reload), status),
      get: () => {
        for (const e of list) {
          if (e.source === "stats" && !e.metric) throw new Error("Choose a metric for each value.");
          if (e.source === "smartHome") { delete e.metric; if (!/\./.test(e.entityId || "")) throw new Error("Enter an entity ID such as sensor.kitchen."); }
          else delete e.entityId;
        }
        return list;
      },
    };
  };
})();
