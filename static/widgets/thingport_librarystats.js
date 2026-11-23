// The "thingport-libraryStats" widget: library totals, each opening its page in Thingport.
Hearth.ThingportUI = (() => {
  const { h, iconImg } = Hearth;
  const LOGO = "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons@master/svg/thingport-dark.svg";
  /** The optional title row: Thingport's logo and a dimmed title; hidden on tiny widgets. */
  const header = (ctx, title, right) => {
    const { w, h: hh } = ctx.item;
    if (!ctx.options.showTitle || (w <= 1 && hh <= 1)) return null;
    return h("div.tp-head", iconImg(LOGO, "Thingport", "tiny"), h("span", title), right || null);
  };
  /** Link attributes for the "open in a new tab" option. */
  const link = (ctx, href) => (ctx.options.openInNewTab ? { href, target: "_blank", rel: "noopener noreferrer" } : { href });
  /** The one result a single-integration widget shows, or a drawn note when there's none. */
  const first = (ctx) => {
    const r = (ctx.data || [])[0];
    if (!r) { Hearth.W.put(ctx.el, Hearth.W.note("No data.")); return null; }
    if (r.error) { Hearth.W.put(ctx.el, Hearth.W.note(r.error, "error")); return null; }
    return r;
  };
  const plural = (n, one, many) => `${Hearth.num(n)} ${n === 1 ? one : many}`;
  // A cube, drawn here since Hearth's icon set has none.
  const cube = () => h("span.i", { "aria-hidden": "true", html: '<svg viewBox="0 0 24 24"><path d="M12 3l8 4.5v9L12 21l-8-4.5v-9z"/><path d="M4 7.5l8 4.5 8-4.5M12 12v9"/></svg>' });
  return { header, link, first, plural, cube };
})();

Hearth.widget("thingport-libraryStats", {
  render(ctx) {
    const { h, icon, num } = Hearth;
    const { pending, needsIntegrations, note } = Hearth.W;
    const T = Hearth.ThingportUI;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const r = T.first(ctx);
    if (!r) return;
    const d = r.data;
    const o = ctx.options;
    const stats = [
      ["models", "showModels", "modelCount", "Models", T.cube()],
      ["collections", "showCollections", "collectionCount", "Collections", icon("board")],
      ["categories", "showCategories", "categoryCount", "Categories", icon("section")],
      ["authors", "showAuthors", "authorCount", "Authors", icon("users")],
    ].filter(([, opt]) => o[opt]);
    if (!stats.length) return Hearth.W.put(ctx.el, note("Turn on at least one total in the settings."));
    const { w, h: hh } = ctx.item;
    const cols = stats.length === 1 ? 1 : w >= 4 || (hh <= 1 && w >= 2) ? Math.min(stats.length, 4) : 2;
    Hearth.W.put(ctx.el, h("div.tp-stats",
      T.header(ctx, "Library"),
      h("div.tp-stats-grid", { style: { "--cols": cols } },
        stats.map(([key, , field, label, ic]) => h("a.tp-tile", T.link(ctx, d.links[key]), ic, h("b", num(d[field])), h("span", label))))));
  },
});
