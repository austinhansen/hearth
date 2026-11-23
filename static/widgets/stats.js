// The "stats" widget: headline numbers from each chosen integration.
Hearth.widget("stats", {
  render(ctx) {
    const { h } = Hearth;
    const { pending, needsIntegrations, iconImg } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const o = ctx.options;
    const blocks = ctx.data.map((r) => {
      const d = ctx.integrationDefs[r.integration.kind] || {};
      const head = h("div.stats-head", o.showIcon ? iconImg(d.icon, r.integration.name, "tiny") : null, h("span", r.integration.name));
      if (r.error) return h("div.stats-block", head, h("p.widget-note.error", r.error));
      const cells = (r.data || []).map((s) => h("div.stat", h("b", { title: s.value }, s.value), h("span", s.label)));
      return h("div.stats-block", ctx.data.length > 1 || o.showIcon ? head : null, h("div.stats-cells", cells));
    });
    Hearth.W.put(ctx.el, h("div.stats.layout-" + o.layout, blocks));
  },
});
