// The "systemDisks" widget: how full each disk is, per health-monitoring integration or on
// the machine Hearth runs on.
Hearth.widget("systemDisks", {
  render(ctx) {
    const { h, bytes } = Hearth;
    const { pending, meter, note, errors } = Hearth.W;
    if (pending(ctx)) return;
    const o = ctx.options;
    const clamp = (p) => Math.min(100, Math.max(0, Number(p) || 0));
    // Homarr's getDisplayText: percentage, absolute (used / total) or free.
    const value = (d) => {
      if (o.displayMode === "absolute") return `${bytes(d.used)} / ${bytes(d.total)}`;
      if (o.displayMode === "free") return `${Math.round(100 - clamp(d.percentage))}% free`;
      return `${Math.round(d.percentage)}%`;
    };
    const temp = (d) => o.showTemperatureIfAvailable !== false && d.temperature !== null && d.temperature !== undefined
      ? h("small.disk-temp", `${Math.round(d.temperature)}°C`) : null;
    const disk = (d) => {
      const pct = clamp(d.percentage);
      return h("div.res-row", { title: d.title || d.name },
        h("span.res-label", h("span.disk-name", d.name)),
        h("span.res-value", temp(d), value(d)),
        o.showBackgroundBar === false ? null : meter(pct, pct >= 90 ? "hot" : ""));
    };

    const results = ctx.data || [];
    const ok = results.filter((r) => r.data);
    const local = results.length === 1 && !results[0].integration;
    const total = ok.reduce((n, r) => n + r.data.length, 0);
    if (!total && !results.some((r) => r.error)) {
      return Hearth.W.put(ctx.el, note(local ? "No disks found. In Docker, mount the drives you want to see." : "No disks reported."));
    }
    Hearth.W.put(ctx.el, h("div.disks",
      ok.map((r) => [ok.length > 1 && r.integration ? h("h4.disk-group", r.integration.name) : null, r.data.map(disk)]),
      errors(results)));
  },
});
