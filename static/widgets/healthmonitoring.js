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
    // A reading the integration didn't send is null: an empty ring with a dash.
    const known = (v) => v !== null && v !== undefined;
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
    // Used and total memory, when both readings came in.
    const memory = (d) => {
      if (!known(d.memUsedInBytes) || !known(d.memAvailableInBytes)) return null;
      const total = d.memUsedInBytes + d.memAvailableInBytes;
      return total > 0 ? { used: d.memUsedInBytes, available: d.memAvailableInBytes, total } : null;
    };
    const load = (v) => (known(v) ? `${v}%` : "–");
    // As upstream, lines for readings that weren't received are left out.
    const infoList = (d) => {
      const mem = memory(d);
      return h("ul.hm-info",
        h("li", icon("cpu"), `Processor: ${d.cpuModelName}`),
        mem ? h("li", icon("server"), `Memory: ${bytes(mem.total)}`) : null,
        mem ? h("li", icon("server"), `Available: ${bytes(mem.available)} (${Math.round((mem.available / mem.total) * 100)}%)`) : null,
        h("li", icon("info"), `Version: ${d.version}`),
        known(d.uptime) ? h("li", icon("clock"), uptime(d.uptime)) : null,
        d.loadAverage ? h("li", icon("stats"), `Load average: ${load(d.loadAverage["1min"])} / ${load(d.loadAverage["5min"])} / ${load(d.loadAverage["15min"])}`) : null,
        known(d.availablePkgUpdates) ? h("li", icon("download"), `${d.availablePkgUpdates} update${d.availablePkgUpdates === 1 ? "" : "s"} available`) : null,
        known(d.rebootRequired) ? h("li", icon("refresh"), d.rebootRequired ? "Reboot required" : "No reboot required") : null);
    };
    const systemPanel = (r) => {
      const d = r.data;
      const mem = memory(d);
      const memPct = mem ? (mem.used / mem.total) * 100 : null;
      const attention = d.rebootRequired || d.availablePkgUpdates > 0;
      const info = h("button.icon-button.tiny.hm-info-button.no-drag" + (attention ? (d.rebootRequired ? ".reboot" : ".updates") : ""), {
        type: "button", title: "Information",
        onclick: () => sheet({ title: `${r.integration.name}: information`, body: infoList(d), actions: [{ label: "Close", primary: true }] }),
      }, icon("info"), d.availablePkgUpdates > 0 ? h("b.hm-badge", d.availablePkgUpdates) : null);
      const rings = h("div.hm-rings",
        o.cpu ? (known(d.cpuUtilization) ? ring(d.cpuUtilization, "CPU", `${Math.round(d.cpuUtilization)}%`, tone(d.cpuUtilization)) : ring(0, "CPU", "–", "na")) : null,
        o.cpu && d.cpuTemp !== null && d.cpuTemp !== undefined ? ring(Math.min(100, d.cpuTemp), "CPU temp", temp(d.cpuTemp), d.cpuTemp > 80 ? "hot" : d.cpuTemp > 60 ? "high" : "ok") : null,
        o.memory ? (memPct !== null ? ring(memPct, "Memory", `${Math.round(memPct)}%`, tone(memPct)) : ring(0, "Memory", "–", "na")) : null);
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
      const sum = (list, f) => list.reduce((s, n) => s + f(n), 0);
      // Only nodes that reported both figures count towards the cluster totals.
      const cpuNodes = on.filter((n) => known(n.cpu.utilization) && known(n.cpu.cores));
      const memNodes = on.filter((n) => known(n.memory.used) && known(n.memory.total));
      const maxCpu = sum(cpuNodes, (n) => n.cpu.cores);
      const cpuPct = maxCpu ? (sum(cpuNodes, (n) => n.cpu.utilization * n.cpu.cores) / maxCpu) * 100 : 0;
      const maxMem = sum(memNodes, (n) => n.memory.total);
      const memPct = maxMem ? (sum(memNodes, (n) => n.memory.used) / maxMem) * 100 : 0;
      const up = d.nodes.reduce((m, n) => Math.max(m, n.uptime || 0), 0);
      const pct = (u, t) => (known(u) && t ? `${((u / t) * 100).toFixed(1)}%` : "–");
      const table = (type, list) => h("table.hm-table",
        h("thead", h("tr", h("th", "Name"), tiny ? null : type === "storage" ? h("th", "Node") : [h("th", "CPU"), h("th", "RAM")])),
        h("tbody", [...list].sort((a, b) => a.node.localeCompare(b.node) || a.name.localeCompare(b.name)).map((x) =>
          h("tr", { title: detail(x) },
            h("td", h("span.hm-dot." + (x.isRunning ? "on" : "off")), x.name),
            tiny ? null : x.type === "storage" ? h("td", x.node)
              : [h("td", pct(x.cpu.utilization, 1)), h("td", pct(x.memory.used, x.memory.total))]))));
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
    const capacity = (used, total) => (known(used) && known(total) ? `${bytes(used)} / ${bytes(total)}` : "–");
    const detail = (x) => {
      const status = x.status ? x.status[0].toUpperCase() + x.status.slice(1) : "";
      if (x.type === "storage") {
        return [`${x.name} (${status})`, `Plugin: ${x.storagePlugin ?? "–"}`,
          known(x.isShared) ? (x.isShared ? "Shared storage" : "Local storage") : null,
          `Storage: ${capacity(x.used, x.total)}`].filter(Boolean).join("\n");
      }
      return [`${x.name} (${status})`, x.vmId ? `VM ID: ${x.vmId}` : `Node: ${x.node}`, `Cores: ${x.cpu.cores ?? "–"}`,
        `Memory: ${capacity(x.memory.used, x.memory.total)}`, `Storage: ${capacity(x.storage.used, x.storage.total)}`,
        known(x.uptime) ? `Uptime: ${Hearth.duration(x.uptime * 1000)}` : null, x.haState ? `HA state: ${x.haState}` : null].filter(Boolean).join("\n");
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
