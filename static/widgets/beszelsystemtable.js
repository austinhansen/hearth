// The "beszelSystemTable" widget, shown as "System info (table)": Beszel systems and system
// health integrations (Dash., Glances, OpenMediaVault, Synology, TrueNAS, Unraid, ReCasaOS)
// in one sortable table. A Beszel row opens its charts. Rows come ready-made from the server
// (src/widgets/kinds/beszelsystemtable.rs); a value a provider doesn't report is null and
// shows as a dash.
(() => {
  // Sort chosen by clicking a header, per item, until the page reloads.
  const sorts = new Map();
  // The last rows each integration sent, per item, shown as stale while its refresh fails,
  // so one integration failing doesn't blank its systems.
  const lastGood = new Map();

  const DASH = "—";
  const known = (v) => typeof v === "number" && Number.isFinite(v);
  const STATUS = { up: "Up", down: "Down", paused: "Paused", pending: "Pending" };

  /** Rows from every integration, with a failing one's last good rows marked stale. */
  function collect(ctx) {
    const sources = ctx.data.sources || [];
    const memory = ctx.item.id ? (lastGood.get(ctx.item.id) || new Map()) : new Map();
    if (ctx.item.id) lastGood.set(ctx.item.id, memory);
    const rows = [];
    for (const src of sources) {
      const id = src.integration.id;
      if (!src.error) {
        memory.set(id, { rows: src.rows, at: Date.now() });
        rows.push(...src.rows);
        continue;
      }
      const last = memory.get(id);
      rows.push(...(last ? last.rows.map((r) => ({ ...r, staleSince: last.at })) : src.rows));
    }
    return rows;
  }

  /** Homarr's labelDuplicateSystemTableRows: systems that share a name say where they're from. */
  function labelDuplicates(rows, defs) {
    const groups = new Map();
    for (const r of rows) groups.set(r.name, [...(groups.get(r.name) || []), r]);
    const labels = new Map();
    for (const group of groups.values()) {
      if (group.length < 2) continue;
      const count = (list, f) => list.reduce((m, r) => m.set(f(r), (m.get(f(r)) || 0) + 1), new Map());
      const sources = count(group, (r) => r.integrationName);
      for (const r of group) {
        let label = r.integrationName;
        if (sources.get(label) > 1) {
          label += ` · ${(defs[r.integrationKind] || {}).name || r.integrationKind}`;
          if (r.hostname && r.hostname !== r.name) label += ` · ${r.hostname}`;
        }
        labels.set(r.rowKey, label);
      }
      const details = count(group, (r) => labels.get(r.rowKey));
      for (const r of group) if (details.get(labels.get(r.rowKey)) > 1) labels.set(r.rowKey, `${labels.get(r.rowKey)} · ${r.rowKey}`);
    }
    return rows.map((r) => (labels.has(r.rowKey) ? { ...r, sourceLabel: labels.get(r.rowKey) } : r));
  }

  const time = (ms) => new Date(ms).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  const pocketbaseDate = (s) => { const d = new Date(String(s || "").replace(" ", "T")); return isNaN(d) ? null : d; };

  /** What the row's status dot and label say: [dot class, label, detail]. */
  function status(r) {
    // Set by another view of these rows (Health monitoring's table, …).
    if (r.statusLabel) return [r.statusDot || "up", r.statusLabel, r.statusDetail || ""];
    if (r.staleSince) return ["paused", "Stale", `Last known reading · ${time(r.staleSince)}`];
    if (r.unavailable) return ["down", "Unavailable", ""];
    if (!r.beszel) return ["up", "Available", ""];
    const label = STATUS[r.status] || r.status || "Unknown";
    const seen = r.status !== "up" && pocketbaseDate(r.statusUpdatedAt);
    return [r.status || "pending", label, seen ? `Last seen ${seen.toLocaleString()}` : ""];
  }

  // A load average as a share of the CPU, so different providers sort on one scale.
  const capacity = (r) => r.threads || r.cores;
  function loadSortValue(r) {
    const v = r.loadAvg ? r.loadAvg[0] : null;
    if (!known(v)) return null;
    if (r.loadUnit === "percent") return v;
    return r.loadUnit === "load" && capacity(r) > 0 ? (v / capacity(r)) * 100 : null;
  }
  function loadLevel(r) {
    const v = r.loadAvg ? r.loadAvg[0] : null;
    if (!known(v)) return "paused";
    if (r.loadUnit === "percent") return Hearth.beszel.level(v);
    return r.loadUnit === "load" && capacity(r) > 0 ? Hearth.beszel.loadLevel(v, capacity(r)) : "paused";
  }
  const formatLoad = (r) => (!r.loadAvg || r.loadUnit === "none" ? DASH
    : r.loadAvg.map((v) => (!known(v) ? DASH : r.loadUnit === "percent" ? `${v.toFixed(1)}%` : v.toFixed(2))).join(" "));

  /** Sort keys read from a row; unknown values are null and go last either way. */
  function sortValue(r, by) {
    if (by === "loadAvg") return loadSortValue(r);
    const v = r[by];
    if (typeof v === "string") return v === "" ? null : v;
    return known(v) ? v : null;
  }

  /** The table of `rows` for an item, with the columns, sort and layout options in `o`
   *  ({ columns, fahrenheit, sortBy, sortDirection }; the layout is read from ctx.options).
   *  `open(row)`, when given, is what clicking a row does; otherwise Beszel rows open their
   *  charts. Shared with the Health monitoring widget's table layout. */
  function systemTable(ctx, rows, o, open = null) {
    const { h, speed } = Hearth;
    const B = Hearth.beszel;
    const cols = new Set(o.columns || []);
    // Like Homarr, narrow tables keep only the first few chosen columns.
    const width = ctx.el.clientWidth || 800;
    const budget = width < 360 ? 1 : width < 560 ? 2 : width < 760 ? 4 : Infinity;
    const dash = () => h("span.si-na", { title: "Unavailable" }, DASH);
    const percent = (v, title) => (known(v) ? h("span.bz-pct", { title }, h("b", B.pct(v)), B.meter(v)) : dash());
    const disk = (s) => (!known(s.disk) ? dash() : s.beszel ? B.disk(s) : percent(s.disk, s.diskName ? `${s.diskName}: ${B.pct(s.disk)}` : undefined));
    const load = (s) => (!s.loadAvg || s.loadUnit === "none" ? dash()
      : h("span.bz-load", { title: s.loadUnit === "percent" ? "Average CPU · 1 / 5 / 15 min" : "Load average · 1 / 5 / 15 min" },
        h("i.bz-dot." + loadLevel(s)), formatLoad(s)));
    // [option, column key, sort key, label, cell, Homarr's default width]
    const all = [
      ["showCpu", "cpu", "cpu", "CPU", (s) => percent(s.cpu), 140],
      ["showMemory", "memory", "memory", "Memory", (s) => percent(s.memory), 140],
      ["showDisk", "disk", "disk", "Disk", disk, 160],
      ["showGpu", "gpu", "gpu", "GPU", (s) => percent(s.gpu), 140],
      ["showLoadAvg", "loadAvg", "loadAvg", "Load avg", load, 100],
      ["showNet", "netBytes", "netBytes", "Net", (s) => (known(s.netBytes) ? speed(s.netBytes) : dash()), 100],
      ["showTemp", "temp", "temp", "Temp", (s) => (known(s.temp) ? B.temp(s.temp, o.fahrenheit) : dash()), 80],
      ["showBattery", "battery", null, "Bat", (s) => (s.battery ? `${s.battery[0]}%` : dash()), 70],
      ["showServices", "services", "services", "Services", (s) => (known(s.services) ? String(s.services) : dash()), 80],
      ["showUptime", "uptime", "uptime", "Uptime", (s) => (known(s.uptime) ? B.uptime(s.uptime) : dash()), 90],
      ["showAgent", "agentVersion", "agentVersion", "Agent", (s) => s.agentVersion || dash(), 90],
    ];
    const opens = (s) => !ctx.editing && !!ctx.item.id && (open ? true : s.beszel);
    const openRow = (s) => (open ? open(s) : B.openSystem(ctx, s));
    const nameCell = (s) => {
      const [dot, label, detail] = status(s);
      const body = [
        h("span.bz-dot." + dot, { title: label }),
        h("span.si-name", s.name, s.sourceLabel ? h("small.si-source", s.sourceLabel) : null),
        h("span.sr", ` · ${label}${detail ? ` · ${detail}` : ""}`),
      ];
      if (!opens(s)) return h("span.bz-sysname", body);
      return h("button.bz-sysname.si-open", {
        type: "button",
        title: open ? `Details for ${s.name}` : `Open charts for ${s.name}`,
        onclick: (e) => { e.stopPropagation(); openRow(s); },
      }, body);
    };
    const nameCol = { key: "name", sort: "name", label: "System", width: 160, cell: nameCell };
    const chosen = all.filter(([opt]) => cols.has(opt)).map(([, key, sortKey, label, cell, w]) => ({ key, sort: sortKey, label, cell, width: w }));
    // Homarr's column keys, so a layout saved there reads the same here.
    const layout = Hearth.tableLayout(ctx, ["name", "integrationName", "hostname", "osName", "cpuModel", "cores", "memoryTotal", ...all.map(([, key]) => key)]);
    let left = budget;
    const shown = layout.arrange([nameCol, ...chosen]).filter((c) => c.key === "name" || left-- > 0);
    const sort = sorts.get(ctx.item.id) || { by: o.sortBy, dir: o.sortDirection };
    const sorted = [...rows].sort((a, b) => {
      const va = sortValue(a, sort.by), vb = sortValue(b, sort.by);
      if (va === null || vb === null) return (va === null) - (vb === null);
      const c = typeof va === "string" && typeof vb === "string" ? va.localeCompare(vb) : Number(va) - Number(vb);
      return sort.dir === "desc" ? -c : c;
    });
    const resort = (by) => { sorts.set(ctx.item.id, { by, dir: sort.by === by && sort.dir === "asc" ? "desc" : "asc" }); ctx.refresh(); };
    const th = ({ key, sort: by, label }) => {
      const active = by && sort.by === by;
      return h("th" + (by ? ".sortable" : ""), {
        data: { col: key },
        tabindex: by ? "0" : null,
        "aria-sort": active ? (sort.dir === "asc" ? "ascending" : "descending") : null,
        title: by ? `Sort by ${label}` : null,
        onclick: by ? () => resort(by) : null,
        onkeydown: by ? (e) => { if (e.target === e.currentTarget && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); resort(by); } } : null,
      }, label, active ? (sort.dir === "asc" ? " ↑" : " ↓") : "", key === "name" ? layout.settingsButton(shown) : null);
    };
    const table = h("table.bz-table",
      h("thead", h("tr", shown.map(th))),
      h("tbody", sorted.map((s) => h("tr" + (opens(s) ? ".clickable" : "") + (s.staleSince || s.unavailable ? ".si-dim" : ""), {
        title: [s.name, status(s)[1], s.sourceLabel, status(s)[2], s.beszel ? `${s.hostname} · ${s.integrationName}` : s.cpuModel].filter(Boolean).join(" · "),
        onclick: opens(s) ? () => openRow(s) : null,
      }, shown.map((c) => h("td", c.cell(s)))))));
    layout.attach(table, shown);
    return h("div.beszel.bz-table-wrap.no-drag", table);
  }
  Hearth.systemTable = systemTable;

  Hearth.widget("beszelSystemTable", {
    render(ctx) {
      const { pending, needsIntegrations, errors, note, put } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      const o = ctx.options;
      const sources = ctx.data.sources || [];
      const rows = labelDuplicates(collect(ctx), ctx.integrationDefs || {})
        .filter((r) => o.statusFilter === "all" || !o.statusFilter || r.status === o.statusFilter);
      if (!rows.length) { put(ctx.el, note("No systems found."), errors(sources)); return; }
      put(ctx.el, systemTable(ctx, rows, o), errors(sources));
    },
  });
})();
