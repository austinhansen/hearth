// The "customApi" widget: values from an integration's API, as a value, fields, list, table or JSON.
Hearth.widget("customApi", {
  render(ctx) {
    const { h } = Hearth;
    const { pending, needsIntegrations, note, sized } = Hearth.W;
    // Refresh at the chosen interval (the board's own timer is only a fallback).
    const secs = Math.min(3600, Math.max(1, Number(ctx.options.refreshInterval) || 30));
    const timer = setTimeout(() => ctx.refresh(), secs * 1000);
    ctx.onCleanup(() => clearTimeout(timer));
    if (needsIntegrations(ctx) || pending(ctx)) return;
    sized(ctx);
    const d = ctx.data;
    const o = ctx.options;
    const text = (v) => (v === null || v === undefined ? "—" : typeof v === "number" ? v.toLocaleString() : String(v));
    if (d.error) return Hearth.W.put(ctx.el, note(d.error, "error"));
    let body;
    switch (d.displayType) {
      case "fields":
        body = d.fields.length
          ? h("dl.capi-fields", d.fields.map((f) => [h("dt", { title: f.label }, f.label), h("dd", { title: text(f.value) }, text(f.value))]))
          : note("Nothing to show at that path.");
        break;
      case "list":
        body = d.rows.length
          ? h("ul.capi-list", d.rows.map((r) => h("li",
              h("b", { title: text(r[0]) }, text(r[0])),
              r.length > 1 ? h("small", r.slice(1).map((v, i) => `${d.columns[i + 1]}: ${text(v)}`).join(" · ")) : null)))
          : note("The list is empty.");
        break;
      case "table":
        body = d.rows.length
          ? h("div.capi-table-wrap", h("table.capi-table",
              h("thead", h("tr", d.columns.map((c) => h("th", c)))),
              h("tbody", d.rows.map((r) => h("tr", r.map((v) => h("td", { title: text(v) }, text(v))))))))
          : note("The list is empty.");
        break;
      case "json":
        body = h("pre.capi-json", d.raw);
        break;
      default:
        body = h("div.capi-single",
          h("b.capi-value", { title: text(d.value) }, text(d.value), o.unit ? h("small", " " + o.unit) : null),
          o.label ? h("span.capi-label", o.label) : null);
    }
    const more = d.total > (d.rows || []).length ? h("small.capi-more", `Showing ${d.rows.length} of ${d.total}.`) : null;
    Hearth.W.put(ctx.el, h("div.capi.capi-" + d.displayType, body, more));
  },
});
