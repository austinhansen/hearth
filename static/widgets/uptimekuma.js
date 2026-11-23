// The "uptimeKuma" widget: monitors on Uptime Kuma status pages, with heartbeats and uptime.
// Ported from Homarr's widgets/src/uptime-kuma (summary, monitors, notices, layouts).
Hearth.widget("uptimeKuma", {
  render(ctx) {
    const { h, icon } = Hearth;
    const { pending, errors, needsIntegrations, sized, put } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    sized(ctx);
    const o = ctx.options;
    const results = ctx.data || [];
    const pages = results.filter((r) => r.data).map((r) => ({ integrationId: r.integration.id, page: r.data }));

    const STATUS = { up: "Up", down: "Down", pending: "Pending", maintenance: "Maintenance", stale: "No recent data", unknown: "No data" };
    const ORDER = ["up", "down", "pending", "maintenance", "stale", "unknown"];
    const RANK = { down: 0, pending: 1, maintenance: 2, stale: 3, unknown: 4, up: 5 };
    const OVERALL = { operational: "All systems operational", degraded: "Partially degraded service", outage: "Major outage", maintenance: "Under maintenance", unknown: "Waiting for first checks" };
    const OVERALL_ICON = { operational: "check", degraded: "info", outage: "x", maintenance: "settings", unknown: "info" };
    const TYPES = { http: "HTTP", keyword: "HTTP keyword", "json-query": "HTTP JSON query", port: "TCP port", ping: "Ping", dns: "DNS", docker: "Docker container", push: "Push", group: "Group", "real-browser": "Browser" };
    const inactive = (s) => s === "stale" || s === "unknown";

    const unique = (groups) => [...new Map(groups.flatMap((g) => g.monitors).map((m) => [m.id, m])).values()];
    const entries = (p, monitors) => monitors.map((m) => ({ ...m, key: `${p.integrationId}:${m.id}` }));
    const all = pages.flatMap((p) => entries(p, unique(p.page.groups)));

    // summarizeUptimeKumaMonitors
    const counts = Object.fromEntries(ORDER.map((s) => [s, 0]));
    for (const m of all) counts[m.status] += 1;
    const active = all.filter((m) => !inactive(m.status));
    const uptimes = active.map((m) => m.uptime24h).filter((u) => u !== null);
    const avg = uptimes.length ? uptimes.reduce((a, b) => a + b, 0) / uptimes.length : null;
    const overall = !active.length ? "unknown" : counts.down === active.length ? "outage"
      : counts.down + counts.pending > 0 ? "degraded" : counts.maintenance > 0 ? "maintenance"
      : counts.stale + counts.unknown > 0 ? "unknown" : "operational";
    const total = all.length;

    const formatUptime = (u) => (u >= 100 ? "100%" : u >= 99 ? `${(Math.floor(u * 100) / 100).toFixed(2)}%` : `${(Math.floor(u * 10) / 10).toFixed(1)}%`);
    const tone = (s, u) => (u === null || inactive(s) ? "inactive" : u >= 99 ? "healthy" : u >= 95 ? "warning" : "critical");
    const overallLabel = () => {
      if (overall !== "unknown") return OVERALL[overall];
      if (counts.up > 0) return `${counts.up} of ${total} monitors up`;
      if (counts.stale > 0) return STATUS.stale;
      return OVERALL.unknown;
    };
    const shortLabel = () => {
      if (counts.down > 0) return `${counts.down} down`;
      if (counts.pending > 0) return `${counts.pending} pending`;
      if (overall === "maintenance") return "Maintenance";
      if (overall === "operational") return "All up";
      if (counts.up > 0) return `${counts.up}/${total} up`;
      if (counts.stale > 0) return STATUS.stale;
      return "No data";
    };
    const present = ORDER.filter((s) => counts[s] > 0);
    const safeUrl = (u) => (u && /^https?:\/\//i.test(u) ? u : null);

    const errs = errors(results);
    if (total === 0) {
      put(ctx.el, h("div.uk.uk-empty", icon("stats"), h("b", "No monitors"), h("small", "Add monitors to the status page to see them here.")), errs);
      return;
    }

    // Incidents and maintenance.
    const STYLE = { info: "info", warning: "warning", danger: "danger", primary: "primary", light: "light", dark: "dark" };
    const notices = o.showIncidents ? pages.flatMap((p) => [
      ...p.page.incidents.map((i) => ({ kind: "incident", style: STYLE[i.style] || "warning", title: i.title || "Untitled", description: i.content, at: i.updatedAt ?? i.createdAt })),
      ...p.page.maintenances.map((m) => ({ kind: "maintenance", style: "maintenance", title: m.title || "Untitled", description: m.description, at: null })),
    ]) : [];

    const ring = (size) => {
      const r = 15.9155, circ = 100;
      let offset = 0;
      const arcs = present.map((s) => {
        const pct = (counts[s] / total) * circ;
        const c = `<circle class="uk-arc s-${s}" r="${r}" cx="18" cy="18" stroke-dasharray="${pct} ${circ - pct}" stroke-dashoffset="${-offset}"></circle>`;
        offset += pct;
        return c;
      }).join("");
      const svg = h("span.uk-ring", { style: { width: size + "px", height: size + "px" }, title: present.map((s) => `${counts[s]} ${STATUS[s]}`).join(", ") });
      svg.innerHTML = `<svg viewBox="0 0 36 36"><circle class="uk-arc-bg" r="${r}" cx="18" cy="18"></circle>${arcs}</svg>`;
      svg.append(h("span.uk-ring-label", h("b", String(counts.up)), h("small", "/" + total)));
      return svg;
    };
    const overallEl = (short) => h("div.uk-overall.o-" + overall, icon(OVERALL_ICON[overall]), h("b", { title: overallLabel() }, short ? shortLabel() : overallLabel()));
    const breakdown = () => h("div.uk-breakdown", present.map((s) => h("span", h("i.uk-dot.s-" + s), h("b", String(counts[s])), " " + STATUS[s])));
    const distribution = () => h("div.uk-dist", present.map((s) => h("i.s-" + s, { style: { flexGrow: counts[s] }, title: `${counts[s]} ${STATUS[s]}` })));
    const noticeBadge = () => (notices.length ? h("span.uk-notice-badge.n-" + notices[0].style, { title: notices.map((n) => n.title).join("\n") }, icon("bell")) : null);

    const { w, h: hh } = ctx.item;
    const layout = (w <= 1 && hh <= 1) || (o.summaryOnly && hh > 1) ? "tile" : hh <= 1 ? "strip" : "list";

    if (layout === "tile") {
      put(ctx.el, h("div.uk.uk-tile", noticeBadge(), ring(Math.min(w, hh) <= 1 ? 56 : 110), overallEl(true),
        o.showUptime && avg !== null ? h("small.uk-dim", `${formatUptime(avg)} uptime`) : null), errs);
      return;
    }

    const needsAttention = (m) => m.status !== "up" && !inactive(m.status);
    const sortMonitors = (list) => list.slice().sort((a, b) => {
      switch (o.sortBy) {
        case "status": return RANK[a.status] - RANK[b.status];
        case "name": return a.name.localeCompare(b.name, undefined, { sensitivity: "base", numeric: true });
        case "uptime":
          if (a.uptime24h === null || b.uptime24h === null) return Number(a.uptime24h === null) - Number(b.uptime24h === null);
          return a.uptime24h - b.uptime24h;
        default: return 0;
      }
    });

    if (layout === "strip") {
      const chips = o.summaryOnly ? [] : sortMonitors(all.filter(needsAttention));
      put(ctx.el, h("div.uk.uk-strip", noticeBadge(), ring(52),
        h("div.uk-strip-body", overallEl(w <= 2), breakdown(),
          o.showUptime && avg !== null ? h("small.uk-dim", h("b", formatUptime(avg)), " uptime 24h") : null,
          chips.length ? h("div.uk-chips", chips.slice(0, 6).map((m) => h("span.uk-chip.s-" + m.status, { title: `${m.name} · ${STATUS[m.status]}` }, h("i.uk-dot.s-" + m.status), m.name)),
            chips.length > 6 ? h("span.uk-chip", `+${chips.length - 6}`) : null) : null)), errs);
      return;
    }

    // List layout.
    const narrow = w <= 1;
    const filter = (list) => list.filter((m) => !o.showOnlyProblems || m.status !== "up");
    const sections = o.groupByStatusPageGroup
      ? pages.flatMap((p) => p.page.groups.map((g) => ({ title: pages.length > 1 ? `${p.page.title} · ${g.name}` : g.name, monitors: sortMonitors(filter(entries(p, g.monitors))) })))
      : [{ title: null, monitors: sortMonitors(filter(all)) }];
    const shown = sections.filter((s) => s.monitors.length);

    const heartbeatBar = (beats) => {
      const empty = Math.max(0, 50 - beats.length);
      const down = beats.filter((b) => b.status === "down").length;
      return h("span.uk-beats", { "aria-label": `${beats.length} recent checks, ${down} down` },
        Array.from({ length: empty }, () => h("i.s-empty")),
        beats.map((b) => h("i.s-" + b.status, { title: [STATUS[b.status], new Date(b.time).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" }), b.ping === null ? null : `${Math.round(b.ping)} ms`].filter(Boolean).join(" · ") })));
    };

    const row = (m) => {
      const href = safeUrl(m.url);
      const certWarn = m.certificateDaysRemaining !== null && m.certificateDaysRemaining <= 14;
      const detail = m.status !== "up" && !narrow ? [STATUS[m.status], m.statusSince ? Hearth.ago(m.statusSince) : null].filter(Boolean).join(" · ") : null;
      const cert = o.showCertificateExpiry && certWarn ? `certificate expires in ${m.certificateDaysRemaining} day${m.certificateDaysRemaining === 1 ? "" : "s"}` : null;
      const title = [TYPES[m.type] || m.type, m.lastCheckAt ? "checked " + Hearth.ago(m.lastCheckAt) : null].filter(Boolean).join(" · ");
      return h("div.uk-row.s-" + m.status, { title },
        h("div.uk-row-main",
          h("i.uk-dot.s-" + m.status),
          href ? h("a.uk-name", { href, target: "_blank", rel: "noopener noreferrer" }, m.name) : h("span.uk-name", m.name),
          detail ? h("small.uk-status", detail) : null),
        cert ? h("small.uk-cert", cert) : null,
        h("div.uk-row-meta",
          o.showHeartbeatBar ? heartbeatBar(m.heartbeats) : null,
          o.showResponseTime && !narrow && m.ping !== null ? h("small.uk-ping", `${Math.round(m.ping)} ms`) : null,
          o.showUptime && m.uptime24h !== null ? h("small.uk-uptime.t-" + tone(m.status, m.uptime24h), formatUptime(m.uptime24h)) : null));
    };

    const singlePage = pages.length === 1 ? pages[0].page : null;
    const pageHref = singlePage ? safeUrl(singlePage.url) : null;
    const header = o.showSummary ? h("header.uk-head",
      h("div.uk-head-top", overallEl(narrow), narrow ? noticeBadge() : null,
        pageHref && w >= 3 ? h("a.uk-page-link", { href: pageHref, target: "_blank", rel: "noopener noreferrer" }, singlePage.title, icon("external")) : null),
      distribution(),
      h("div.uk-summary-line", w >= 3 ? breakdown() : h("small.uk-dim", `${counts.up}/${total} up`),
        o.showUptime && avg !== null && !narrow ? h("small.uk-dim", h("b", formatUptime(avg)), " uptime 24h") : null)) : null;

    const noticeList = notices.length && !(narrow && o.showSummary) ? h("div.uk-notices", notices.map((n) =>
      h("div.uk-notice.n-" + n.style, { title: n.description || "" }, icon(n.kind === "incident" ? "bell" : "settings"),
        h("div", h("b", n.title, n.at && !narrow ? h("small.uk-dim", " " + Hearth.ago(n.at)) : null), n.description && hh > 3 ? h("small.uk-dim", n.description) : null)))) : null;

    const body = shown.length
      ? shown.map((s) => h("section.uk-section", s.title ? h("h3", s.title) : null, h("div.uk-rows", s.monitors.map(row))))
      : h("div.uk-empty", icon("check"), h("b", total === 1 ? "The monitor is up" : `All ${total} monitors are up`));

    put(ctx.el, h("div.uk.uk-list", header, h("div.uk-scroll", noticeList, body)), errs);
  },
});
