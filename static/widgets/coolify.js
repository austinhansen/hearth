// The "coolify" widget: what needs attention on each Coolify instance, running resources,
// projects and servers. Ported from Homarr's coolify widget (coolify-utils.ts, instance-view).
{
  const STATUS_LABEL = {
    running: "Running", stopped: "Stopped", exited: "Exited", starting: "Starting", restarting: "Restarting",
    unhealthy: "Unhealthy", unknown: "Unknown", online: "Online", offline: "Offline", unusable: "Unusable",
  };

  /** Coolify statuses look like "running:healthy" or "exited:unhealthy". */
  const parseStatus = (status) => {
    const [first, health, ...qualifiers] = String(status || "").toLowerCase().split(":");
    if (health === "unhealthy" && (first === "degraded" || (first === "running" && !qualifiers.includes("excluded")))) return "unhealthy";
    return ["running", "stopped", "exited", "starting", "restarting"].includes(first) ? first : "unknown";
  };
  const tone = (s) => (s === "running" || s === "online" ? "up" : s === "starting" || s === "restarting" ? "warn" : s === "unknown" ? "neutral" : "down");

  const serverState = (s, field) => s[field] ?? (s.settings || {})[field] ?? undefined;
  const serverHealthy = (s) => serverState(s, "is_reachable") === true && serverState(s, "is_usable") !== false;

  const cleanFqdn = (fqdn) => {
    const first = String(fqdn || "").split(",")[0].trim();
    if (!first) return null;
    try { const u = new URL(first); return `${u.protocol}//${u.host}${u.pathname}`.replace(/\/$/, ""); } catch { return first; }
  };

  const PRIORITY = { offline: 0, unusable: 0, unhealthy: 0, exited: 0, stopped: 0, starting: 1, restarting: 1, unknown: 2 };

  function attentionItems(info, o) {
    const items = [];
    if (o.showServers) {
      for (const s of info.servers || []) {
        if (serverHealthy(s)) continue;
        const status = serverState(s, "is_reachable") === false ? "offline" : serverState(s, "is_usable") === false ? "unusable" : "unknown";
        items.push({ kind: "server", uuid: s.uuid, name: s.name, status });
      }
    }
    for (const [kind, list] of [["application", o.showApplications ? info.applications : []], ["service", o.showServices ? info.services : []]]) {
      for (const r of list || []) {
        const status = parseStatus(r.status);
        if (status === "running") continue;
        items.push({ kind, uuid: r.uuid, name: r.name, status, projectUuid: r.projectUuid, environmentUuid: r.environmentUuid });
      }
    }
    return items.sort((a, b) => (PRIORITY[a.status] ?? 2) - (PRIORITY[b.status] ?? 2));
  }

  function summaryOf(items, tracked) {
    const problems = items.filter((i) => !["starting", "restarting", "unknown"].includes(i.status)).length;
    if (problems) return { kind: "problem", text: `${problems} need attention`, tone: "down" };
    const moving = items.filter((i) => i.status === "starting" || i.status === "restarting").length;
    if (moving) return { kind: "transition", text: `${moving} in progress`, tone: "warn" };
    if (items.length) return { kind: "unknown", text: `${items.length} unknown`, tone: "neutral" };
    return tracked ? { kind: "healthy", text: "No issues", tone: "up" } : { kind: "empty", text: "No resources", tone: "neutral" };
  }

  const href = (base, item) => {
    if (!base) return null;
    if (item.kind === "server") return `${base}/server/${item.uuid}`;
    if (!item.projectUuid || !item.environmentUuid) return null;
    return `${base}/project/${item.projectUuid}/environment/${item.environmentUuid}/${item.kind}/${item.uuid}`;
  };

  Hearth.widget("coolify", {
    render(ctx) {
      const { h } = Hearth;
      const { pending, errors, note, needsIntegrations, iconImg } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      const o = ctx.options;
      const results = ctx.data || [];
      const ok = results.filter((r) => r.data);
      if (!ok.length) { Hearth.W.put(ctx.el, errors(results) || note("Can't reach Coolify.")); return; }
      // Instances with the most trouble first, as in Homarr.
      ok.sort((a, b) => attentionItems(b.data, o).length - attentionItems(a.data, o).length);
      const link = (url, text, cls = "") => (url ? h("a" + cls, { href: url, target: "_blank", rel: "noopener noreferrer" }, text) : h("span" + cls, text));
      const blocks = ok.map((r) => {
        const info = r.data;
        const base = (info.baseUrl || "").replace(/\/+$/, "");
        const items = attentionItems(info, o);
        const tracked = (o.showServers ? info.servers.length : 0) + (o.showApplications ? info.applications.length : 0) + (o.showServices ? info.services.length : 0);
        const sum = summaryOf(items, tracked);
        const running = (list) => list.filter((x) => parseStatus(x.status) === "running").length;
        const stats = [];
        if (o.showApplications || o.showServices) {
          const projects = info.projects ? info.projects.length : "—";
          const total = (o.showApplications ? info.applications.length : 0) + (o.showServices ? info.services.length : 0);
          const up = (o.showApplications ? running(info.applications) : 0) + (o.showServices ? running(info.services) : 0);
          stats.push(["Projects", projects], ["Running", `${up}/${total}`]);
        }
        if (o.showServers) stats.push(["Servers", `${info.servers.filter(serverHealthy).length}/${info.servers.length}`]);
        const head = h("div.cf-head",
          link(base || null, [iconImg(ctx.integrationDefs.coolify?.icon, "Coolify", "tiny"), h("b", r.integration.name)], ".cf-title"),
          info.version ? h("small.cf-version", "v" + String(info.version).replace(/^v/, "")) : null,
          h("span.cf-pill." + sum.tone, sum.text));
        const stat = h("div.cf-stats", stats.map(([l, v]) => h("div.cf-stat", h("b", String(v)), h("span", l))));
        const rows = items.slice(0, 6).map((i) => h("li.cf-row",
          h("i.cf-dot." + tone(i.status)),
          link(href(base, i), i.name, ".cf-name"),
          h("small", STATUS_LABEL[i.status] || i.status)));
        const more = items.length > 6 ? h("li.cf-more", `+${items.length - 6} more resources`) : null;
        const healthy = !items.length ? h("p.widget-note", tracked ? "No resources need attention." : "No resources found.") : null;
        // Servers, when there's room and they're shown.
        const servers = o.showServers && ctx.item.h >= 3 && info.servers.length
          ? h("ul.cf-list.cf-servers", info.servers.map((s) => {
            const st = serverState(s, "is_reachable") === false ? "offline" : serverState(s, "is_usable") === false ? "unusable" : serverState(s, "is_reachable") === true ? "online" : "unknown";
            return h("li.cf-row", h("i.cf-dot." + tone(st)), link(base ? `${base}/server/${s.uuid}` : null, s.name, ".cf-name"), h("small", STATUS_LABEL[st]));
          }))
          : null;
        // Resources with a public address, when there's room.
        const publicLinks = ctx.item.w >= 3 && ctx.item.h >= 3
          ? [...(o.showApplications ? info.applications : []), ...(o.showServices ? info.services : [])]
            .map((x) => ({ name: x.name, url: cleanFqdn(x.fqdn), status: parseStatus(x.status) }))
            .filter((x) => x.url && /^https?:/i.test(x.url))
          : [];
        return h("section.cf-instance", head, stats.length ? stat : null, healthy,
          rows.length ? h("ul.cf-list", rows, more) : null, servers,
          publicLinks.length ? h("ul.cf-list", publicLinks.map((x) => h("li.cf-row", h("i.cf-dot." + tone(x.status)), link(x.url, x.name, ".cf-name")))) : null);
      });
      Hearth.W.put(ctx.el, h("div.coolify", blocks), errors(results));
    },
  });
}
