// The "dockerContainers" widget: containers with state, CPU and memory, and start, stop,
// restart and remove for administrators. Ported from Homarr's docker widget.
Hearth.widget("dockerContainers", {
  render(ctx) {
    const { h, bytes, toast, confirmButton, iconImg } = Hearth;
    const { pending, note, icon } = Hearth.W;
    if (pending(ctx)) return;
    const d = ctx.data || {};
    if (!d.admin) return Hearth.W.put(ctx.el, note("Only administrators can see Docker containers."));
    if (d.unavailable) return Hearth.W.put(ctx.el, h("div.docker-unavailable", icon("server"), note(d.unavailable)));
    const o = ctx.options;
    const el = ctx.el;
    const cols = new Set(o.columns || []);

    // Homarr's matchesContainerFilter.
    const matches = (name) => {
      const filters = o.containerFilter || [];
      if (!filters.length) return true;
      const cand = o.filterCaseSensitive ? name : name.toLowerCase();
      const hit = filters.some((f) => {
        const pat = o.filterCaseSensitive ? f : f.toLowerCase();
        if (!o.filterAllowWildcards || !pat.includes("*")) return cand === pat;
        const parts = pat.split("*");
        const first = parts[0] || "";
        if (!cand.startsWith(first)) return false;
        let at = first.length;
        for (const p of parts.slice(1, -1)) {
          const i = cand.indexOf(p, at);
          if (i === -1) return false;
          at = i + p.length;
        }
        const last = parts[parts.length - 1] || "";
        return cand.endsWith(last) && cand.length - last.length >= at;
      });
      return o.filterIsWhitelist === hit;
    };

    el._dkSort = el._dkSort || { key: o.defaultSort || "name", desc: !!o.descendingDefaultSort };
    el._dkSel = el._dkSel || new Set();
    el._dkSearch = el._dkSearch || "";
    const sort = el._dkSort;
    let list = (d.containers || []).filter((c) => matches(c.name));
    const total = list.length;
    if (el._dkSearch) list = list.filter((c) => c.name.toLowerCase().includes(el._dkSearch.toLowerCase()));
    // Health sorts by urgency: unhealthy first, unknown last.
    const HEALTH_RANK = { unhealthy: 0, starting: 1, healthy: 2, none: 3 };
    const sortValue = (c) => (sort.key === "health" ? HEALTH_RANK[c.health] ?? 4 : c[sort.key] ?? "");
    list.sort((a, b) => {
      const va = sortValue(a), vb = sortValue(b);
      const r = typeof va === "number" ? va - vb : String(va).localeCompare(String(vb));
      return sort.desc ? -r : r;
    });
    const ids = new Set((d.containers || []).map((c) => c.id));
    for (const id of [...el._dkSel]) if (!ids.has(id)) el._dkSel.delete(id);
    const rerender = () => this.render(ctx);

    const STATE = { created: "Created", running: "Running", paused: "Paused", restarting: "Restarting", exited: "Exited", removing: "Removing", dead: "Dead" };
    const HEALTH = { none: "No health check", starting: "Starting", healthy: "Healthy", unhealthy: "Unhealthy" };
    const healthCell = (c, running) => {
      if (!running) return h("td.dk-dim", "—");
      if (!c.health) return h("td.dk-dim", "Unavailable");
      return h("td", h("span.dk-health." + c.health, HEALTH[c.health]));
    };
    const run = async (action, targets) => {
      try {
        await ctx.action({ action, ids: targets });
        if (action === "remove") targets.forEach((id) => el._dkSel.delete(id));
      } catch (e) { toast(e.message); }
    };
    const sortable = (key, label) => o.enableRowSorting
      ? h("th", h("button.dk-sort.no-drag", { type: "button", onclick: () => { el._dkSort = { key, desc: sort.key === key ? !sort.desc : false }; rerender(); } },
        label, sort.key === key ? (sort.desc ? " ↓" : " ↑") : ""))
      : h("th", label);

    const selected = [...el._dkSel];
    const toolbar = cols.has("actions") ? h("div.dk-toolbar.no-drag",
      h("input.dk-search", { type: "search", placeholder: `Search ${total} containers`, value: el._dkSearch,
        oninput: (e) => { el._dkSearch = e.target.value; const pos = e.target.selectionStart; rerender(); const i = el.querySelector(".dk-search"); if (i) { i.focus(); i.setSelectionRange(pos, pos); } } }),
      selected.length ? h("span.dk-bulk",
        h("small", `${selected.length} of ${total} selected`),
        h("button.icon-button.tiny", { type: "button", title: "Start", onclick: () => run("start", selected) }, icon("play")),
        h("button.icon-button.tiny", { type: "button", title: "Stop", onclick: () => run("stop", selected) }, icon("pause")),
        h("button.icon-button.tiny", { type: "button", title: "Restart", onclick: () => run("restart", selected) }, icon("refresh")),
        confirmButton("Remove", `Remove ${selected.length}?`, () => run("remove", selected), "button small danger")) : null) : null;

    const allSel = list.length > 0 && list.every((c) => el._dkSel.has(c.id));
    // Columns people can move and resize; widths are Homarr's defaults.
    const COLUMNS = [
      { key: "name", width: 180, th: () => sortable("name", "Name"),
        td: (c) => h("td", h("span.dk-name", { title: `${c.image}\n${c.status || ""}` }, iconImg(c.iconUrl, c.name, "tiny"), h("span", c.name))) },
      { key: "state", width: 80, th: () => sortable("state", "State"), td: (c) => h("td", h("span.dk-state." + c.state, STATE[c.state] || c.state)) },
      { key: "health", width: 134, th: () => sortable("health", "Health check"), td: healthCell },
      { key: "host", width: 100, th: () => h("th", "Host"), td: (c) => h("td.dk-dim", c.host) },
      { key: "cpuUsage", width: 64, th: () => sortable("cpuUsage", "CPU"), td: (c, running) => h("td.dk-num", running ? `${c.cpuUsage.toFixed(2)}%` : "–") },
      { key: "memoryUsage", width: 80, th: () => sortable("memoryUsage", "Memory"), td: (c, running) => h("td.dk-num", running ? bytes(c.memoryUsage) : "–") },
      { key: "actions", width: 60, th: () => h("th", { "aria-label": "Actions" }), td: (c, running) => h("td.dk-actions.no-drag",
        h("button.icon-button.tiny", { type: "button", title: running ? "Stop" : "Start", onclick: () => run(running ? "stop" : "start", [c.id]) }, icon(running ? "pause" : "play")),
        h("button.icon-button.tiny", { type: "button", title: "Restart", onclick: () => run("restart", [c.id]) }, icon("refresh"))) },
    ];
    // The selection boxes stay first, outside the layout.
    const layout = Hearth.tableLayout(ctx, COLUMNS.map((c) => c.key));
    const shown = layout.arrange(COLUMNS.filter((c) => cols.has(c.key)));
    const head = h("tr",
      cols.has("actions") ? h("th.dk-check", h("input.no-drag", { type: "checkbox", checked: allSel, title: "Select all",
        onchange: (e) => { list.forEach((c) => (e.target.checked ? el._dkSel.add(c.id) : el._dkSel.delete(c.id))); rerender(); } })) : null,
      shown.map((col) => { const th = col.th(); th.dataset.col = col.key; return th; }));
    const rows = list.map((c) => {
      const running = c.state === "running";
      return h("tr",
        cols.has("actions") ? h("td.dk-check", h("input.no-drag", { type: "checkbox", checked: el._dkSel.has(c.id),
          onchange: (e) => { e.target.checked ? el._dkSel.add(c.id) : el._dkSel.delete(c.id); rerender(); } })) : null,
        shown.map((col) => col.td(c, running)));
    });
    const running = list.filter((c) => c.state === "running");
    const foot = h("footer.dk-foot",
      h("small", `Total ${total} containers`),
      cols.has("cpuUsage") ? h("small", `Total CPU: ${running.reduce((s, c) => s + c.cpuUsage, 0).toFixed(2)}%`) : null,
      cols.has("memoryUsage") ? h("small", `Total Mem: ${bytes(running.reduce((s, c) => s + c.memoryUsage, 0))}`) : null);
    const table = h("table.dk-table", h("thead", head), h("tbody", rows));
    layout.attach(table, shown);
    Hearth.W.put(ctx.el, h("div.docker-containers", toolbar,
      rows.length ? h("div.dk-scroll", table) : note("No containers found"), foot));
  },
});
