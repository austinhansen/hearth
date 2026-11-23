// The "traefik" widget: routers, services and middlewares per protocol, entry points and health,
// summed over Traefik instances. Ported from Homarr's traefik widget; roomy sizes add the
// per-resource list of its advanced view.
Hearth.widget("traefik", {
  render(ctx) {
    const { h, icon, num } = Hearth;
    const { pending, errors, needsIntegrations, note, sized, put } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    sized(ctx);
    const o = ctx.options;
    const results = ctx.data || [];
    const ok = results.filter((r) => r.data);
    if (!ok.length) return put(ctx.el, note("Can't get data from Traefik."), errors(results));

    const empty = () => ({ total: 0, enabled: 0, warnings: 0, errors: 0 });
    const add = (a, b) => ({ total: a.total + b.total, enabled: a.enabled + b.enabled, warnings: a.warnings + b.warnings, errors: a.errors + b.errors });
    const combined = { entryPoints: [], failed: 0, http: { routers: empty(), services: empty(), middlewares: empty() },
      tcp: { routers: empty(), services: empty(), middlewares: empty() }, udp: { routers: empty(), services: empty() } };
    for (const { data: d } of ok) {
      combined.entryPoints.push(...d.entryPoints);
      combined.failed += d.failedEndpoints.length;
      for (const p of ["http", "tcp", "udp"]) for (const k of Object.keys(combined[p])) combined[p][k] = add(combined[p][k], d[p][k]);
    }
    const sumOf = (field) => ["http", "tcp", "udp"].reduce((s, p) => s + Object.values(combined[p]).reduce((t, x) => t + x[field], 0), 0);
    const totalErrors = sumOf("errors") + combined.failed;
    const totalWarnings = sumOf("warnings");
    const routers = combined.http.routers.total + combined.tcp.routers.total + combined.udp.routers.total;
    const entryPoints = [...new Set(combined.entryPoints)];
    const single = ok.length === 1 ? ok[0] : null;
    const roomy = ctx.item.w >= 4 && ctx.item.h >= 3;

    const health = totalErrors > 0 ? h("span.tr-health.bad", icon("info"), `${totalErrors} errors`)
      : totalWarnings > 0 ? h("span.tr-health.warn", icon("info"), `${totalWarnings} warnings`)
      : h("span.tr-health.good", icon("check"), "Healthy");
    const count = (s) => h("span.tr-count", h("b", num(s.total)),
      s.errors > 0 ? h("b.bad", { title: `${s.errors} errors` }, num(s.errors)) : null,
      s.warnings > 0 ? h("b.warn", { title: `${s.warnings} warnings` }, num(s.warnings)) : null);
    const LABEL = { routers: "Routers", services: "Services", middlewares: "Middlewares" };
    const protocols = ["http"].concat(o.showTcp ? ["tcp"] : [], o.showUdp ? ["udp"] : []);
    const card = (p) => h("div.tr-proto", h("b.tr-proto-title", p.toUpperCase()),
      Object.entries(combined[p]).map(([k, s]) => h("div.tr-row", h("span", LABEL[k]), count(s))));

    const summary = h("div.tr-summary",
      h("header.tr-head",
        h("div.tr-title", h("b", single ? single.integration.name : "Traefik instances"),
          h("small", single ? (single.data.version ? `v${single.data.version}` : "Version unknown") : ok.map((r) => r.integration.name).join(" · "))),
        health),
      h("div.tr-hero",
        h("div", icon("globe"), h("b", num(routers)), h("span", "Routers")),
        h("div", icon("login"), h("b", num(entryPoints.length)), h("span", "Entry points"))),
      h("div.tr-protos", protocols.map(card)),
      o.showEntryPoints && entryPoints.length ? h("div.tr-eps", entryPoints.slice(0, roomy ? undefined : Math.max(2, ctx.item.w * 2)).map((e) => h("span.tr-ep", e))) : null);

    if (!roomy) return put(ctx.el, h("div.traefik", summary), errors(results));

    // The advanced view's resource list: problems first, then by name.
    const ORDER = { error: 0, warning: 1, disabled: 2, unknown: 3, enabled: 4 };
    const TYPE = { router: "Router", service: "Service", middleware: "Middleware" };
    const STATUS = { enabled: "Enabled", disabled: "Disabled", warning: "Warning", error: "Error", unknown: "Unknown" };
    const resources = ok.flatMap((r) => r.data.resources.map((x) => ({ ...x, source: r.integration.name })))
      .sort((a, b) => ORDER[a.status] - ORDER[b.status] || a.name.localeCompare(b.name));
    const failed = ok.flatMap((r) => r.data.failedEndpoints.map((e) => h("p.tr-failed", `${r.integration.name} · Failed: ${e}`)));
    const list = h("div.tr-list", failed, resources.map((x) => h("div.tr-res",
      h("div.tr-res-main", h("b", { title: x.name }, x.name),
        h("small", `${x.protocol.toUpperCase()} · ${TYPE[x.type]} · ${x.provider || "—"}${ok.length > 1 ? " · " + x.source : ""}`)),
      h("span.tr-status." + x.status, STATUS[x.status]))));
    put(ctx.el, h("div.traefik.roomy", summary, list), errors(results));
  },
});
