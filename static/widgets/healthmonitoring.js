// The "healthMonitoring" widget: system health (NAS and servers) and Proxmox cluster health.
// Ported from Homarr's health-monitoring widget (system-health.tsx, cluster/cluster-health.tsx).
Hearth.widget("healthMonitoring", {
  render(ctx) {
    const { h, bytes, sheet } = Hearth;
    const { pending, errors, note, meter, needsIntegrations, icon } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    Hearth.W.sized(ctx);
    const o = ctx.options;
    const results = ctx.data || [];
    const system = results.filter((r) => r.view === "system");
    const cluster = results.filter((r) => r.view === "cluster");
    const tiny = ctx.item.w <= 1;

    // --- shared bits -------------------------------------------------------------------
    const ring = (pct, label, value, cls = "") => {
      const p = Math.max(0, Math.min(100, pct || 0));
      const c = 2 * Math.PI * 15.5;
      const svg = `<svg viewBox="0 0 36 36"><circle cx="18" cy="18" r="15.5" class="hm-track"/><circle cx="18" cy="18" r="15.5" class="hm-fill" stroke-dasharray="${(p / 100) * c} ${c}"/></svg>`;
      return h("div.hm-ring" + (cls ? "." + cls : ""), { title: label, "aria-label": `${label}: ${value}` },
        h("span.hm-ring-svg", { html: svg }), h("span.hm-ring-value", value), tiny ? null : h("small", label));
    };
    const tone = (pct) => (pct < 40 ? "ok" : pct < 60 ? "warn" : pct < 90 ? "high" : "hot");
    const temp = (c) => (c === null || c === undefined ? "–" : o.fahrenheit ? `${(c * 1.8 + 32).toFixed(1)}°F` : `${Math.round(c * 10) / 10}°C`);
    const uptime = (secs) => {
      let s = Math.floor(secs || 0);
      const mo = Math.floor(s / (30 * 86400)); s -= mo * 30 * 86400;
      const d = Math.floor(s / 86400); s -= d * 86400;
      const hh = Math.floor(s / 3600); s -= hh * 3600;
      const m = Math.floor(s / 60);
      return `Uptime: ${mo} months, ${d} days, ${hh} hours, ${m} minutes`;
    };
    // Sizes may be raw bytes (TrueNAS, Glances) or already formatted by the service.
    const size = (v) => (v !== "" && isFinite(Number(v)) ? bytes(Math.round(Number(v))) : v);

    // --- system ------------------------------------------------------------------------
    const infoList = (d) => {
      const total = d.memUsedInBytes + d.memAvailableInBytes;
      const freePct = total ? Math.round((d.memAvailableInBytes / total) * 100) : 0;
      return h("ul.hm-info",
        h("li", icon("cpu"), `Processor: ${d.cpuModelName}`),
        h("li", icon("server"), `Memory: ${bytes(total)}`),
        h("li", icon("server"), `Available: ${bytes(d.memAvailableInBytes)} (${freePct}%)`),
        h("li", icon("info"), `Version: ${d.version}`),
        h("li", icon("clock"), uptime(d.uptime)),
        d.loadAverage ? h("li", icon("stats"), `Load average: ${d.loadAverage["1min"]}% / ${d.loadAverage["5min"]}% / ${d.loadAverage["15min"]}%`) : null,
        h("li", icon("download"), `${d.availablePkgUpdates} update${d.availablePkgUpdates === 1 ? "" : "s"} available`),
        h("li", icon("refresh"), d.rebootRequired ? "Reboot required" : "No reboot required"));
    };
    const systemPanel = (r) => {
      const d = r.data;
      const total = d.memUsedInBytes + d.memAvailableInBytes;
      const memPct = total ? (d.memUsedInBytes / total) * 100 : 0;
      const attention = d.rebootRequired || d.availablePkgUpdates > 0;
      const info = h("button.icon-button.tiny.hm-info-button.no-drag" + (attention ? (d.rebootRequired ? ".reboot" : ".updates") : ""), {
        type: "button", title: "Information",
        onclick: () => sheet({ title: `${r.integration.name}: information`, body: infoList(d), actions: [{ label: "Close", primary: true }] }),
      }, icon("info"), d.availablePkgUpdates > 0 ? h("b.hm-badge", d.availablePkgUpdates) : null);
      const rings = h("div.hm-rings",
        o.cpu ? ring(d.cpuUtilization, "CPU", `${Math.round(d.cpuUtilization)}%`, tone(d.cpuUtilization)) : null,
        o.cpu && d.cpuTemp !== null && d.cpuTemp !== undefined ? ring(Math.min(100, d.cpuTemp), "CPU temp", temp(d.cpuTemp), d.cpuTemp > 80 ? "hot" : d.cpuTemp > 60 ? "high" : "ok") : null,
        o.memory ? ring(memPct, "Memory", `${Math.round(memPct)}%`, tone(memPct)) : null);
      const disks = o.fileSystem ? (d.disks || []).map((k) => {
        const status = k.healthy === null || k.healthy === undefined ? h("small.hm-na", "N/A")
          : h("span.hm-smart." + (k.healthy ? "ok" : "bad"), { title: k.overallStatus || (k.healthy ? "Healthy" : "Failing") }, icon(k.healthy ? "check" : "x"));
        return h("div.hm-disk",
          h("div.hm-disk-head", h("span.hm-disk-name", icon("disk"), k.deviceName),
            h("span.hm-disk-status", status, k.temperature !== null && k.temperature !== undefined ? h("small", temp(k.temperature)) : null)),
          meter(k.percentage, k.percentage >= 90 ? "hot" : ""),
          h("div.hm-disk-foot", h("small", `Used ${size(k.used)}`), h("small", `${size(k.available)} available`)));
      }) : [];
      return h("section.hm-system", system.length > 1 ? h("h4.hm-title", r.integration.name) : null, info, rings, disks);
    };
    const systemView = () => {
      const ok = system.filter((r) => r.data);
      if (!ok.length) return [note("No health information yet."), errors(system)];
      return [ok.map(systemPanel), errors(system)];
    };

    // --- cluster -----------------------------------------------------------------------
    const sections = new Set(o.visibleClusterSections || []);
    const clusterPanel = (r) => {
      const d = r.data;
      const running = (list) => list.filter((x) => x.isRunning).length;
      const on = d.nodes.filter((n) => n.isRunning);
      const sum = (f) => on.reduce((s, n) => s + f(n), 0);
      const maxCpu = sum((n) => n.cpu.cores);
      const cpuPct = maxCpu ? (sum((n) => n.cpu.utilization * n.cpu.cores) / maxCpu) * 100 : 0;
      const maxMem = sum((n) => n.memory.total);
      const memPct = maxMem ? (sum((n) => n.memory.used) / maxMem) * 100 : 0;
      const up = d.nodes.reduce((m, n) => Math.max(m, n.uptime), 0);
      const pct = (u, t) => (t ? ((u / t) * 100).toFixed(1) : "0.0") + "%";
      const table = (type, list) => h("table.hm-table",
        h("thead", h("tr", h("th", "Name"), tiny ? null : type === "storage" ? h("th", "Node") : [h("th", "CPU"), h("th", "RAM")])),
        h("tbody", [...list].sort((a, b) => a.node.localeCompare(b.node) || a.name.localeCompare(b.name)).map((x) =>
          h("tr", { title: detail(x) },
            h("td", h("span.hm-dot." + (x.isRunning ? "on" : "off")), x.name),
            tiny ? null : x.type === "storage" ? h("td", x.node)
              : [h("td", `${(x.cpu.utilization * 100).toFixed(1)}%`), h("td", pct(x.memory.used, x.memory.total))]))));
      const section = (key, title, ic, list) => {
        if (!sections.has(key)) return null;
        const active = running(list);
        const good = active === list.length || (o.sectionIndicatorRequirement === "any" && active >= 1);
        return h("details.hm-section", { open: key === "node" ? true : null },
          h("summary", icon(ic), h("span", title), h("b.hm-count." + (good ? "ok" : "warn"), `${active} / ${list.length}`)),
          table(key, list));
      };
      return h("section.hm-cluster",
        cluster.length > 1 ? h("h4.hm-title", r.integration.name) : null,
        o.showUptime && !tiny ? h("p.hm-uptime", uptime(up)) : null,
        o.cpu || o.memory ? h("div.hm-rings",
          o.cpu ? ring(cpuPct, "CPU", `${cpuPct.toFixed(1)}%`, cpuPct > 75 ? "high" : "ok") : null,
          o.memory ? ring(memPct, "RAM", `${memPct.toFixed(1)}%`, memPct > 75 ? "high" : "ok") : null) : null,
        section("node", "Nodes", "server", d.nodes),
        section("qemu", "VMs", "app", d.vms),
        section("lxc", "LXCs", "board", d.lxcs),
        section("storage", "Storage", "disk", d.storages));
    };
    const detail = (x) => {
      const status = x.status ? x.status[0].toUpperCase() + x.status.slice(1) : "";
      if (x.type === "storage") {
        return `${x.name} (${status})\nPlugin: ${x.storagePlugin}\n${x.isShared ? "Shared storage" : "Local storage"}\nStorage: ${bytes(x.used)} / ${bytes(x.total)}`;
      }
      return [`${x.name} (${status})`, x.vmId ? `VM ID: ${x.vmId}` : `Node: ${x.node}`, `Cores: ${x.cpu.cores}`,
        `Memory: ${bytes(x.memory.used)} / ${bytes(x.memory.total)}`, `Storage: ${bytes(x.storage.used)} / ${bytes(x.storage.total)}`,
        `Uptime: ${Hearth.duration(x.uptime * 1000)}`, x.haState ? `HA state: ${x.haState}` : null].filter(Boolean).join("\n");
    };
    const clusterView = () => {
      const ok = cluster.filter((r) => r.data);
      if (!ok.length) return [note("No cluster information yet."), errors(cluster)];
      return [ok.map(clusterPanel), errors(cluster)];
    };

    // --- layout ------------------------------------------------------------------------
    if (!cluster.length) return Hearth.W.put(ctx.el, h("div.health-monitoring", systemView()));
    if (!system.length) return Hearth.W.put(ctx.el, h("div.health-monitoring", clusterView()));
    const tabs = o.tabOrder === "cluster-first" ? ["cluster", "system"] : ["system", "cluster"];
    ctx.el._hmTab = ctx.el._hmTab || o.defaultTab || "system";
    const body = h("div.hm-tab-body", ctx.el._hmTab === "cluster" ? clusterView() : systemView());
    const bar = h("div.segmented.hm-tabs.no-drag", tabs.map((t) => h("button" + (ctx.el._hmTab === t ? ".active" : ""), {
      type: "button", onclick: () => { ctx.el._hmTab = t; this.render(ctx); },
    }, t === "system" ? "System" : "Cluster")));
    Hearth.W.put(ctx.el, h("div.health-monitoring", bar, body));
  },
});
