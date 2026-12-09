// The "wazuh" widget: alert severity, alerts, timeline, top lists, agents, vulnerabilities,
// file integrity and failed logins, as tabs. Ported from Homarr's widgets/src/wazuh.
(() => {
  const VIEWS = [
    ["overview", "Severity", "shield"],
    ["alerts", "Alerts", "bell"],
    ["timeline", "Timeline", "stats"],
    ["top", "Top lists", "menu"],
    ["agents", "Agents", "server"],
    ["vulnerabilities", "Vulnerabilities", "info"],
    ["fim", "File integrity", "notes"],
    ["authFailures", "Auth failures", "lock"],
  ];
  const SEVERITIES = ["critical", "high", "medium", "low"];
  const SEV_LABEL = { low: "Low", medium: "Medium", high: "High", critical: "Critical" };
  const RANGE_LABEL = { "1h": "1h", "24h": "24h", "7d": "7d", "30d": "30d" };
  const RANGE_HOURS = { "1h": 1, "24h": 24, "7d": 168, "30d": 720 };
  const STATUS_LABEL = { active: "Active", disconnected: "Disconnected", never_connected: "Never connected", pending: "Pending", unknown: "Unknown" };
  const STATUS_ORDER = { disconnected: 0, pending: 1, never_connected: 2, unknown: 3, active: 4 };

  // The open tab, per item: remembered in this browser only.
  const chosen = new Map();
  const storeKey = (id) => `hearth.wazuh.view.${id}`;
  const readView = (id) => { try { return localStorage.getItem(storeKey(id)); } catch { return null; } };
  const saveView = (id, v) => { try { localStorage.setItem(storeKey(id), v); } catch { /* private mode */ } };

  const severityFor = (level) => (level >= 15 ? "critical" : level >= 12 ? "high" : level >= 7 ? "medium" : "low");
  const levelClass = (level) => (level < 4 ? "info" : severityFor(level));
  const isPrivateIp = (ip) => [/^10\./, /^192\.168\./, /^172\.(1[6-9]|2\d|3[01])\./, /^127\./, /^169\.254\./, /^fc|^fd|^fe80|^::1$/i].some((r) => r.test(ip));
  const count = (n) => new Intl.NumberFormat(undefined, { notation: n >= 10000 ? "compact" : "standard", maximumFractionDigits: 1 }).format(n || 0);
  const trendOf = (cur, prev) => (prev === 0 ? (cur === 0 ? 0 : null) : (cur - prev) / prev);

  // --- dashboard links (Wazuh 4.9+ routes) ----------------------------------------------------
  const kuery = (q) => encodeURIComponent(`(filters:!(),query:(language:kuery,query:'${q.replaceAll("!", "!!").replaceAll("'", "!'")}'))`);
  const timeWindow = (from, to) => encodeURIComponent(`(time:(from:'${from}',to:'${to}'))`);
  const withAgent = (id) => (id ? `&agentId=${encodeURIComponent(id)}` : "");
  function links(base) {
    if (!base) return null;
    base = base.replace(/\/+$/, "");
    const events = (o = {}) => {
      let url = `${base}/app/threat-hunting#/overview/?tab=general&tabView=events${withAgent(o.agentId)}`;
      if (o.query) url += `&_q=${kuery(o.query)}`;
      return url + `&_g=${timeWindow(o.from || "now-24h", o.to || "now")}`;
    };
    return {
      events,
      alert: (a) => {
        const t = new Date(a.timestamp).getTime(), w = 5 * 60 * 1000;
        return events({ agentId: a.agentId, query: a.alertId ? `id:"${a.alertId}"` : undefined, from: new Date(t - w).toISOString(), to: new Date(t + w).toISOString() });
      },
      rule: (id) => events({ query: `rule.id:${id}` }),
      agents: `${base}/app/endpoints-summary#/agents-preview`,
      agent: (id) => `${base}/app/endpoints-summary#/agents?tab=welcome&agent=${encodeURIComponent(id)}`,
      vulnerabilities: (o = {}) => `${base}/app/vulnerability-detection#/overview/?tab=vuls&tabView=inventory${withAgent(o.agentId)}${o.cve ? `&_q=${kuery(`vulnerability.id:${o.cve}`)}` : ""}`,
      fim: (id) => `${base}/app/fim#/overview/?tab=fim&tabView=events${withAgent(id)}`,
      mitre: `${base}/app/mitre-attack#/overview/?tab=mitre&tabView=dashboard`,
    };
  }

  // --- shared pieces --------------------------------------------------------------------------
  const { h, icon } = Hearth;
  const link = (href, ...kids) => (href ? h("a", { href, target: "_blank", rel: "noopener noreferrer" }, ...kids) : h("span", ...kids));
  const frame = (title, href, right, body, footer) =>
    h("div.wz-frame",
      h("header.wz-head", link(href, h("span.wz-title", title), href ? icon("external", "wz-ext") : null), right ? h("span.wz-right", right) : null),
      h("div.wz-body", body),
      footer ? h("footer.wz-foot", footer) : null);
  const levelBadge = (level) => h("span.wz-level.s-" + levelClass(level), { title: `Rule level ${level} (${SEV_LABEL[severityFor(level)]})` }, String(level));
  const chip = (text, cls = "", title) => h("span.wz-chip" + (cls ? "." + cls : ""), { title: title || text }, text);
  const empty = (text, ok) => h("div.wz-empty", ok ? icon("check", "wz-ok") : null, h("span", text));
  const bar = (pct, cls) => h("span.wz-bar", h("i" + (cls ? ".s-" + cls : ""), { style: { width: `${Math.max(0, Math.min(100, pct))}%` } }));

  function trend(cur, prev) {
    if (cur === 0 && prev === 0) return h("span.wz-trend", "—");
    const t = trendOf(cur, prev);
    if (t === null) return h("span.wz-trend.up", "new");
    const cls = t > 0.005 ? ".up" : t < -0.005 ? ".down" : "";
    const pct = new Intl.NumberFormat(undefined, { style: "percent", maximumFractionDigits: Math.abs(t) < 0.1 ? 1 : 0, signDisplay: "exceptZero" }).format(Math.abs(t) < 0.0005 ? 0 : t);
    return h("span.wz-trend" + cls, { title: `Previous period: ${prev.toLocaleString()}` }, pct);
  }

  // --- tabs -------------------------------------------------------------------------------------

  function overview(s, o, L) {
    const title = `Alert severity · ${RANGE_LABEL[o.range]}`;
    const a = s.alerts, p = s.previousAlerts;
    if (!a) {
      return frame(title, null, null, h("div.wz-empty",
        h("span", "Alerts, vulnerabilities and file integrity events come from the Wazuh indexer. Add an indexer address, username and password to the integration."),
        s.managerVersion ? h("small", `Manager ${s.managerVersion}`) : null));
    }
    let acc = 0;
    const stops = a.total ? SEVERITIES.slice().reverse().map((k) => { const from = acc; acc += (a[k] / a.total) * 360; return `var(--wz-${k}) ${from}deg ${acc}deg`; }).join(", ") : "var(--well) 0deg 360deg";
    const donut = h("div.wz-donut", { style: { background: `conic-gradient(${stops})` } }, h("div", h("b", count(a.total)), h("small", "alerts")));
    const rows = SEVERITIES.map((k) => h("div.wz-sev",
      h("div.wz-sev-line", h("i.wz-dot.s-" + k), h("span.wz-grow", SEV_LABEL[k]), h("b", count(a[k])), o.showTrend && p ? trend(a[k], p[k]) : null),
      bar(a.total ? Math.max((a[k] / a.total) * 100, a[k] ? 1.5 : 0) : 0, k)));
    const footer = o.showFooter ? [
      h("span.wz-grow", p ? `Previous ${RANGE_LABEL[o.range]}: ${count(p.total)}` : ""),
      s.maxLevel !== null && s.maxLevel !== undefined ? h("span", `Max level ${s.maxLevel}`) : null,
      s.indexerHealth ? h("i.wz-dot.h-" + s.indexerHealth, { title: `Indexer health: ${s.indexerHealth}` }) : null,
    ] : null;
    return frame(title, L && L.events({ from: `now-${o.range}` }), o.showTrend && p ? trend(a.total, p.total) : null,
      h("div.wz-overview", donut, h("div.wz-sevs", rows)), footer);
  }

  function alerts(list, o, L) {
    const hours = RANGE_HOURS[o.range];
    const counts = SEVERITIES.map((k) => [k, list.filter((x) => severityFor(x.level) === k).length]).filter(([, n]) => n > 0);
    const right = [counts.length > 1 ? counts.map(([k, n]) => chip(String(n), "s-" + k)) : null, chip(String(list.length))];
    const body = list.length ? h("ul.wz-list", list.map((x) => {
      const meta = [
        o.showAgent && x.agentName ? h("span", icon("server"), x.agentName) : null,
        o.showSourceIp && x.sourceIp ? h("span.wz-mono" + (isPrivateIp(x.sourceIp) ? "" : ".wz-public"), icon("globe"), x.sourceIp) : null,
        o.showRuleId && x.ruleId ? h("span.wz-mono", `Rule ${x.ruleId}`) : null,
        o.showMitre ? x.mitre.techniques.slice(0, 3).map((t, i) => chip(t, "violet", [x.mitre.ids[i], t, x.mitre.tactics.join(", ")].filter(Boolean).join(" · "))) : null,
      ];
      return h("li", link(L && L.alert(x),
        levelBadge(x.level),
        h("span.wz-main", h("span.wz-text", { title: x.description }, x.description), h("span.wz-meta", meta)),
        h("small.wz-time", Hearth.ago(x.timestamp))));
    })) : empty("No alerts at this level. All quiet.", true);
    return frame(`Alerts · level ${o.alertsMinLevel}+ · ${hours}h`, L && L.events({ query: `rule.level >= ${o.alertsMinLevel}`, from: `now-${hours}h` }), right, body);
  }

  function timeline(t, o, L) {
    const pts = t.points || [];
    const total = (p) => SEVERITIES.reduce((s, k) => s + p[k], 0);
    const scale = o.yScale === "sqrt" ? Math.sqrt : (x) => x;
    const max = scale(Math.max(1, ...pts.map(total)));
    const W = 300, H = 100, n = Math.max(pts.length, 1), bw = W / n;
    const shapes = [];
    if (o.chartType === "bar") {
      pts.forEach((p, i) => {
        let base = 0;
        for (const k of ["low", "medium", "high", "critical"]) {
          if (!p[k]) continue;
          const y0 = (scale(base) / max) * H, y1 = (scale(base + p[k]) / max) * H;
          shapes.push(`<rect x="${(i * bw + bw * 0.1).toFixed(2)}" y="${(H - y1).toFixed(2)}" width="${(bw * 0.8).toFixed(2)}" height="${Math.max(y1 - y0, 0.5).toFixed(2)}" fill="var(--wz-${k})"><title>${new Date(p.timestamp).toLocaleString()}: ${p[k]} ${SEV_LABEL[k].toLowerCase()}</title></rect>`);
          base += p[k];
        }
      });
    } else if (pts.length) {
      let lower = pts.map(() => 0);
      for (const k of ["low", "medium", "high", "critical"]) {
        const upper = pts.map((p, i) => lower[i] + p[k]);
        const x = (i) => (pts.length === 1 ? W / 2 : (i / (pts.length - 1)) * W);
        const y = (v) => (H - (scale(v) / max) * H).toFixed(2);
        const upperEdge = upper.map((v, i) => `${x(i).toFixed(2)},${y(v)}`);
        const bottom = lower.map((v, i) => `${x(i).toFixed(2)},${y(v)}`).reverse();
        shapes.push(`<polygon points="${upperEdge.concat(bottom).join(" ")}" fill="var(--wz-${k})" fill-opacity="0.75"/>`);
        lower = upper;
      }
    }
    const svg = h("div.wz-chart");
    svg.innerHTML = `<svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none" role="img" aria-label="Alerts over time">${shapes.join("")}</svg>`;
    const mins = Math.round(t.intervalMs / 60000);
    const per = mins >= 1440 ? `${mins / 1440}d` : mins >= 60 ? `${mins / 60}h` : `${mins}m`;
    const legend = o.showLegend ? h("div.wz-legend", SEVERITIES.map((k) => h("span", h("i.wz-dot.s-" + k), `${SEV_LABEL[k]} ${count(t.totals[k])}`))) : null;
    return frame(`Alerts timeline · ${RANGE_LABEL[o.range]}`, L && L.events({ from: `now-${o.range}` }),
      h("small", `${count(t.totals.total)} alerts · per ${per}`), h("div.wz-timeline", svg, legend));
  }

  function top(t, o, L) {
    const titles = { rules: "Top rules", agents: "Top agents", sourceIps: "Top source IPs", mitreTactics: "MITRE tactics", mitreTechniques: "MITRE techniques" };
    const empties = { sourceIps: "No alerts with a source IP in this period", mitreTactics: "No alerts mapped to MITRE ATT&CK in this period", mitreTechniques: "No alerts mapped to MITRE ATT&CK in this period" };
    const max = Math.max(1, ...t.entries.map((e) => e.count));
    const href = (e) => {
      if (!L) return null;
      if (t.kind === "rules") return L.rule(e.key);
      if (t.kind === "agents" && e.detail) return L.agent(e.detail);
      if (t.kind === "sourceIps") return L.events({ query: `data.srcip:${e.key}`, from: `now-${o.range}` });
      return L.mitre;
    };
    const body = t.entries.length ? h("ul.wz-list", t.entries.map((e) => h("li.wz-top", link(href(e),
      e.maxLevel !== null ? levelBadge(e.maxLevel) : null,
      h("span.wz-main",
        h("span.wz-text", { title: e.label }, e.label,
          t.kind === "sourceIps" ? chip(isPrivateIp(e.key) ? "LAN" : "Public", isPrivateIp(e.key) ? "" : "red") : null),
        h("span.wz-meta", e.detail && e.detail !== e.label ? h("span.wz-mono", e.detail) : null, e.agents !== null ? h("span", `Seen on ${e.agents} agents`) : null),
        o.showBars ? bar((e.count / max) * 100, e.maxLevel !== null ? severityFor(e.maxLevel) : null) : null),
      h("b.wz-count", count(e.count)))))) : empty(empties[t.kind] || "No alerts in this period");
    const footer = t.others > 0 ? h("span", `${count(t.others)} more alerts in other entries`) : null;
    return frame(`${titles[t.kind] || "Top"} · ${RANGE_LABEL[o.range]}`, null, h("span", { title: `${t.total} matching alerts` }, count(t.total)), body, footer);
  }

  function agents(ov, o, L, ctx) {
    const c = ov.counts;
    const tiles = h("div.wz-tiles", [["active", "Active", c.active], ["disconnected", "Disconnected", c.disconnected], ["never_connected", "Never connected", c.neverConnected], ["pending", "Pending", c.pending]]
      .map(([k, label, n]) => h("div.wz-tile.a-" + k, h("b", count(n)), h("small", label))));
    const filter = o.agentStatusFilter;
    let list = ov.agents.filter((a) => filter === "all" || (filter === "inactive" ? a.status !== "active" : a.status === filter));
    const ipNum = (ip) => (ip || "").split(".").reduce((t, p) => t * 256 + (parseInt(p, 10) || 0), 0);
    const ver = (v) => (v || "").replace(/^v/, "").split(".").map((x) => parseInt(x, 10) || 0);
    const cmpVer = (a, b) => { const [x, y] = [ver(a), ver(b)]; for (let i = 0; i < Math.max(x.length, y.length); i++) { const d = (x[i] || 0) - (y[i] || 0); if (d) return d; } return 0; };
    const byName = (a, b) => a.name.localeCompare(b.name);
    const sorters = {
      status: (a, b) => STATUS_ORDER[a.status] - STATUS_ORDER[b.status] || byName(a, b),
      name: byName,
      ip: (a, b) => ipNum(a.ip) - ipNum(b.ip),
      os: (a, b) => (a.osName || "~").localeCompare(b.osName || "~") || byName(a, b),
      version: (a, b) => cmpVer(a.version, b.version) || byName(a, b),
      lastKeepAlive: (a, b) => (b.lastKeepAlive || "").localeCompare(a.lastKeepAlive || ""),
    };
    list = list.slice().sort(sorters[o.agentSortBy] || sorters.status);
    const newest = ov.agents.reduce((m, a) => (a.version && cmpVer(a.version, m) > 0 ? a.version : m), null);
    const shortOs = (n) => (n ? n.replace(/^Microsoft\s+/i, "").replace(/\s*GNU\/Linux/i, "").replace(/\s*\(.*\)\s*$/, "").trim() : "");
    const older = (a) => newest && a.version && cmpVer(a.version, newest) < 0;
    // Homarr's agent columns and default widths; people can move and resize them.
    const COLUMNS = [
      { key: "status", width: 26, label: "", td: (a) => h("td", h("i.wz-dot.a-" + a.status, { title: STATUS_LABEL[a.status] })) },
      { key: "name", width: 170, label: "Name", td: (a) => h("td.wz-name", link(L && L.agent(a.id), a.name)) },
      { key: "ip", width: 110, label: "IP", td: (a) => h("td.wz-mono", a.ip || "") },
      { key: "os", width: 160, label: "OS", td: (a) => h("td", { title: [a.osName, a.osVersion].filter(Boolean).join(" ") }, shortOs(a.osName)) },
      { key: "version", width: 80, label: "Version", show: o.showVersion,
        td: (a) => h("td.wz-mono" + (older(a) ? ".wz-old" : ""), older(a) ? { title: `Older than the newest agent version (${newest})` } : {}, a.version || "") },
      { key: "lastKeepAlive", width: 90, label: "Keepalive", td: (a) => h("td.wz-dim", a.lastKeepAlive ? Hearth.ago(a.lastKeepAlive) : "") },
      { key: "groups", width: 110, label: "Groups", show: o.showGroups, td: (a) => h("td", a.groups.map((g) => chip(g))) },
    ];
    const layout = Hearth.tableLayout(ctx, COLUMNS.map((col) => col.key));
    const shown = layout.arrange(COLUMNS.filter((col) => col.show !== false));
    const rows = list.map((a) => h("tr", shown.map((col) => col.td(a))));
    const head = h("tr", shown.map((col) => h("th", { data: { col: col.key }, "aria-label": col.label ? null : "Status" }, col.label)));
    const age = Date.now() - new Date(ov.asOf).getTime();
    const source = ov.source === "api" ? chip("Live", "green") : chip(`Snapshot ${Hearth.ago(ov.asOf).replace(/ ago$/, "")} old`, age < 20 * 60000 ? "green" : age < 2 * 3600000 ? "amber" : "red",
      age >= 2 * 3600000 ? `The agent snapshot from ${new Date(ov.asOf).toLocaleString()} is outdated. Check that the Wazuh dashboard monitoring job is running, or add server API credentials.`
        : `Read from the Wazuh dashboard's agent snapshot (wazuh-monitoring) taken at ${new Date(ov.asOf).toLocaleString()}. Add server API credentials for live data.`);
    const table = h("table.wz-table", h("thead", head), h("tbody", rows));
    layout.attach(table, shown);
    const body = h("div.wz-agents", tiles, list.length ? h("div.wz-scroll", table)
      : empty(filter === "disconnected" ? "All agents are connected" : "No agents match this filter", filter === "disconnected"));
    return frame("Agents", L && L.agents, [h("small", `${count(c.total)} agents`), source], body);
  }

  function vulnerabilities(v, o, L) {
    const c = v.counts;
    const tiles = h("div.wz-tiles", ["critical", "high", "medium", "low"].map((k) => h("div.wz-tile.s-" + k, h("b", count(c[k])), h("small", SEV_LABEL[k]))));
    const scored = c.critical + c.high + c.medium + c.low;
    const dist = scored ? h("div.wz-dist", { title: `Severity distribution. ${c.unscored} findings without a score are not shown.` },
      ["critical", "high", "medium", "low"].map((k) => h("i.s-" + k, { style: { flexGrow: c[k] } }))) : null;
    if (!v.total) return frame("Vulnerabilities", L && L.vulnerabilities(), null, empty("No vulnerabilities detected", true));
    const sevClass = (s) => (["critical", "high", "medium", "low"].includes(s.toLowerCase()) ? s.toLowerCase() : "info");
    const cves = h("section", h("h4", "Top CVEs"), h("ul.wz-list", v.topCves.map((x) => h("li", link(x.reference || (L && L.vulnerabilities({ cve: x.id })),
      h("span.wz-level.wide.s-" + sevClass(x.severity), { title: x.severity }, x.score !== null ? x.score.toFixed(1) : "–"),
      h("span.wz-main", h("span.wz-text.wz-mono", x.id), h("span.wz-meta", x.packages.map((p) => chip(p)))),
      h("small.wz-count", `${x.agents} agents`))))));
    const worst = o.showAgents && v.topAgents.length ? h("section", h("h4", "Most vulnerable agents"), h("ul.wz-list", v.topAgents.map((a) => h("li", link(L && L.vulnerabilities({ agentId: a.id }),
      h("span.wz-main", h("span.wz-text", a.name), h("span.wz-meta", h("span", `${count(a.total)} findings`))),
      h("small.wz-count", { title: "Critical / High" }, h("span.wz-crit", count(a.critical)), " / ", h("span.wz-high", count(a.high)))))))) : null;
    return frame("Vulnerabilities", L && L.vulnerabilities(), h("small", { title: `${v.total} findings on ${v.affectedAgents} agents` }, `${count(v.affectedAgents)} agents`),
      h("div.wz-vulns", tiles, dist, cves, worst));
  }

  function fim(f, o, L) {
    const EV = { added: "Added", modified: "Modified", deleted: "Deleted", unknown: "Changed" };
    const right = ["added", "modified", "deleted"].map((k) => chip(`${EV[k]} ${count(f.counts[k])}`, "ev-" + k));
    const body = f.entries.length ? h("ul.wz-list", f.entries.map((e) => h("li", link(L && L.fim(e.agentId),
      h("span.wz-ev.ev-" + e.event, EV[e.event]),
      h("span.wz-main",
        h("span.wz-text.wz-mono", { title: e.path }, e.path + (e.valueName ? ` · ${e.valueName}` : "")),
        h("span.wz-meta", e.agentName ? h("span", icon("server"), e.agentName) : null, e.user ? h("span", `by ${e.user}`) : null, e.isRegistry ? chip("Registry", "cyan") : null)),
      h("small.wz-time", Hearth.ago(e.timestamp)))))) : empty("No file integrity events in this period", true);
    return frame(`File integrity · ${RANGE_LABEL[o.range]}`, L && L.fim(), right, body);
  }

  function sparkline(series, cls = "") {
    const max = Math.max(1, ...series);
    const n = series.length;
    const d = series.map((v, i) => `${n === 1 ? 50 : ((i / (n - 1)) * 100).toFixed(2)},${(30 - (v / max) * 28).toFixed(2)}`).join(" ");
    const el = h("span.wz-spark" + cls);
    el.innerHTML = `<svg viewBox="0 0 100 30" preserveAspectRatio="none"><polyline points="${d}" fill="none" stroke="currentColor" stroke-width="1.5" vector-effect="non-scaling-stroke"/></svg>`;
    return el;
  }

  function authFailures(a, o, L) {
    const hours = a.hours;
    const t = a.totals;
    const tiles = h("div.wz-tiles",
      h("div.wz-tile", { title: "Single authentication failures (sshd, PAM, Windows logon, invalid users)" }, h("b", count(t.failed)), h("small", "Failed logins")),
      h("div.wz-tile.s-critical", { title: "Correlated brute-force rules (multiple failures in a short period, MITRE T1110)" }, h("b", count(t.bruteForce)), h("small", "Brute force")),
      h("div.wz-tile", h("b", count(t.sourceIps)), h("small", "Source IPs")));
    const peak = Math.max(0, ...a.series);
    const overall = a.series.length ? h("div.wz-series", { title: `All agents over the last ${hours}h` }, sparkline(a.series), h("small", `Peak ${count(peak)}/bucket`)) : null;
    const body = t.total ? h("div.wz-auth", tiles, overall, h("ul.wz-list", a.agents.map((g) => h("li", link(L && L.events({ agentId: g.agentId, query: "rule.groups:authentication_failed or rule.groups:authentication_failures", from: `now-${hours}h` }),
      h("span.wz-main",
        h("span.wz-text", g.agentName),
        h("span.wz-meta",
          g.bruteForce ? h("span.wz-crit", `${count(g.bruteForce)} brute force`) : null,
          g.lastSeen ? h("span", Hearth.ago(g.lastSeen)) : null,
          o.showSourceIps ? g.topSourceIps.map((ip) => chip(ip.ip, isPrivateIp(ip.ip) ? "" : "red", `${ip.ip}: ${ip.count} failures`)) : null)),
      sparkline(g.series, ".small"),
      h("b.wz-count", count(g.total))))))) : empty("No failed logins in this period", true);
    return frame(`Auth failures · ${hours}h`, null, null, body);
  }

  const RENDER = { overview, alerts, timeline, top, agents, vulnerabilities, fim, authFailures };

  Hearth.widget("wazuh", {
    render(ctx) {
      const { pending, needsIntegrations, errors, note, put } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      const r = (ctx.data || [])[0];
      if (!r) { put(ctx.el, note("No data yet.")); return; }
      if (!r.data) { put(ctx.el, errors(ctx.data)); return; }
      const o = ctx.options;
      const picked = new Set(o.visibleViews || []);
      let visible = VIEWS.filter(([k]) => picked.has(k));
      if (!visible.length) visible = VIEWS;
      const id = ctx.item.id;
      const want = chosen.get(id) || readView(id) || o.view;
      const view = visible.some(([k]) => k === want) ? want : visible[0][0];
      const L = links(r.data.dashboardUrl);
      const result = r.data.views[view];
      let panel;
      if (!result) panel = h("div.skeleton");
      else if (result.error) panel = h("div.wz-empty.wz-error", icon("shield-off"), h("span", result.error));
      else {
        try { panel = RENDER[view](result.data, o, L, ctx); } catch (e) { console.error(e); panel = note("This tab couldn't be drawn.", "error"); }
      }
      const tabs = visible.length > 1 ? h("nav.wz-tabs.no-drag", { role: "tablist", "aria-label": "Wazuh" }, visible.map(([k, label, ic]) =>
        h("button.wz-tab" + (k === view ? ".on" : ""), {
          type: "button", role: "tab", title: label, "aria-label": label, "aria-selected": String(k === view),
          onclick: () => { chosen.set(id, k); saveView(id, k); this.render(ctx); },
        }, icon(ic)))) : null;
      put(ctx.el, h("div.wazuh", tabs, h("div.wz-panel", panel)));
    },
  });
})();
