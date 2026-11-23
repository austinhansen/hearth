// The "beszelSystemTable" widget: every Beszel system in a sortable table; a row opens its charts.
(() => {
  // Sort chosen by clicking a header, per item, until the page reloads.
  const sorts = new Map();

  Hearth.widget("beszelSystemTable", {
    render(ctx) {
      const { h, speed } = Hearth;
      const { pending, needsIntegrations, errors, note, put } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      const B = Hearth.beszel;
      const o = ctx.options;
      const { systems, results } = ctx.data;
      if (!systems.length) { put(ctx.el, note("No systems found."), errors(results)); return; }
      const cols = new Set(o.columns || []);
      // Like Homarr, narrow tables keep only the first few chosen columns.
      const width = ctx.el.clientWidth || 800;
      const budget = width < 360 ? 1 : width < 560 ? 2 : width < 760 ? 4 : Infinity;
      const percent = (v) => h("span.bz-pct", h("b", B.pct(v)), B.meter(v));
      const all = [
        ["showCpu", "cpu", "CPU", (s) => percent(s.cpu)],
        ["showMemory", "memory", "Memory", (s) => percent(s.memory)],
        ["showDisk", "disk", "Disk", (s) => B.disk(s)],
        ["showGpu", "gpu", "GPU", (s) => percent(s.gpu)],
        ["showLoadAvg", "loadAvg", "Load avg", (s) => h("span.bz-load", h("i.bz-dot." + (s.loadAvg ? B.loadLevel(s.loadAvg[0], s.cores) : "paused")), B.loadAvg(s.loadAvg))],
        ["showNet", "netBytes", "Net", (s) => speed(s.netBytes)],
        ["showTemp", "temp", "Temp", (s) => B.temp(s.temp, o.fahrenheit)],
        ["showBattery", null, "Bat", (s) => (s.battery ? `${s.battery[0]}%` : "—")],
        ["showServices", "services", "Services", (s) => String(s.services)],
        ["showUptime", "uptime", "Uptime", (s) => B.uptime(s.uptime)],
        ["showAgent", "agentVersion", "Agent", (s) => s.agentVersion],
      ];
      const shown = all.filter(([k]) => cols.has(k)).slice(0, budget);
      const sort = sorts.get(ctx.item.id) || { by: o.sortBy, dir: o.sortDirection };
      const val = (s, k) => (k === "loadAvg" ? (s.loadAvg ? s.loadAvg[0] : 0) : s[k] ?? 0);
      const rows = [...systems].sort((a, b) => {
        const va = val(a, sort.by), vb = val(b, sort.by);
        const c = typeof va === "string" && typeof vb === "string" ? va.localeCompare(vb) : Number(va) - Number(vb);
        return sort.dir === "desc" ? -c : c;
      });
      const th = (key, label) => h("th" + (key ? ".sortable" : ""), {
        onclick: key ? () => { sorts.set(ctx.item.id, { by: key, dir: sort.by === key && sort.dir === "asc" ? "desc" : "asc" }); ctx.refresh(); } : null,
      }, label, sort.by === key ? (sort.dir === "asc" ? " ↑" : " ↓") : "");
      const table = h("table.bz-table",
        h("thead", h("tr", th("name", "System"), shown.map(([, k, l]) => th(k, l)))),
        h("tbody", rows.map((s) => h("tr" + (ctx.editing || !ctx.item.id ? "" : ".clickable"), {
          title: `${s.hostname} · ${s.integrationName}`,
          onclick: ctx.editing || !ctx.item.id ? null : () => B.openSystem(ctx, s),
        }, h("td", h("span.bz-sysname", B.dot(s.status), s.name)), shown.map(([, , , cell]) => h("td", cell(s)))))));
      put(ctx.el, h("div.beszel.bz-table-wrap.no-drag", table), errors(results));
    },
  });
})();
