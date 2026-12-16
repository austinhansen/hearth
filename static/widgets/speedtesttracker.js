// The "speedtestTracker" widget: latest result, averages and a chart of the last 12 hours,
// combined over instances. Ported from Homarr's speedtest-tracker widget (helpers, sections).
Hearth.widget("speedtestTracker", {
  render(ctx) {
    const { h, icon } = Hearth;
    const { pending, errors, needsIntegrations, note, sized, put } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    sized(ctx);
    const o = ctx.options;
    const results = ctx.data || [];
    const ok = results.filter((r) => r.data);
    if (!o.showLatestResult && !o.showStats && !o.showRecentResults) return put(ctx.el, note("Turn on at least one section in this widget's settings."));
    if (!ok.length) return put(ctx.el, note("Can't get speed test data."), errors(results));

    const time = (r) => new Date(r.created_at).getTime();
    // combineSpeedtestDashboards: newest latest result, averages weighted by test count.
    const mergeStats = (a, b) => {
      if (!b) return a;
      if (!a) return b;
      const n = a.total_results + b.total_results;
      const avg = (x, y) => (n > 0 ? (x * a.total_results + y * b.total_results) / n : (x + y) / 2);
      const band = (x, y) => ({
        avg: avg(x.avg, y.avg),
        avg_bits: x.avg_bits !== undefined && y.avg_bits !== undefined ? avg(x.avg_bits, y.avg_bits) : (x.avg_bits ?? y.avg_bits),
        min: Math.min(x.min, y.min), max: Math.max(x.max, y.max),
      });
      return { ping: { avg: avg(a.ping.avg, b.ping.avg), min: Math.min(a.ping.min, b.ping.min), max: Math.max(a.ping.max, b.ping.max) },
        download: band(a.download, b.download), upload: band(a.upload, b.upload), total_results: n };
    };
    let latest = null, stats = null;
    const recent = [];
    for (const { data: d } of ok) {
      if (d.latestResult && (!latest || time(d.latestResult) > time(latest))) latest = d.latestResult;
      stats = mergeStats(stats, d.stats);
      recent.push(...d.recentResults);
    }
    const cutoff = Date.now() - 12 * 3600 * 1000;
    // Recent results include failed and running tests; only completed ones have readings.
    // Tests without a status come from versions that only stored completed tests.
    const completed = (r) => (r.status === undefined ? r.download_bits != null : r.status === "completed");
    const points = recent.filter((r) => completed(r) && time(r) > cutoff).sort((a, b) => time(a) - time(b));

    const bitRate = (bits) => {
      if (bits === null || bits === undefined) return "—";
      const units = ["bps", "Kbps", "Mbps", "Gbps"];
      let v = bits, i = 0;
      while (v >= 1000 && i < units.length - 1) { v /= 1000; i++; }
      return `${i === 0 ? Math.round(v) : v.toFixed(1)} ${units[i]}`;
    };
    const statsSpeed = (b) => bitRate(b.avg_bits ?? b.avg * 8);
    const tile = (ic, cls, value, label) => h("div.st-tile." + cls, icon(ic), h("b", value), h("span", label));
    const fmt = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });

    const latestSection = o.showLatestResult && latest ? h("section.st-section",
      h("header", h("span", "Latest result"), h("small", fmt.format(new Date(latest.created_at)))),
      h("div.st-tiles",
        tile("arrowDown", "down", bitRate(latest.download_bits), "Download"),
        tile("arrowUp", "up", bitRate(latest.upload_bits), "Upload"),
        tile("timer", "ping", latest.ping !== null ? `${latest.ping.toFixed(1)} ms` : "—", "Ping"),
        latest.healthy !== null ? tile(latest.healthy ? "check" : "x", latest.healthy ? "good" : "bad", latest.healthy ? "Healthy" : "Unhealthy", "Status") : null)) : null;
    const statsSection = o.showStats && stats ? h("section.st-section",
      h("header", h("span", `Averages · ${stats.total_results} tests`)),
      h("div.st-tiles",
        tile("arrowDown", "down", statsSpeed(stats.download), "Avg download"),
        tile("arrowUp", "up", statsSpeed(stats.upload), "Avg upload"),
        tile("timer", "ping", `${stats.ping.avg.toFixed(1)} ms`, "Avg ping"))) : null;

    // Lines over time: speeds on one chart, ping on another.
    const chart = (series, format) => {
      const W = 300, H = 80;
      const t0 = time(points[0]), t1 = time(points[points.length - 1]);
      const max = Math.max(1, ...series.flatMap((s) => points.map((p) => s.value(p) || 0)));
      const x = (p) => (t1 > t0 ? ((time(p) - t0) / (t1 - t0)) * W : W / 2);
      const y = (v) => H - (v / max) * (H - 4);
      const lines = series.map((s) => {
        const pts = points.filter((p) => s.value(p) !== null && s.value(p) !== undefined).map((p) => `${x(p).toFixed(1)},${y(s.value(p)).toFixed(1)}`);
        return `<polyline class="${s.cls}" points="${pts.join(" ")}"/>`;
      }).join("");
      const el = h("div.st-chart");
      el.innerHTML = `<svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none">${lines}</svg>`;
      el.append(h("div.st-legend", series.map((s) => h("span." + s.cls, s.label)), h("small", `max ${format(max)}`)));
      return el;
    };
    const recentSection = o.showRecentResults && points.length ? h("section.st-section.st-recent",
      h("header", h("span", "Recent results"), h("small", `${fmt.format(new Date(points[0].created_at))} – now`)),
      chart([{ label: "Download", cls: "down", value: (p) => p.download_bits }, { label: "Upload", cls: "up", value: (p) => p.upload_bits }], bitRate),
      o.showPingGraph ? chart([{ label: "Ping", cls: "ping", value: (p) => p.ping }], (v) => `${v.toFixed(0)} ms`) : null) : null;

    const body = [latestSection, statsSection, recentSection].filter(Boolean);
    put(ctx.el, h("div.speedtest",
      ok.length > 1 ? h("small.st-sources", ok.map((r) => r.integration.name).join(" · ")) : null,
      body.length ? body : note("No speed tests yet.")), errors(results));
  },
});
