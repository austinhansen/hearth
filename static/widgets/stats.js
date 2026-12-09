// The "stats" widget: headline numbers from the chosen integrations. Like Homarr's
// (packages/widgets/src/stats), people pick metrics one by one (`entries`); with none picked
// it shows every metric of every attached integration.
"use strict";

Hearth.Stats = (() => {
  /** Homarr's formatStatsValue (stats/format.ts): a raw value, by its unit. */
  function format(value, unit, compact) {
    if (value === null || value === undefined) return "—";
    if (typeof value !== "number") return String(value);
    if (!Number.isFinite(value)) return "—";
    const opts = { maximumFractionDigits: 2 };
    if (compact) opts.notation = "compact";
    const nf = (n) => new Intl.NumberFormat(undefined, opts).format(n);
    if (unit === "bytes" || unit === "bytesPerSecond") {
      const units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
      let scaled = value;
      let i = 0;
      while (Math.abs(scaled) >= 1024 && i < units.length - 1) { scaled /= 1024; i++; }
      return `${nf(scaled)} ${units[i]}${unit === "bytesPerSecond" ? "/s" : ""}`;
    }
    const suffix = { percent: "%", seconds: " s", milliseconds: " ms", grams: " g", celsius: " °C", watts: " W", kilowattHours: " kWh" }[unit];
    return nf(value) + (suffix || "");
  }

  /** A stat as text: its raw value by unit when it has one, else the adapter's own text. */
  const text = (s, compact) => (s.raw !== undefined && s.unit !== "text" ? format(s.raw, s.unit, compact) : s.value);

  /** Entries as saved, or [] when they're missing or malformed. */
  const entries = (o) => (Array.isArray(o.entries) ? o.entries.filter((e) => e && e.id && e.integrationId && e.metric) : []);

  return { format, text, entries };
})();

Hearth.widget("stats", {
  render(ctx) {
    const { h } = Hearth;
    const { pending, needsIntegrations, iconImg } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const o = ctx.options;
    // Homarr's table and rows switches; boards from before them kept a layout select.
    const table = o.table || (!o.rows && o.layout === "table");
    const rows = !table && (o.rows || o.layout === "rows");
    const cls = `div.stats.layout-${table ? "table" : rows ? "rows" : "tiles"}.spacing-${o.spacing || "xs"}${o.plain ? ".plain" : ""}`;
    const iconOf = (integration) => {
      const d = ctx.integrationDefs[integration.kind] || {};
      return iconImg(d.icon, integration.name, "tiny");
    };
    const cell = (value, label, integration, title) => h("div.stat", { title: title || value },
      o.showIcon && integration ? iconOf(integration) : null, h("b", value), h("span", label));

    const chosen = Hearth.Stats.entries(o).filter((e) => !e.hidden);
    if (!chosen.length) {
      // Nothing picked: every metric of every integration, grouped by integration.
      const blocks = ctx.data.map((r) => {
        const head = h("div.stats-head", o.showIcon ? iconOf(r.integration) : null, h("span", r.integration.name));
        if (r.error) return h("div.stats-block", head, h("p.widget-note.error", r.error));
        const cells = (r.data || []).map((s) => cell(Hearth.Stats.text(s, false), s.label));
        return h("div.stats-block", ctx.data.length > 1 || o.showIcon ? head : null, h("div.stats-cells", cells));
      });
      return Hearth.W.put(ctx.el, h(cls, blocks));
    }

    const byId = Object.fromEntries(ctx.data.map((r) => [r.integration.id, r]));
    const cells = chosen.map((e) => {
      const r = byId[e.integrationId];
      const s = r && (r.data || []).find((x) => x.key === e.metric);
      const label = e.label || (s ? s.label : e.metric);
      if (!r) return cell("Unavailable", label, null, "That integration isn't attached to this widget any more.");
      if (r.error) return cell("—", label, r.integration, r.error);
      if (!s) return cell("Unavailable", label, r.integration, `${r.integration.name} doesn't offer this metric.`);
      return cell(Hearth.Stats.text(s, e.compact), label, r.integration, `${r.integration.name}: ${s.label}`);
    });
    Hearth.W.put(ctx.el, h(cls, h("div.stats-cells", cells)));
  },
});

/** The settings editor for `entries`: pick metrics from the chosen integrations, then name,
 *  hide, compact and reorder them. The catalogue is the widget's own data, previewed. */
Hearth.jsonEditors = Hearth.jsonEditors || {};
Hearth.jsonEditors.statsEntries = (o, value, ctx) => {
  const { h, icon, api } = Hearth;
  const list = Array.isArray(value) ? value.map((e) => ({ label: "", hidden: false, compact: false, ...e })) : [];
  const names = Object.fromEntries((ctx.integrations || []).map((i) => [i.id, i]));
  let catalog = {};
  const metricLabel = (e) => ((catalog[e.integrationId] || []).find((m) => m.key === e.metric) || {}).label || e.metric;
  const newId = () => (crypto.randomUUID ? crypto.randomUUID() : Math.random().toString(36).slice(2));

  const rows = h("ul.sortable.stats-entries");
  const draw = () => {
    rows.replaceChildren(...list.map((e, i) => {
      const integration = names[e.integrationId];
      const label = h("input", { value: e.label, maxLength: 128, placeholder: metricLabel(e), "aria-label": "Label" });
      label.addEventListener("input", () => (e.label = label.value));
      const toggle = (key, title) => {
        const cb = h("input", { type: "checkbox", checked: !!e[key] });
        cb.addEventListener("change", () => (e[key] = cb.checked));
        return h("label.check.small", cb, h("span", title));
      };
      const move = (d) => { [list[i + d], list[i]] = [list[i], list[i + d]]; draw(); };
      return h("li",
        h("div.stats-entry",
          h("small", `${integration ? integration.name : "Unknown integration"} · ${metricLabel(e)}`),
          label,
          h("div.inline", toggle("hidden", "Hidden"), toggle("compact", "Compact"))),
        h("button.icon-button.small", { type: "button", title: "Move up", disabled: i === 0, onclick: () => move(-1) }, icon("arrowUp")),
        h("button.icon-button.small", { type: "button", title: "Move down", disabled: i === list.length - 1, onclick: () => move(1) }, icon("arrowDown")),
        h("button.icon-button.small", { type: "button", title: "Remove", onclick: () => { list.splice(i, 1); draw(); } }, icon("x")));
    }));
  };

  const pick = h("select", h("option", { value: "" }, "Add a metric…"));
  const status = h("small.hint");
  async function load() {
    const ids = ctx.chosenIntegrations ? ctx.chosenIntegrations() : [];
    if (!ids.length || !ctx.boardId) { status.textContent = "Choose an integration above to pick its metrics."; return; }
    status.textContent = "Loading metrics…";
    try {
      const { data } = await api("POST", `/api/boards/${ctx.boardId}/preview`, { kind: ctx.kind || "stats", options: { entries: [] }, integrationIds: ids });
      catalog = {};
      const groups = (data || []).map((r) => {
        catalog[r.integration.id] = r.data || [];
        return h("optgroup", { label: r.integration.name + (r.error ? " (unavailable)" : "") },
          ...(r.data || []).map((s) => h("option", { value: `${r.integration.id}\n${s.key}` }, s.label)));
      });
      pick.replaceChildren(h("option", { value: "" }, "Add a metric…"), ...groups);
      status.textContent = "";
      draw();
    } catch (err) { status.textContent = err.message; }
  }
  pick.addEventListener("change", () => {
    if (!pick.value) return;
    const [integrationId, metric] = pick.value.split("\n");
    if (list.length >= 100) { Hearth.toast("A stats widget shows at most 100 metrics."); }
    else list.push({ id: newId(), integrationId, metric, label: "", hidden: false, compact: false });
    pick.value = "";
    draw();
  });
  const reload = h("button.button.small", { type: "button", onclick: load }, icon("refresh"), "Reload");
  draw();
  load();
  return { node: h("div.stats-entries-editor", rows, h("div.inline", pick, reload), status), get: () => list };
};
