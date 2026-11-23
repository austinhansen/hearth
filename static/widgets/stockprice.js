// The "stockPrice" widget: symbol, price, change and a sparkline (Yahoo Finance).
Hearth.widget("stockPrice", {
  render(ctx) {
    const { h } = Hearth;
    const { pending, note, sized } = Hearth.W;
    if (pending(ctx)) return;
    sized(ctx);
    const o = ctx.options;
    const d = ctx.data;
    const prices = d.priceHistory || [];
    if (!prices.length) return Hearth.W.put(ctx.el, note("No prices for this time range."));
    const round = (v) => Math.round(v * 100) / 100;
    const current = prices[prices.length - 1];
    const change = round(current - d.previousClose);
    const pct = d.previousClose === 0 ? null : round(100 * ((current - d.previousClose) / d.previousClose));
    const fmt = (v) => round(v).toLocaleString();
    const trend = change > 0 ? "up" : change < 0 ? "down" : "flat";
    const ranges = { "1d": "1 day", "5d": "5 days", "1mo": "1 month", "3mo": "3 months", "6mo": "6 months", ytd: "Year to date", "1y": "1 year", "2y": "2 years", "5y": "5 years", "10y": "10 years", max: "Max" };
    const changeLabel = `${change > 0 ? "+" : ""}${change.toLocaleString()}` + (pct === null ? "" : ` (${pct > 0 ? "+" : ""}${pct.toLocaleString()}%)`);
    const { w, h: rows } = ctx.item;
    const details = o.showDetails;
    const arrow = { up: "↗", down: "↘", flat: "→" }[trend];

    // A filled sparkline, scaled to the range of prices shown.
    const min = Math.min(...prices), max = Math.max(...prices);
    const span = max - min || 1;
    const pts = prices.map((p, i) => [prices.length === 1 ? 50 : (i / (prices.length - 1)) * 100, 36 - ((p - min) / span) * 32]);
    const line = pts.map(([x, y], i) => `${i ? "L" : "M"}${x.toFixed(2)},${y.toFixed(2)}`).join(" ");
    const svg = `<svg viewBox="0 0 100 40" preserveAspectRatio="none" aria-hidden="true"><path class="area" d="${line} L100,40 L0,40 Z"/><path class="line" d="${line}"/></svg>`;

    Hearth.W.put(ctx.el, h("div.stock.trend-" + trend,
      h("div.stock-top",
        h("b.stock-symbol", { title: d.symbol }, h("span.stock-arrow", arrow), d.symbol),
        details && (w >= 2 || rows >= 2) ? h("span.stock-change", { title: changeLabel }, changeLabel) : null),
      h("div.stock-mid",
        h("div.stock-price-col",
          details && w >= 2 && rows >= 2 ? h("span.stock-name", { title: d.shortName }, d.shortName) : null,
          h("span.stock-price", { title: fmt(current) }, fmt(current))),
        details && w >= 2 ? h("small.stock-range", ranges[o.timeRange] || o.timeRange) : null),
      h("div.stock-chart", { html: svg })));
  },
});
