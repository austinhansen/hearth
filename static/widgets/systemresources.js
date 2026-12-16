// The "systemResources" widget: CPU, memory, network and disks of each health-monitoring
// integration, or of the machine Hearth runs on when none is attached.
Hearth.widget("systemResources", {
  render(ctx) {
    const { h, bytes, speed, duration } = Hearth;
    const { pending, meter, icon, note, errors } = Hearth.W;
    if (pending(ctx)) return;
    const o = ctx.options;
    const show = new Set(o.visibleCharts || []);
    const label = o.labelDisplayMode;
    const layout = (v) => (["vertical", "horizontal", "grid"].includes(v) ? v : "vertical");
    const hot = (pct) => (pct >= 90 ? "hot" : "");
    const head = (ic, name) => label === "hidden" ? null
      : h("span.res-label", label !== "text" ? icon(ic) : null, label !== "icon" ? name : null);
    const row = (ic, name, value, pct, title) => h("div.res-row", { title },
      head(ic, name), h("span.res-value", value), pct === null ? null : meter(pct, hot(pct)));
    const group = (ic, name, children) => h("div.res-group", head(ic, name),
      h(`div.res-sub.res-${layout(o.subresourceLayout)}`, children));

    // Homarr's diskDisplayMode: percentage, free, absolute (used / total) or combined.
    const diskValue = (d) => {
      const pct = d.total ? (d.used / d.total) * 100 : 0;
      const free = Math.max(0, d.total - d.used);
      if (o.diskDisplayMode === "free") return `${bytes(free)} free`;
      if (o.diskDisplayMode === "absolute") return `${bytes(d.used)} / ${bytes(d.total)}`;
      if (o.diskDisplayMode === "combined") return `${Math.round(pct)}% · ${bytes(d.used)} / ${bytes(d.total)}`;
      return `${Math.round(pct)}%`;
    };

    const panel = (r) => {
      const d = r.data;
      const rows = [];
      const cores = d.cpuCores || [];
      // As upstream: asking for cores where none are reported falls back to the overall CPU.
      // Readings an integration didn't send are null: shown as a dash, with no meter.
      if (show.has("cpu") || (show.has("cpuCores") && !cores.length)) {
        const cpu = d.cpu === null || d.cpu === undefined ? null : d.cpu;
        rows.push(row("cpu", "CPU", `${cpu === null ? "–" : `${Math.round(cpu)}%`}${d.cpuTemp ? ` · ${Math.round(d.cpuTemp)}°` : ""}`, cpu, d.cpuName));
      }
      if (show.has("cpuCores") && cores.length) {
        rows.push(group("cpu", "CPU cores", cores.map((c, i) =>
          h("div.res-core", { title: `Core ${i + 1}: ${Math.round(c)}%` }, h("small", `${i + 1}`), meter(c, hot(c))))));
      }
      if (show.has("memory")) {
        rows.push(d.memTotal ? row("server", "Memory", `${bytes(d.memUsed)} / ${bytes(d.memTotal)}`, (d.memUsed / d.memTotal) * 100)
          : row("server", "Memory", "–", null));
      }
      if (show.has("gpu") && d.gpu && d.gpu.length) {
        const avg = d.gpu.reduce((a, g) => a + g.processorUtilization, 0) / d.gpu.length;
        rows.push(row("stats", "GPU", `${Math.round(avg)}%`, avg));
      }
      if (show.has("swap") && d.swapTotal) rows.push(row("disk", "Swap", `${bytes(d.swapUsed)} / ${bytes(d.swapTotal)}`, (d.swapUsed / d.swapTotal) * 100));
      if (show.has("network") && d.network) rows.push(row("globe", "Network", h("span", icon("arrowDown"), speed(d.network.down), " ", icon("arrowUp"), speed(d.network.up)), null));
      if (show.has("disk") && d.disks && d.disks.length) {
        rows.push(group("disk", "Disks", d.disks.map((k) => {
          const pct = k.total ? (k.used / k.total) * 100 : 0;
          return h("div.res-row", { title: k.name }, h("span.res-label", h("span.res-name", k.name)), h("span.res-value", diskValue(k)), meter(pct, hot(pct)));
        })));
      }
      if (show.has("load") && d.load) rows.push(row("stats", "Load", d.load.map((l) => (l === null ? "–" : Number(l).toFixed(2))).join("  "), null));
      const name = r.integration ? r.integration.name : d.host;
      const foot = [name, d.uptime ? `up ${duration(d.uptime * 1000)}` : null].filter(Boolean).join(", ");
      return h("section.res-panel",
        h(`div.res-list.res-${layout(o.resourceLayout)}${o.hasShadow === false ? "" : ".res-shadow"}`, rows),
        foot ? h("small.res-foot", foot) : null);
    };

    const results = ctx.data || [];
    const ok = results.filter((r) => r.data);
    Hearth.W.put(ctx.el, h("div.resources",
      ok.length ? ok.map(panel) : note("No resource information yet."), errors(results)));
  },
});
