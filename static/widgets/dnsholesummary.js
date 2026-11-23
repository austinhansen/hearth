// The "dnsHoleSummary" widget: queries and blocking from each DNS blocker.
Hearth.widget("dnsHoleSummary", {
  render(ctx) {
    const { h, num, icon } = Hearth;
    const { pending, errors, needsIntegrations } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const results = (ctx.data || []).filter((r) => r.data);
    const sum = (k) => results.reduce((s, r) => s + r.data[k], 0);
    const queries = sum("dnsQueriesToday");
    const blocked = sum("adsBlockedToday");
    const tiles = [
      ["shield", "Blocked today", num(blocked), "red"],
      ["stats", "Blocked share", queries ? `${((blocked / queries) * 100).toFixed(1)}%` : "–", "amber"],
      ["globe", "Queries today", num(queries), "blue"],
      ["bookmark", "Domains on blocklists", num(Math.max(...results.map((r) => r.data.domainsBeingBlocked), 0)), "green"],
    ];
    const colors = ctx.options.usePiHoleColors;
    Hearth.W.put(ctx.el, h("div.dns-summary.layout-" + ctx.options.layout, tiles.map(([ic, label, value, c]) =>
      h("div.dns-tile" + (colors ? `.c-${c}` : ""), icon(ic), h("b", value), h("span", label)))), errors(ctx.data));
  },
});
