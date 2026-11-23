// The "beszelAlerts" widget: alert rules (triggered first) and recent alert history.
Hearth.widget("beszelAlerts", {
  render(ctx) {
    const { h, icon, ago, bytes } = Hearth;
    const { pending, needsIntegrations, errors, note, put } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const o = ctx.options;
    const results = ctx.data || [];
    const several = results.length > 1;
    const sysName = (r, id) => (r.data && r.data.systemNameMap[id]) || id;
    const ICONS = { CPU: "cpu", Memory: "server", Disk: "disk", Bandwidth: "globe", Temperature: "sun", Status: "server", GPU: "tv", Battery: "plug" };
    const SUFFIX = { CPU: "%", Memory: "%", Disk: "%", GPU: "%", Battery: "%", Temperature: "°" };
    const iconFor = (name) => icon(ICONS[name] || (name.startsWith("LoadAvg") || name === "Load Average" ? "stats" : "server"));
    const describe = (a) => {
      if (a.name === "Status") return `Down for ${a.min} min`;
      const v = a.name === "Bandwidth" ? `${bytes(a.value * 1024 * 1024)}/s` : `${a.value}${SUFFIX[a.name] || ""}`;
      return `Exceeds ${v} over ${a.min} min`;
    };
    const alerts = results.flatMap((r) => (r.data ? r.data.alerts.map((a) => ({ ...a, r })) : []));
    const row = (a) => h("li.bz-alert" + (a.triggered ? ".triggered" : ""), iconFor(a.name),
      h("span", h("b", sysName(a.r, a.system), several ? ` · ${a.r.integration.name}` : "", h("small", ` · ${a.name}`)), h("small", describe(a))));
    const triggered = alerts.filter((a) => a.triggered);
    const ok = alerts.filter((a) => !a.triggered);
    const history = o.showHistory
      ? results.flatMap((r) => (r.data ? r.data.history.map((e) => ({ ...e, r })) : []))
        .sort((a, b) => new Date(String(b.created).replace(" ", "T")) - new Date(String(a.created).replace(" ", "T")))
        .slice(0, o.maxHistoryItems)
      : [];
    const section = (cls, ic, label, items) => (items.length ? h("section.bz-section." + cls, h("h4", icon(ic), label), h("ul", items)) : null);
    put(ctx.el, h("div.beszel.bz-alerts",
      alerts.length ? null : note("No alerts configured."),
      section("hot", "bell", `Triggered (${triggered.length})`, triggered.map(row)),
      section("ok", "check", `OK (${ok.length})`, ok.map(row)),
      section("history", "clock", "History", history.map((e) => {
        const resolved = !!e.resolved;
        return h("li.bz-history" + (resolved ? ".resolved" : ""), iconFor(e.name),
          h("span", h("b", e.name), h("small", sysName(e.r, e.system) + (several ? ` · ${e.r.integration.name}` : ""))),
          h("span.bz-when", h("em", resolved ? "Resolved" : "Triggered"), h("small", ago(String(e.created).replace(" ", "T")))));
      }))), errors(results));
  },
});
