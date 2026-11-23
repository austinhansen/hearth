// The "thingport-models" widget: recent, most viewed and most printed models, in tabs.
(() => {
  const tabs = new Map(); // item id -> chosen tab, kept across refreshes
  const LISTS = [["recentlyAdded", "Recent", "clock"], ["topViewed", "Top viewed", "eye"], ["topPrinted", "Top printed", "download"]];
  const EMPTY = { recentlyAdded: "No models in your library yet.", topViewed: "No viewed models yet.", topPrinted: "No printed models yet." };

  Hearth.widget("thingport-models", {
    render(ctx) {
      const { h, icon, ago } = Hearth;
      const { pending, needsIntegrations, note } = Hearth.W;
      const T = Hearth.ThingportUI;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      const r = T.first(ctx);
      if (!r) return;
      const o = ctx.options;
      const active = tabs.get(ctx.item.id) || o.defaultTab || "recentlyAdded";
      const narrow = ctx.item.w <= 2;
      const choose = (list) => { tabs.set(ctx.item.id, list); Hearth.widgets["thingport-models"].render(ctx); };
      const bar = h("div.tp-tabs", { role: "tablist" }, LISTS.map(([list, label, ic]) =>
        h("button.tp-tab" + (list === active ? ".on" : ""), { type: "button", role: "tab", title: label, "aria-selected": String(list === active), onclick: () => choose(list) },
          icon(ic), narrow ? null : label)));
      const models = (r.data && r.data[active]) || [];
      const detail = (m) => ({
        recentlyAdded: ago(m.createdAt),
        topViewed: T.plural(m.viewCount, "view", "views"),
        topPrinted: T.plural(m.printCount, "print", "prints"),
      })[active];
      const rows = models.map((m) => h("a.tp-row", T.link(ctx, m.href),
        o.showThumbnails ? (m.thumbnailUrl ? h("img.tp-thumb", { src: m.thumbnailUrl, alt: "", loading: "lazy" }) : h("span.tp-thumb", T.cube())) : null,
        h("span.tp-row-text", h("b", { title: m.name }, m.name), h("small", detail(m)))));
      Hearth.W.put(ctx.el, h("div.tp-models", T.header(ctx, "Models"), bar,
        rows.length ? h("div.tp-list", rows) : note(EMPTY[active])));
    },
  });
})();
