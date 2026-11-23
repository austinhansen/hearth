// The "mediaRequests-requestStats" widget: request counts and the people who request most.
// Ported from Homarr's media-requests stats widget. Shares Hearth.mediaRequests (colours,
// search) with the request list.
Hearth.widget("mediaRequests-requestStats", {
  render(ctx) {
    const { h, icon, num } = Hearth;
    const { pending, errors, note, needsIntegrations } = Hearth.W;
    Hearth.W.sized(ctx);
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const results = ctx.data || [];
    const stats = results.filter((r) => r.data).map((r) => r.data.stats);
    const users = results
      .flatMap((r) => (r.data ? r.data.users.map((u) => ({ ...u, integration: r.integration })) : []))
      .sort((a, b) => b.requestCount - a.requestCount);
    const search = Hearth.mediaRequests ? Hearth.mediaRequests.searchButton(ctx) : null;
    if (!users.length && !stats.some((s) => s.total) && !results.some((r) => r.error)) {
      Hearth.W.put(ctx.el, h("div.mr-empty", h("b", "No request activity yet"), note("Stats will appear after the first media request."), search ? h("div.mr-empty-search", search) : null));
      return;
    }
    const sum = (k) => stats.reduce((s, x) => s + (x[k] || 0), 0);
    // Icons drawn for this widget where Hearth's set has none.
    const svg = (d) => h("span.i", { "aria-hidden": "true", html: `<svg viewBox="0 0 24 24">${d}</svg>` });
    const tiles = [
      ["approved", "Already approved", icon("check")],
      ["pending", "Pending approvals", icon("hourglass")],
      ["processing", "Being processed", icon("refresh")],
      ["declined", "Already declined", icon("x")],
      ["available", "Already available", icon("play")],
      ["tv", "TV requests", icon("tv")],
      ["movie", "Movie requests", icon("film")],
      ["total", "Total", svg('<path d="M6 3.5h12v17l-3-2-3 2-3-2-3 2z"/><path d="M9 8h6M9 12h6"/>')],
    ].map(([k, label, ic]) => h("div.rs-tile", { title: label }, ic, h("b", num(sum(k)))));
    // Overseerr's and Jellyseerr's colours, as in Homarr.
    const ring = (kind) => (kind === "overseerr" ? "#ECB000" : "#6677CC");
    const userRows = users.map((u) => h(u.link ? "a.rs-user" : "div.rs-user", { href: u.link || null, target: u.link ? "_blank" : null, rel: u.link ? "noopener" : null, title: u.integration.name },
      h("span.rs-avatar", { style: `--ring: ${ring(u.integration.kind)}` },
        u.avatar ? h("img", { src: u.avatar, alt: "", loading: "lazy", referrerPolicy: "no-referrer", onerror: (e) => e.target.remove() }) : null,
        h("span", (u.displayName || "?").charAt(0).toUpperCase())),
      h("span.rs-name", u.displayName),
      h("b", num(u.requestCount))));
    const legend = results.length > 1 && ctx.item.h >= 3 ? h("div.rs-legend", results.map((r) => h("small", r.integration.name))) : null;
    Hearth.W.put(ctx.el, h("div.rs",
      h("header.rs-title", h("b", "Media stats"), search),
      h("div.rs-tiles", tiles),
      h("div.rs-title", h("b", "Top users (requests)")),
      userRows.length ? h("div.rs-users", userRows) : note("No requests yet."),
      legend), errors(results));
  },
});
