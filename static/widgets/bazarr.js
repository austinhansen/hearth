// The "bazarr" widget: missing subtitles and health from one Bazarr. Ported from Homarr's
// widgets/src/bazarr (its compact layout: the four stats the options turn on).
Hearth.widget("bazarr", {
  render(ctx) {
    const { h, icon, num } = Hearth;
    const { pending, note, needsIntegrations } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const r = ctx.data;
    if (!r) return Hearth.W.put(ctx.el, note("No data yet."));
    if (r.error) return Hearth.W.put(ctx.el, note(r.error, "error"));
    const b = r.data || {};
    const o = ctx.options;
    const STATS = [
      { option: "showMissingEpisodes", key: "episodes", label: "Missing episodes", icon: "tv" },
      { option: "showMissingMovies", key: "movies", label: "Missing movies", icon: "film" },
      { option: "showProviderIssues", key: "providers", label: "Provider issues", icon: "plug", warn: true },
      { option: "showHealthIssues", key: "status", label: "Health issues", icon: "shield", warn: true },
    ];
    const shown = STATS.filter((s) => o[s.option]);
    if (!shown.length) return Hearth.W.put(ctx.el, h("div.bazarr.empty", note("—")));
    const tiles = shown.map((s) => {
      const v = b[s.key];
      const warning = s.warn && typeof v === "number" && v > 0;
      return h("div.bz-tile" + (warning ? ".warn" : ""),
        icon(s.icon),
        h("b", typeof v === "number" ? num(v) : v === undefined || v === null || String(v).trim() === "" ? "—" : String(v)),
        h("span", { title: s.label }, s.label));
    });
    // Columns by width, as Homarr's getGridCols; one row when the item is a single cell high.
    const { w, h: rows } = ctx.item;
    const short = rows <= 1;
    const cols = short ? shown.length : Math.min(shown.length, w >= 4 ? 4 : w >= 2 ? 2 : 1);
    Hearth.W.put(ctx.el, h("div.bazarr" + (short ? ".short" : ""), { style: `--bz-cols: ${cols}` }, tiles));
  },
});
