// The "systemResources" widget: CPU, memory and network of the machine Hearth runs on.
Hearth.widget("systemResources", {
  render(ctx) {
    const { h, bytes, speed, duration } = Hearth;
    const { pending, meter, icon } = Hearth.W;
    if (pending(ctx)) return;
    const r = ctx.data;
    const show = new Set(ctx.options.visibleCharts || []);
    const label = ctx.options.labelDisplayMode;
    const row = (ic, name, value, pct, title) => h("div.res-row", { title },
      label === "hidden" ? null : h("span.res-label", label !== "text" ? icon(ic) : null, label !== "icon" ? name : null),
      h("span.res-value", value), pct === null ? null : meter(pct, pct >= 90 ? "hot" : ""));
    const rows = [];
    if (show.has("cpu")) rows.push(row("cpu", "CPU", `${Math.round(r.cpu)}%${r.cpuTemp ? ` · ${Math.round(r.cpuTemp)}°` : ""}`, r.cpu, r.cpuName));
    if (show.has("memory")) rows.push(row("server", "Memory", `${bytes(r.memUsed)} / ${bytes(r.memTotal)}`, (r.memUsed / r.memTotal) * 100));
    if (show.has("swap") && r.swapTotal) rows.push(row("disk", "Swap", `${bytes(r.swapUsed)} / ${bytes(r.swapTotal)}`, (r.swapUsed / r.swapTotal) * 100));
    if (show.has("network")) rows.push(row("globe", "Network", h("span", icon("arrowDown"), speed(r.netDown), " ", icon("arrowUp"), speed(r.netUp)), null));
    if (show.has("load")) rows.push(row("stats", "Load", r.load.map((l) => l.toFixed(2)).join("  "), null));
    Hearth.W.put(ctx.el, h("div.resources", rows, h("small.res-foot", `${r.host}, up ${duration(r.uptime * 1000)}`)));
  },
});
