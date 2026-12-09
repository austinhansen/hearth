// The "downloads" widget: torrents and usenet jobs across clients, with controls.
Hearth.widget("downloads", {
  render(ctx) {
    const { h, bytes, speed, duration, icon, toast } = Hearth;
    const { pending, errors, note, meter, needsIntegrations } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const o = ctx.options;
    const cols = new Set(o.columns || []);
    const results = ctx.data || [];
    const items = results.flatMap((r) => (r.data ? r.data.items.map((i) => ({ ...i, integration: r.integration })) : []));
    // Each client's list arrives filtered, sorted and limited by the server; this merges them
    // with the same keys (unknown time left last).
    const sortKey = o.defaultSort;
    const keyOf = (i) => {
      if (sortKey === "ratio") return i.sent !== undefined && i.size ? i.sent / i.size : 0;
      if (sortKey === "received") return i.received ?? i.size * i.progress;
      if (sortKey === "time" && !i.time) return Infinity;
      return i[sortKey] ?? 0;
    };
    items.sort((a, b) => {
      const va = keyOf(a), vb = keyOf(b);
      const c = typeof va === "string" ? va.localeCompare(vb) : va === vb ? 0 : va < vb ? -1 : 1;
      return o.descendingDefaultSort ? -c : c;
    });
    const act = async (integration, action) => {
      try { await ctx.action({ integrationId: integration.id, action }); } catch (e) { toast(e.message); }
    };
    const totalDown = results.reduce((s, r) => s + (r.data ? r.data.status.rates.down : 0), 0);
    const totalUp = results.reduce((s, r) => s + (r.data ? r.data.status.rates.up || 0 : 0), 0);
    // Share ratio across torrent clients (the server applies the category filter if asked).
    const traffic = results.reduce((t, r) => (r.data && r.data.status.totalDown !== undefined
      ? { up: t.up + r.data.status.totalUp, down: t.down + r.data.status.totalDown } : t), { up: 0, down: 0 });
    const anyInteract = results.some((r) => r.integration.interact && r.data);
    const allPaused = results.every((r) => !r.data || r.data.status.paused);
    const head = h("header.dl-head",
      h("span", icon("arrowDown"), speed(totalDown)), h("span", icon("arrowUp"), speed(totalUp)),
      traffic.down > 0 ? h("span.dl-ratio", { title: "Share ratio" }, `ratio ${(traffic.up / traffic.down).toFixed(2)}`) : null,
      h("span.dl-count", `${items.length} item${items.length === 1 ? "" : "s"}`),
      anyInteract ? h("button.button.small", { type: "button", onclick: () => Promise.all(results.filter((r) => r.integration.interact).map((r) => act(r.integration, { action: allPaused ? "resumeQueue" : "pauseQueue" }))) },
        icon(allPaused ? "play" : "pause"), allPaused ? "Resume all" : "Pause all") : null);
    // Hearth shows downloads as a list, not Homarr's table, so there's nothing to drag or size;
    // a column order saved in Homarr (or through the API) still orders each row's details.
    const layout = Hearth.tableLayout(ctx, ["name", "progress", "size", "downSpeed", "upSpeed", "time", "state", "added", "ratio", "received", "sent", "category", "integration", "index", "type", "actions"]);
    const DETAILS = [
      { key: "state", cell: (i) => h("span", state(i.state)) },
      { key: "progress", cell: (i) => h("span", `${Math.floor(i.progress * 1000) / 10}%`) },
      { key: "size", cell: (i) => h("span", bytes(i.size)) },
      { key: "downSpeed", cell: (i) => (i.downSpeed ? h("span", icon("arrowDown"), speed(i.downSpeed)) : null) },
      { key: "upSpeed", cell: (i) => (i.upSpeed ? h("span", icon("arrowUp"), speed(i.upSpeed)) : null) },
      { key: "ratio", cell: (i) => (i.sent !== undefined && i.size ? h("span", `ratio ${(i.sent / i.size).toFixed(2)}`) : null) },
      { key: "type", cell: (i) => h("span", ({ torrent: "Torrent", usenet: "Usenet", miscellaneous: "HTTP" })[i.type] || i.type) },
      { key: "category", cell: (i) => (i.category ? h("span", i.category.join(", ")) : null) },
      { key: "time", cell: (i) => (i.time > 0 ? h("span", duration(i.time) + " left") : null) },
      { key: "added", cell: (i) => (i.added ? h("span", Hearth.ago(i.added)) : null) },
    ];
    const details = layout.arrange(DETAILS.filter((d) => cols.has(d.key)));
    const state = (s) => ({ leeching: "Downloading", seeding: "Seeding", stalled: "Stalled", paused: "Paused", downloading: "Downloading", queued: "Queued", completed: "Done", failed: "Failed", processing: "Processing" })[s] || "Unknown";
    const rows = items.map((i) => {
      const paused = i.state === "paused";
      return h("li.dl-item." + i.state,
        h("div.dl-line",
          cols.has("integration") && results.length > 1 ? h("small.dl-client", i.integration.name) : null,
          h("span.dl-name", { title: i.name }, i.name),
          cols.has("actions") && i.integration.interact ? h("span.dl-actions.no-drag",
            h("button.icon-button.tiny", { type: "button", title: paused ? "Resume" : "Pause", onclick: () => act(i.integration, { action: paused ? "resumeItem" : "pauseItem", id: i.id }) }, icon(paused ? "play" : "pause")),
            h("button.icon-button.tiny", { type: "button", title: "Remove (keeps files)", onclick: () => act(i.integration, { action: "deleteItem", id: i.id, fromDisk: false }) }, icon("x"))) : null),
        cols.has("progress") ? meter(i.progress * 100, i.state) : null,
        h("div.dl-meta", details.map((d) => d.cell(i))));
    });
    Hearth.W.put(ctx.el, h("div.downloads", head, rows.length ? h("ul.dl-list", rows) : note("Nothing downloading.")), errors(results));
  },
});
