// The "mediaTranscoding" widget: Tdarr workers, queue and statistics.
// Ported from Homarr's media-transcoding widget (component.tsx and panels/).
Hearth.widget("mediaTranscoding", {
  render(ctx) {
    const { h, bytes, num } = Hearth;
    const { pending, errors, note, meter, needsIntegrations, icon } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const results = ctx.data || [];
    const r = results.find((x) => x.data);
    if (!r) return Hearth.W.put(ctx.el, errors(results) || note("No transcoding information yet."));
    const d = r.data;
    const el = ctx.el;
    el._mtView = el._mtView || ctx.options.defaultView || "statistics";
    const pageSize = Math.max(1, Math.min(30, Number(ctx.options.queuePageSize) || 10));
    const loaded = d.queue.array.length;
    const pages = Math.max(1, Math.ceil(Math.min(d.queue.totalCount, loaded) / pageSize));
    el._mtPage = Math.min(el._mtPage || 1, pages);
    const rerender = () => this.render(ctx);
    const fileName = (p) => p.split("\\").pop().split("/").pop() || p;
    const kindIcon = (type) => h("span.mt-kind", { title: type === "transcode" ? "Transcode" : "Health check" }, type === "transcode" ? icon("refresh") : icon("check"));
    // Tdarr pies, drawn as a donut of its segments.
    const COLORS = ["#4fd1e0", "#c084fc", "#9ca3af", "#fb923c", "#f472b6"];
    const donut = (items, label) => {
      const total = items.reduce((s, i) => s + i.value, 0);
      const c = 2 * Math.PI * 14;
      let at = 0;
      const arcs = total > 0 ? items.map((i, n) => {
        const len = (i.value / total) * c;
        const arc = `<circle cx="18" cy="18" r="14" stroke="${COLORS[n % COLORS.length]}" stroke-dasharray="${len} ${c - len}" stroke-dashoffset="${-at}"><title>${Hearth.esc(i.name)}: ${i.value}</title></circle>`;
        at += len;
        return arc;
      }).join("") : "";
      return h("figure.mt-pie", { title: items.map((i) => `${i.name}: ${i.value}`).join("\n") },
        h("figcaption", label), h("span.mt-pie-svg", { html: `<svg viewBox="0 0 36 36"><circle cx="18" cy="18" r="14" class="mt-track"/>${arcs}</svg>` }));
    };

    const statistics = () => {
      const s = d.statistics;
      if (!(s.totalFileCount > 0)) return note("Empty");
      const item = (ic, label, value) => h("span.mt-stat", { title: label }, icon(ic), h("b", value));
      return h("div.mt-stats",
        h("div.mt-stat-row",
          item("refresh", "Transcodes", num(s.totalTranscodeCount)),
          item("check", "Health checks", num(s.totalHealthCheckCount)),
          item("notes", "Files", num(s.totalFileCount)),
          item("disk", "Saved space", bytes(Math.floor(s.totalSavedSpace)))),
        h("div.mt-pies",
          donut(s.transcodeStatus, "Transcodes"), donut(s.healthCheckStatus, "Health checks"),
          donut(s.videoCodecs, "Codecs"), donut(s.videoContainers, "Containers"), donut(s.videoResolutions, "Resolutions")));
    };
    const workers = () => {
      if (!d.workers.length) return note("Empty");
      const tiny = ctx.item.w <= 1;
      return h("table.mt-table",
        h("thead", h("tr", h("th", "File"), h("th", "ETA"), h("th", "Progress"))),
        h("tbody", d.workers.map((w) => h("tr",
          h("td", h("span.mt-file", kindIcon(w.jobType), h("span", { title: w.filePath }, fileName(w.filePath)))),
          h("td.mt-nowrap", w.ETA.startsWith("0:") ? w.ETA.slice(2) : w.ETA),
          h("td", h("span.mt-progress", tiny ? null : [h("small", w.step), meter(w.percentage)], h("small", `${Math.round(w.percentage)}%`)))))));
    };
    const queue = () => {
      const start = (el._mtPage - 1) * pageSize;
      const rows = d.queue.array.slice(start, start + pageSize);
      if (!rows.length) return note("Empty");
      return h("table.mt-table",
        h("thead", h("tr", h("th", "File"), h("th", "Size"))),
        h("tbody", rows.map((i) => h("tr",
          h("td", h("span.mt-file", kindIcon(i.type), h("span", { title: i.filePath }, fileName(i.filePath)))),
          h("td.mt-nowrap", bytes(i.fileSize))))));
    };

    const s = d.statistics;
    const healthTone = s.failedHealthCheckCount ? "bad" : s.stagedHealthCheckCount ? "warn" : "ok";
    const health = h("span.mt-health." + healthTone, {
      title: `Health check\nQueued: ${s.stagedHealthCheckCount}\nHealthy: ${s.totalHealthCheckCount}\nUnhealthy: ${s.failedHealthCheckCount}`,
    }, icon("check"));
    const views = [["workers", "Workers", "cpu"], ["queue", "Queue", "inbox"], ["statistics", "Statistics", "stats"]];
    const tabs = h("div.segmented.mt-tabs.no-drag", views.map(([v, label, ic]) => h("button" + (el._mtView === v ? ".active" : ""), {
      type: "button", title: label, "aria-pressed": el._mtView === v ? "true" : "false",
      onclick: () => { el._mtView = v; rerender(); },
    }, icon(ic), ctx.item.w > 2 ? label : null)));
    const pager = el._mtView === "queue" && pages > 1 ? h("span.mt-pager.no-drag",
      h("button.icon-button.tiny", { type: "button", title: "Previous page", disabled: el._mtPage <= 1, onclick: () => { el._mtPage--; rerender(); } }, icon("chevron-left")),
      h("small", `${start1()}-${Math.min(el._mtPage * pageSize, loaded)} of ${num(d.queue.totalCount)}`),
      h("button.icon-button.tiny", { type: "button", title: "Next page", disabled: el._mtPage >= pages, onclick: () => { el._mtPage++; rerender(); } }, icon("chevron"))) : null;
    function start1() { return (el._mtPage - 1) * pageSize + 1; }
    const body = el._mtView === "workers" ? workers() : el._mtView === "queue" ? queue() : statistics();
    Hearth.W.put(ctx.el, h("div.media-transcoding", h("div.mt-body", body), h("footer.mt-foot", tabs, pager, health)), errors(results));
  },
});
