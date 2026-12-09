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
      // [option, column key, sort key, label, cell, Homarr's default width]
      const all = [
        ["showCpu", "cpu", "cpu", "CPU", (s) => percent(s.cpu), 140],
        ["showMemory", "memory", "memory", "Memory", (s) => percent(s.memory), 140],
        ["showDisk", "disk", "disk", "Disk", (s) => B.disk(s), 160],
        ["showGpu", "gpu", "gpu", "GPU", (s) => percent(s.gpu), 140],
        ["showLoadAvg", "loadAvg", "loadAvg", "Load avg", (s) => h("span.bz-load", h("i.bz-dot." + (s.loadAvg ? B.loadLevel(s.loadAvg[0], s.cores) : "paused")), B.loadAvg(s.loadAvg)), 100],
        ["showNet", "netBytes", "netBytes", "Net", (s) => speed(s.netBytes), 100],
        ["showTemp", "temp", "temp", "Temp", (s) => B.temp(s.temp, o.fahrenheit), 80],
        ["showBattery", "battery", null, "Bat", (s) => (s.battery ? `${s.battery[0]}%` : "—"), 70],
        ["showServices", "services", "services", "Services", (s) => String(s.services), 80],
        ["showUptime", "uptime", "uptime", "Uptime", (s) => B.uptime(s.uptime), 90],
        ["showAgent", "agentVersion", "agentVersion", "Agent", (s) => s.agentVersion, 90],
      ];
      const nameCol = { key: "name", sort: "name", label: "System", width: 160, cell: (s) => h("span.bz-sysname", B.dot(s.status), s.name) };
      const chosen = all.filter(([opt]) => cols.has(opt)).map(([, key, sortKey, label, cell, w]) => ({ key, sort: sortKey, label, cell, width: w }));
      // Homarr's column keys, so a layout saved there reads the same here.
      const layout = Hearth.tableLayout(ctx, ["name", "integrationName", "hostname", "osName", "cpuModel", "cores", "memoryTotal", ...all.map(([, key]) => key)]);
      let left = budget;
      const shown = layout.arrange([nameCol, ...chosen]).filter((c) => c.key === "name" || left-- > 0);
      const sort = sorts.get(ctx.item.id) || { by: o.sortBy, dir: o.sortDirection };
      const val = (s, k) => (k === "loadAvg" ? (s.loadAvg ? s.loadAvg[0] : 0) : s[k] ?? 0);
      const rows = [...systems].sort((a, b) => {
        const va = val(a, sort.by), vb = val(b, sort.by);
        const c = typeof va === "string" && typeof vb === "string" ? va.localeCompare(vb) : Number(va) - Number(vb);
        return sort.dir === "desc" ? -c : c;
      });
      const th = ({ key, sort: by, label }) => h("th" + (by ? ".sortable" : ""), {
        data: { col: key },
        onclick: by ? () => { sorts.set(ctx.item.id, { by, dir: sort.by === by && sort.dir === "asc" ? "desc" : "asc" }); ctx.refresh(); } : null,
      }, label, by && sort.by === by ? (sort.dir === "asc" ? " ↑" : " ↓") : "");
      const table = h("table.bz-table",
        h("thead", h("tr", shown.map(th))),
        h("tbody", rows.map((s) => h("tr" + (ctx.editing || !ctx.item.id ? "" : ".clickable"), {
          title: `${s.hostname} · ${s.integrationName}`,
          onclick: ctx.editing || !ctx.item.id ? null : () => B.openSystem(ctx, s),
        }, shown.map((c) => h("td", c.cell(s)))))));
      layout.attach(table, shown);
      put(ctx.el, h("div.beszel.bz-table-wrap.no-drag", table), errors(results));
    },
  });
})();
