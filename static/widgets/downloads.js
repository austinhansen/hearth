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
    const sortKey = o.defaultSort;
    items.sort((a, b) => {
      const va = a[sortKey] ?? 0, vb = b[sortKey] ?? 0;
      const c = typeof va === "string" ? va.localeCompare(vb) : va - vb;
      return o.descendingDefaultSort ? -c : c;
    });
    const act = async (integration, action) => {
      try { await ctx.action({ integrationId: integration.id, action }); } catch (e) { toast(e.message); }
    };
    const totalDown = results.reduce((s, r) => s + (r.data ? r.data.status.rates.down : 0), 0);
    const totalUp = results.reduce((s, r) => s + (r.data ? r.data.status.rates.up || 0 : 0), 0);
    const anyInteract = results.some((r) => r.integration.interact && r.data);
    const allPaused = results.every((r) => !r.data || r.data.status.paused);
    const head = h("header.dl-head",
      h("span", icon("arrowDown"), speed(totalDown)), h("span", icon("arrowUp"), speed(totalUp)),
      h("span.dl-count", `${items.length} item${items.length === 1 ? "" : "s"}`),
      anyInteract ? h("button.button.small", { type: "button", onclick: () => Promise.all(results.filter((r) => r.integration.interact).map((r) => act(r.integration, { action: allPaused ? "resumeQueue" : "pauseQueue" }))) },
        icon(allPaused ? "play" : "pause"), allPaused ? "Resume all" : "Pause all") : null);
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
        h("div.dl-meta",
          cols.has("state") ? h("span", state(i.state)) : null,
          cols.has("progress") ? h("span", `${Math.floor(i.progress * 1000) / 10}%`) : null,
          cols.has("size") ? h("span", bytes(i.size)) : null,
          cols.has("downSpeed") && i.downSpeed ? h("span", icon("arrowDown"), speed(i.downSpeed)) : null,
          cols.has("upSpeed") && i.upSpeed ? h("span", icon("arrowUp"), speed(i.upSpeed)) : null,
          cols.has("ratio") && i.sent !== undefined && i.size ? h("span", `ratio ${(i.sent / i.size).toFixed(2)}`) : null,
          cols.has("category") && i.category ? h("span", i.category.join(", ")) : null,
          cols.has("time") && i.time > 0 ? h("span", duration(i.time) + " left") : null,
          cols.has("added") && i.added ? h("span", Hearth.ago(i.added)) : null));
    });
    Hearth.W.put(ctx.el, h("div.downloads", head, rows.length ? h("ul.dl-list", rows) : note("Nothing downloading.")), errors(results));
  },
});
