// The "beszelSystemGrid" widget: a card per Beszel system; a card opens its charts.
Hearth.widget("beszelSystemGrid", {
  render(ctx) {
    const { h, icon, speed } = Hearth;
    const { pending, needsIntegrations, errors, note, put } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const B = Hearth.beszel;
    const o = ctx.options;
    const { systems, results } = ctx.data;
    if (!systems.length) { put(ctx.el, note("No systems found."), errors(results)); return; }
    const row = (ic, label, value, bar) => h("div.bz-metric", icon(ic), h("span.bz-label", label), h("span.bz-value", value), bar);
    // Homarr's metric order; some only apply when the system reports them.
    const metrics = [
      ["showCpu", () => true, (s) => row("cpu", "CPU", B.pct(s.cpu), B.meter(s.cpu))],
      ["showMemory", () => true, (s) => row("server", "Memory", B.pct(s.memory), B.meter(s.memory))],
      ["showDisk", () => true, (s) => h("div.bz-metric", icon("disk"), h("span.bz-label", "Disk"), B.disk(s))],
      // Whether Beszel reported a GPU, so one idle at 0% still shows (worked out by the server).
      ["showGpu", (s) => s.gpuApplicable,(s) => row("tv", "GPU", B.pct(s.gpu), B.meter(s.gpu))],
      ["showLoadAvg", (s) => s.loadAvg !== null, (s) => row("stats", "Load avg", B.loadAvg(s.loadAvg))],
      ["showNet", () => true, (s) => row("globe", "Net", speed(s.netBytes))],
      ["showTemp", (s) => s.temp !== null, (s) => row("sun", "Temp", B.temp(s.temp, o.fahrenheit))],
      ["showBattery", (s) => s.battery !== null, (s) => row("plug", "Bat", `${s.battery[0]}%${s.battery[1] ? " (charging)" : ""}`)],
      ["showServices", () => true, (s) => row("server", "Services", String(s.services))],
      ["showUptime", () => true, (s) => row("clock", "Uptime", B.uptime(s.uptime))],
      ["showAgent", () => true, (s) => row("plug", "Agent", s.agentVersion)],
    ];
    const cards = systems.map((s) => {
      const rows = metrics.filter(([key, applies]) => o[key] && applies(s)).map(([, , draw]) => draw(s));
      return h("button.bz-card.no-drag", { type: "button", title: `${s.name} · ${s.hostname}`, disabled: ctx.editing || !ctx.item.id, onclick: () => B.openSystem(ctx, s) },
        h("header", B.dot(s.status), h("b", s.name)), h("div.bz-rows", rows));
    });
    put(ctx.el, h("div.beszel.bz-grid", cards), errors(results));
  },
});
