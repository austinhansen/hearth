// The "umami" widget: visitors, page views and events from Umami, as a chart or a top list.
(() => {
  const FRAMES = { today: "Today", "24h": "Last 24 hours", "7d": "Last 7 days", "30d": "Last 30 days", month: "This month", lastMonth: "Last month" };
  const COLORS = ["#4dabf7", "#ff922b", "#51cf66", "#ff6b6b", "#9775fa", "#20c997", "#fcc419", "#f06595"];
  const SVG = "http://www.w3.org/2000/svg";

  /** "YYYY-MM-DD HH:MM:SS" is UTC from self-hosted Umami; Umami Cloud sends ISO 8601. */
  const parse = (s) => new Date(s.includes("T") ? s : `${s.replace(" ", "T")}Z`);
  const xLabel = (s, frame) => {
    const d = parse(s);
    if (isNaN(d)) return s;
    return frame === "today" || frame === "24h"
      ? d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", hourCycle: "h23" })
      : d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
  };
  const duration = (secs) => {
    if (!secs) return "0s";
    const m = Math.floor(secs / 60), s = Math.round(secs % 60);
    return m ? `${m}m ${s}s` : `${s}s`;
  };

  /** Bars per label: `series` is [{ name, color, values }]. Overlay draws them on top of each other. */
  function bars(labels, series, { overlay, showX }) {
    const { h } = Hearth;
    const max = Math.max(1, ...series.flatMap((s) => s.values));
    const cols = labels.map((label, i) => h("div.umami-col", { title: [label, ...series.map((s) => `${s.name}: ${Hearth.num(s.values[i])}`)].join("\n") },
      h("div.umami-bars" + (overlay ? ".overlay" : ""), series.map((s) => h("i", { style: { height: `${(s.values[i] / max) * 100}%`, background: s.color } }))),
      showX ? h("small", i === 0 || i === labels.length - 1 || i % Math.ceil(labels.length / 6) === 0 ? label : " ") : null));
    return h("div.umami-chart", cols);
  }

  /** A line per series, scaled to the tallest value. */
  function sparkline(labels, series, { showX }) {
    const { h } = Hearth;
    const max = Math.max(1, ...series.flatMap((s) => s.values));
    const n = Math.max(1, labels.length - 1);
    const svg = document.createElementNS(SVG, "svg");
    svg.setAttribute("viewBox", "0 0 100 40");
    svg.setAttribute("preserveAspectRatio", "none");
    svg.classList.add("umami-spark");
    for (const s of series) {
      const line = document.createElementNS(SVG, "polyline");
      line.setAttribute("points", s.values.map((v, i) => `${(i / n) * 100},${40 - (v / max) * 38 - 1}`).join(" "));
      line.setAttribute("stroke", s.color);
      line.setAttribute("fill", "none");
      line.setAttribute("vector-effect", "non-scaling-stroke");
      svg.append(line);
    }
    const title = document.createElementNS(SVG, "title");
    title.textContent = series.map((s) => `${s.name}: ${Hearth.num(s.values.reduce((a, b) => a + b, 0))}`).join("\n");
    svg.append(title);
    return h("div.umami-chart.line", svg, showX && labels.length ? h("div.umami-xaxis", h("small", labels[0]), h("small", labels.at(-1))) : null);
  }

  function topList(heading, items) {
    const { h } = Hearth;
    return h("div.umami-top", h("small.umami-top-head", heading),
      items && items.length
        ? h("ol", items.map((it, i) => h("li", h("span.n", `${i + 1}.`), h("span.x", { title: it.x || "Direct" }, it.x || "Direct"), h("b", Hearth.num(it.y)))))
        : Hearth.W.note("No data available."));
  }

  Hearth.widget("umami", {
    render(ctx) {
      const { h } = Hearth;
      const { pending, needsIntegrations, note, put } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      const r = (ctx.data || [])[0];
      if (!r) return put(ctx.el, note("No data available."));
      if (r.error) return put(ctx.el, note(r.error, "error"));
      const d = r.data;
      const o = ctx.options;

      if (d.websites) {
        const intro = d.unknownWebsite ? "No website matches the one in the settings. Pick one of these:" : "No website chosen yet. Put one of these in the Website setting:";
        return put(ctx.el, h("div.umami-sites", note(d.websites.length ? intro : "Umami has no websites yet."),
          h("ul", d.websites.map((s) => h("li", h("b", s.name), h("small", s.domain), h("code", s.id))))));
      }

      const v = d.visitorStats;
      const { w, h: hh } = ctx.item;
      const showX = w >= 3 && hh >= 2;
      const showSecondary = w >= 3 && hh >= 2;
      const showDetailed = w >= 4 && hh >= 3;
      const view = o.viewMode;
      const frame = FRAMES[o.timeFrame] || o.timeFrame;

      // The headline: visitors, and the chosen event's count beside them.
      const eventTotal = view === "events" && d.eventSeries
        ? d.eventSeries.flatMap((s) => s.dataPoints).reduce((sum, p) => sum + p.y, 0)
        : view === "chart" && v.eventCount !== null && v.eventCount !== undefined ? v.eventCount : null;
      const big = (n, label) => h("span.umami-big", h("b", Hearth.num(n)), h("small", label));
      const head = h("div.umami-head",
        h("small.umami-domain", { title: v.domain }, `${v.domain} (${frame})`),
        eventTotal !== null ? h("span.umami-nums", big(eventTotal, "events"), h("small", "/"), big(v.totalVisitors, "visitors")) : big(v.totalVisitors, "visitors"));
      const secondary = showSecondary ? h("div.umami-secondary",
        h("small.umami-active", `● ${Hearth.num(d.activeVisitors)} active`),
        h("small", `${Hearth.num(v.totalPageviews)} pageviews`),
        h("small", `${Hearth.num(v.totalVisits)} visits`),
        showDetailed ? [h("small", `${v.bounceRate}% bounce`), h("small", `${duration(v.avgDuration)} avg`)] : null) : null;

      let body;
      if (view === "topPages") body = topList("Top pages", d.topPages);
      else if (view === "topReferrers") body = topList("Top referrers", d.topReferrers);
      else if (view === "events") {
        const series = d.eventSeries || [];
        if (!(o.eventNames || []).length) body = note("Add events to chart in the settings.");
        else {
          const stamps = [...new Set(series.flatMap((s) => s.dataPoints.map((p) => p.x)))].sort();
          const labels = stamps.map((s) => xLabel(s, o.timeFrame));
          const lines = series.map((s, i) => {
            const by = new Map(s.dataPoints.map((p) => [p.x, p.y]));
            return { name: s.eventName, color: COLORS[i % COLORS.length], values: stamps.map((t) => by.get(t) || 0) };
          });
          const legend = lines.length > 1 ? h("div.umami-legend", lines.map((s) => h("small", h("i", { style: { background: s.color } }), s.name))) : null;
          body = h("div.umami-events", legend, o.chartType === "sparkline" ? sparkline(labels, lines, { showX }) : bars(labels, lines, { overlay: false, showX }));
        }
      } else {
        const labels = v.dataPoints.map((p) => xLabel(p.timestamp, o.timeFrame));
        const series = [{ name: "visitors", color: COLORS[0], values: v.dataPoints.map((p) => p.visitors) }];
        if (v.dataPoints.some((p) => p.events !== undefined)) series.push({ name: "events", color: COLORS[1], values: v.dataPoints.map((p) => p.events || 0) });
        const overlay = o.chartStyle === "overlay" && series.length > 1;
        body = o.chartType === "sparkline" ? sparkline(labels, series, { showX }) : bars(labels, series, { overlay, showX });
      }
      put(ctx.el, h("div.umami" + (hh <= 1 ? ".dense" : ""), head, secondary, h("div.umami-body", body)));
    },
  });
})();
