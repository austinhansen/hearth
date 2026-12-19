// The "speedtestTracker" widget, combined over instances. Ported from Homarr's
// speedtest-tracker widget (helpers, layout, compact-view, advanced-view).
//
// The board view lays itself out by size (Homarr's getSpeedtestLayout): a tile of about one
// cell shows the latest values, a wide short strip puts them in a row, a narrow column lists
// them, and a board shows them as cards, with the history, averages and ping history below as
// the height allows. Homarr's "advanced" focus mode is a sheet here, opened from the widget:
// the last 24 hours or 7 days (remembered per item in this browser) with min/avg/max, jitter,
// packet loss, the test server and every test in the range.
(() => {
  const { h, icon } = Hearth;
  const HOUR = 3600 * 1000;

  // --- logic (helpers.ts, layout.ts) ----------------------------------------------------------

  const time = (r) => new Date(r.created_at).getTime();
  // Tests without a status come from versions that only stored completed tests.
  const isCompleted = (r) => (r.status == null ? r.download_bits != null : r.status === "completed");
  const IN_PROGRESS = new Set(["started", "checking", "running", "benchmarking", "waiting"]);
  const isInProgress = (r) => r.status != null && IN_PROGRESS.has(r.status);
  // A test still in progress after this long was interrupted; Speedtest Tracker doesn't always
  // clean those up.
  const STALE_RUNNING_TEST = 30 * 60 * 1000;

  /** A band's average in bits per second: older versions only send bytes (`avg`). */
  const averageBits = (b) => b.avg_bits ?? b.avg * 8;

  /** Averages weighted by test count. Bit averages are merged from both sides even when only
   *  one reports them, so an older instance's bytes aren't dropped (Homarr's mergeBandwidth). */
  function mergeStats(a, b) {
    if (!b) return a;
    if (!a) return b;
    const n = a.total_results + b.total_results;
    const avg = (x, y) => (n > 0 ? (x * a.total_results + y * b.total_results) / n : (x + y) / 2);
    const band = (x, y) => ({
      avg: avg(x.avg, y.avg),
      avg_bits: avg(averageBits(x), averageBits(y)),
      min: Math.min(x.min, y.min), max: Math.max(x.max, y.max),
    });
    return { ping: { avg: avg(a.ping.avg, b.ping.avg), min: Math.min(a.ping.min, b.ping.min), max: Math.max(a.ping.max, b.ping.max) },
      download: band(a.download, b.download), upload: band(a.upload, b.upload), total_results: n };
  }

  /** The dashboards of all sources as one: tests of any status, newest first, each with the
   *  integration it came from (test ids are only unique within one instance). */
  function combine(sources) {
    let stats = null;
    const results = [];
    for (const { integration, data } of sources) {
      stats = mergeStats(stats, data.stats);
      for (const r of data.recentResults || []) results.push({ ...r, key: `${integration.id}:${r.id}`, source: integration.name });
    }
    results.sort((a, b) => time(b) - time(a));
    return { latestResult: results.find(isCompleted) || null, stats, results };
  }

  /** What to say about the newest test: one in progress, a failure newer than the last
   *  completed test, or the health of the last completed test. Null when nothing's known. */
  function stateOf(results, now) {
    for (const r of results) {
      if (r.status === "skipped") continue;
      if (isInProgress(r)) {
        if (now - time(r) > STALE_RUNNING_TEST) continue;
        return { kind: "running", at: time(r) };
      }
      if (r.status === "failed") return { kind: "failed", at: time(r) };
      if (!isCompleted(r)) return { kind: "unknown", at: time(r) };
      if (r.healthy == null) return null;
      return { kind: r.healthy ? "healthy" : "unhealthy", at: time(r) };
    }
    return null;
  }

  const RANGES = { day: { hours: 24, label: "24 hours" }, week: { hours: 7 * 24, label: "7 days" } };
  const SPARSE_FALLBACK = 12;

  /** The tests of the last `hours`: completed ones oldest first, all of them newest first.
   *  With a sparse schedule (one test a day) that's too few for a trend, so with
   *  `allowFallback` the newest 12 completed tests stand in, and `fallbackCount` says so. */
  function windowOf(results, now, hours, allowFallback) {
    const cutoff = now - hours * HOUR;
    const all = results.filter((r) => time(r) > cutoff);
    const done = all.filter(isCompleted);
    if (done.length >= 2 || !allowFallback) return { results: done.reverse(), all, fallbackCount: null };
    const newest = results.filter(isCompleted).slice(0, SPARSE_FALLBACK);
    return { results: [...newest].reverse(), all: newest, fallbackCount: newest.length };
  }

  /** Min, average and max of the numbers among `values`, or null without any. */
  function metric(values) {
    const v = values.filter((x) => typeof x === "number" && Number.isFinite(x));
    if (!v.length) return null;
    return { min: Math.min(...v), average: v.reduce((a, b) => a + b, 0) / v.length, max: Math.max(...v) };
  }

  const summarize = (w) => ({
    download: metric(w.results.map((r) => r.download_bits)),
    upload: metric(w.results.map((r) => r.upload_bits)),
    ping: metric(w.results.map((r) => r.ping)),
    jitter: metric(w.results.map((r) => r.details?.jitter)),
    testCount: w.all.length,
    failedCount: w.all.filter((r) => r.status === "failed").length,
  });

  // Homarr's layout.ts thresholds, in pixels.
  const TILE_WIDTH = 170;
  const TILE_SHORT_WIDTH = 320; // below this a row of four values truncates
  const TILE_LABEL_WIDTH = 200;
  const STRIP_HEIGHT = 150;
  const COLUMN_WIDTH = 360; // below this value cards truncate a speed like "2.3 Gbps"
  const COLUMN_TWO_UP_WIDTH = 280;
  const DENSE_WIDTH = 140;
  const STRIP_CHART_WIDTH = 520;
  const STRIP_LABEL_HEIGHT = 96;
  const STRIP_DENSE_WIDTH = 450;
  const COLUMN_LABEL_WIDTH = 200;
  // Approximate section heights, to decide which fit.
  const PADDING = 20, GAP = 10, SOURCE_LINE = 18, SECTION_LABEL = 18, BOARD_VALUES = 64, COLUMN_ROW = 24;
  const CHART_MIN = 64, PING_CHART_MIN = 48, BOARD_AVERAGES = SECTION_LABEL + 44;

  /** Which layout and sections fit `width` × `height` (Homarr's getSpeedtestLayout). */
  function layoutFor(i) {
    const { width, height } = i;
    const values = i.showLatestResult && i.hasLatestResult ? "latest" : i.showStats && i.hasStats ? "averages" : null;
    const chartAvailable = i.showRecentResults && i.hasHistory;
    const averagesAvailable = values === "latest" && i.showStats && i.hasStats;
    const kind = width < TILE_WIDTH || (width < TILE_SHORT_WIDTH && height < STRIP_HEIGHT) ? "tile"
      : height < STRIP_HEIGHT ? "strip" : width < COLUMN_WIDTH ? "column" : "board";

    if (kind === "tile") {
      // Without values the tile still shows the speed history rather than nothing.
      return { kind, values, showChart: values === null && chartAvailable, showAverages: false, showPingChart: false,
        showLabels: width >= TILE_LABEL_WIDTH, valueColumns: 1, dense: width < DENSE_WIDTH };
    }
    if (kind === "strip") {
      return { kind, values, showChart: chartAvailable && (values === null || width >= STRIP_CHART_WIDTH), showAverages: false,
        showPingChart: false, showLabels: height >= STRIP_LABEL_HEIGHT, valueColumns: 1, dense: width < STRIP_DENSE_WIDTH };
    }

    const valueColumns = kind === "column" && width >= COLUMN_TWO_UP_WIDTH ? 2 : 1;
    const columnRows = (count) => COLUMN_ROW * Math.ceil(count / valueColumns);
    let remaining = height - PADDING;
    if (i.hasSourceLine) remaining -= SOURCE_LINE + GAP;
    let leadingGap = 0;
    if (values !== null) {
      remaining -= SECTION_LABEL + (kind === "board" ? BOARD_VALUES : columnRows(4));
      leadingGap = GAP;
    }
    const reserve = (sectionHeight) => {
      if (remaining < leadingGap + sectionHeight) return false;
      remaining -= GAP + sectionHeight;
      return true;
    };
    const showChart = chartAvailable && reserve(SECTION_LABEL + CHART_MIN);
    const showAverages = averagesAvailable && reserve(kind === "board" ? BOARD_AVERAGES : SECTION_LABEL + columnRows(3));
    const showPingChart = showChart && i.showPingGraph && reserve(SECTION_LABEL + PING_CHART_MIN);
    return { kind, values, showChart, showAverages, showPingChart,
      // Two values side by side leave no room for labels once a speed reads like "943.2 Mbps".
      showLabels: kind === "board" || (valueColumns === 1 && width >= COLUMN_LABEL_WIDTH), valueColumns, dense: false };
  }

  // Exposed for checking the logic from the browser console.
  Hearth.speedtest = { combine, mergeStats, stateOf, windowOf, summarize, layoutFor, isCompleted, isInProgress };

  // --- formatting ----------------------------------------------------------------------------

  function bitRate(bits) {
    if (bits == null) return "—";
    const units = ["bps", "Kbps", "Mbps", "Gbps"];
    let v = bits, i = 0;
    while (v >= 1000 && i < units.length - 1) { v /= 1000; i++; }
    return `${i === 0 ? Math.round(v) : v.toFixed(1)} ${units[i]}`;
  }
  const ms = (v) => (v == null ? "—" : `${v.toFixed(1)} ms`);
  const pct = (v) => (v == null ? "—" : `${v.toFixed(1)} %`);
  const msShort = (v) => `${v.toFixed(0)} ms`;
  const statsSpeed = (b) => bitRate(averageBits(b));
  const fmt = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
  const when = (t) => fmt.format(new Date(t));
  const safeUrl = (u) => (typeof u === "string" && /^https?:\/\//i.test(u) ? u : null);

  const STATE = {
    running: ["refresh", "Test running"],
    failed: ["x", "Last test failed"],
    healthy: ["check", "Healthy"],
    unhealthy: ["info", "Unhealthy"],
    unknown: ["info", "Unknown"],
  };

  // --- pieces --------------------------------------------------------------------------------

  /** A value: { key, icon, cls, label, value }. */
  const stateValue = (s) => ({ key: "status", icon: STATE[s.kind][0], cls: "st-" + s.kind, label: "Status", value: STATE[s.kind][1] });
  const latestValues = (r, s) => [
    { key: "download", icon: "arrowDown", cls: "down", label: "Download", value: bitRate(r.download_bits) },
    { key: "upload", icon: "arrowUp", cls: "up", label: "Upload", value: bitRate(r.upload_bits) },
    { key: "ping", icon: "timer", cls: "ping", label: "Ping", value: ms(r.ping) },
    ...(s ? [stateValue(s)] : []),
  ];
  // Below a heading that already says "Averages", the labels leave out "Avg".
  const averageValues = (st, belowHeading) => [
    { key: "download", icon: "arrowDown", cls: "down", label: belowHeading ? "Download" : "Avg download", value: statsSpeed(st.download) },
    { key: "upload", icon: "arrowUp", cls: "up", label: belowHeading ? "Upload" : "Avg upload", value: statsSpeed(st.upload) },
    { key: "ping", icon: "timer", cls: "ping", label: belowHeading ? "Ping" : "Avg ping", value: ms(st.ping.avg) },
  ];
  const averagesLabel = (st) => `Averages · ${st.total_results} tests`;

  const tile = (v) => h("div.st-tile." + v.cls, icon(v.icon), h("b", { title: v.value }, v.value), h("span", v.label));
  const tiles = (values) => h("div.st-tiles", values.map(tile));
  /** One value per line, as in the tile and column layouts. */
  const valueList = (values, { labels, columns = 1, dense = false }) =>
    h("ul.st-list" + (dense ? ".dense" : "") + (columns === 2 ? ".two" : ""), values.map((v) =>
      h("li." + v.cls, { title: `${v.label}: ${v.value}` }, icon(v.icon),
        h("span" + (labels ? "" : ".st-hidden"), v.label), h("b", v.value))));
  /** Values in one row, as in the strip layout. */
  const valueRow = (values, { labels, dense }) =>
    h("ul.st-row" + (dense ? ".dense" : ""), values.map((v) =>
      h("li." + v.cls, { title: `${v.label}: ${v.value}` },
        h("b", icon(v.icon), h("span", v.value)), h("span" + (labels ? "" : ".st-hidden"), v.label))));
  const badge = (s) => h("span.st-state.st-" + s.kind, icon(STATE[s.kind][0]), STATE[s.kind][1]);

  /** A line chart of `series` over `points` (completed tests, oldest first). With `domain`
   *  [from, to] the x axis is that time range; else it spans the tests. Values start at zero,
   *  so small changes aren't drawn as large swings. */
  function chart(points, series, { format, domain, axis = false, legend = true, label }) {
    const W = 300, H = 80;
    const [t0, t1] = domain || [time(points[0]), time(points[points.length - 1])];
    const top = Math.max(0, ...series.flatMap((s) => points.map((p) => s.value(p) ?? 0)));
    const max = top * 1.15 || 1;
    const x = (p) => (t1 > t0 ? ((time(p) - t0) / (t1 - t0)) * W : W / 2);
    const y = (v) => H - (v / max) * (H - 2);
    const paths = series.map((s) => {
      const pts = points.filter((p) => s.value(p) != null).map((p) => `${x(p).toFixed(1)},${y(s.value(p)).toFixed(1)}`);
      if (!pts.length) return "";
      // A single test is drawn as a dot (a round cap on a line of no length).
      const d = pts.length === 1 ? `M${pts[0]}h0.01` : `M${pts.join("L")}`;
      return `<path class="${s.cls}" d="${d}"/>`;
    }).join("");
    const el = h("div.st-chart");
    el.innerHTML = `<svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none" role="img">${paths}</svg>`;
    el.firstElementChild.setAttribute("aria-label", label || series.map((s) => s.label).join(", "));
    if (axis) el.append(h("div.st-axis", h("small", when(t0)), h("small", when(t1))));
    if (legend) el.append(h("div.st-legend", series.map((s) => h("span." + s.cls, s.label)), h("small", `max ${format(top)}`)));
    return el;
  }
  const speedSeries = [
    { label: "Download", cls: "down", value: (p) => p.download_bits },
    { label: "Upload", cls: "up", value: (p) => p.upload_bits },
  ];
  const pingSeries = [{ label: "Ping", cls: "ping", value: (p) => p.ping }];
  const windowLabel = (w, hours) => (w.fallbackCount === null ? `Last ${hours} hours` : `Last ${w.fallbackCount} tests`);

  /** "Updated 12 minutes ago" when a source shows an older dashboard. */
  function staleMark(sources) {
    const stale = sources.filter((s) => s.data.isStale);
    if (!stale.length) return null;
    const oldest = Math.min(...stale.map((s) => s.data.updatedAt || Date.now()));
    const text = `Updated ${Hearth.ago(oldest)}`;
    const names = sources.length > 1 ? ` from ${stale.map((s) => s.integration.name).join(", ")}` : "";
    return h("small.st-stale", { title: `Showing older results${names}: ${text.toLowerCase()}.` }, icon("clock"), h("span", text));
  }

  // --- the detail sheet (Homarr's advanced view) ---------------------------------------------

  const rangeKey = (ctx) => `hearth:speedtest-tracker:${ctx.item.id}:range`;
  const memoryRanges = new Map(); // for this page, and for items not saved yet
  function readRange(ctx) {
    let v = memoryRanges.get(ctx.item.id);
    if (ctx.item.id) try { v = localStorage.getItem(rangeKey(ctx)) ?? v; } catch { /* private mode */ }
    return RANGES[v] ? v : "day";
  }
  function saveRange(ctx, v) {
    memoryRanges.set(ctx.item.id, v);
    if (ctx.item.id) try { localStorage.setItem(rangeKey(ctx), v); } catch { /* private mode */ }
  }

  function resultStatus(r) {
    if (isCompleted(r)) return r.healthy === false ? h("span.st-status.st-unhealthy", "Unhealthy") : h("span.st-status.st-healthy", "Completed");
    if (r.status === "skipped") return h("span.st-status", "Skipped");
    if (isInProgress(r)) return h("span.st-status.st-running", "Running");
    if (r.status === "failed") return h("span.st-status.st-failed", "Failed");
    return h("span.st-status", "Unknown");
  }

  function detail(ctx, view, redraw) {
    const { combined: data, state, sources, now } = view;
    const showSource = sources.length > 1;
    if (!data.results.length && !data.stats) return Hearth.W.note("No speed tests yet.");
    const range = readRange(ctx);
    const { hours, label: rangeLabel } = RANGES[range];
    const w = windowOf(data.results, now, hours, false);
    const sum = summarize(w);
    const domain = [now - hours * HOUR, now];
    const latest = data.latestResult;

    let head = null, cards = null;
    if (latest) {
      const d = latest.details || {};
      const server = [d.serverName, d.serverLocation].filter(Boolean).join(" · ");
      const meta = [server && `Server: ${server}`, d.isp && `ISP: ${d.isp}`, showSource && latest.source].filter(Boolean).join(" · ");
      const url = safeUrl(d.resultUrl);
      head = h("div.st-detail-head",
        h("div.st-detail-meta",
          h("p", state ? badge(state) : null, h("small", `Last test ${when(time(latest))}`)),
          meta ? h("small", meta) : null,
          showSource ? h("small", sources.map((s) => s.integration.name).join(" · ")) : null),
        url ? h("a.button.small", { href: url, target: "_blank", rel: "noopener noreferrer" }, "View result", icon("external")) : null);
      const values = latestValues(latest, null);
      if (d.jitter != null) values.push({ key: "jitter", icon: "stats", cls: "jitter", label: "Jitter", value: ms(d.jitter) });
      if (d.packetLoss != null) values.push({ key: "loss", icon: "drop", cls: d.packetLoss > 0 ? "loss" : "loss-none", label: "Packet loss", value: pct(d.packetLoss) });
      cards = tiles(values);
    } else if (state) {
      head = h("div.st-detail-head", h("div.st-detail-meta", h("p", badge(state))));
    }

    const picker = h("div.segmented.st-range", { role: "group", "aria-label": "Time range" }, Object.entries(RANGES).map(([k, r]) =>
      h("button" + (k === range ? ".active" : ""), { type: "button", "aria-pressed": String(k === range), onclick: () => { saveRange(ctx, k); redraw(); } }, r.label)));

    const rows = [["Download", sum.download, bitRate], ["Upload", sum.upload, bitRate], ["Ping", sum.ping, ms], ["Jitter", sum.jitter, ms]]
      .filter(([, m]) => m);
    const summary = w.all.length ? h("div.st-summary",
      rows.length ? h("table.st-table",
        h("thead", h("tr", h("td"), h("th", "Min"), h("th", "Avg"), h("th", "Max"))),
        h("tbody", rows.map(([label, m, f]) => h("tr", h("th", label), h("td", f(m.min)), h("td", h("b", f(m.average))), h("td", f(m.max)))))) : null,
      h("small", `${sum.testCount} tests, ${sum.failedCount} failed`)) : Hearth.W.note("No tests in this range.");

    const history = h("section.st-section",
      h("header", h("span", "History"), picker),
      summary,
      w.results.length ? [
        chart(w.results, speedSeries, { format: bitRate, domain, axis: true, label: `Download and upload, last ${rangeLabel}` }),
        chart(w.results, pingSeries, { format: msShort, domain, axis: true, label: `Ping, last ${rangeLabel}` }),
      ] : null);

    const averages = data.stats ? h("section.st-section", h("header", h("span", averagesLabel(data.stats))), tiles(averageValues(data.stats, true))) : null;

    const tests = w.all.length ? h("section.st-section",
      h("header", h("span", `Tests · ${w.all.length}`)),
      h("div.st-table-wrap", h("table.st-table.st-tests",
        h("thead", h("tr", h("th", "Time"), h("th", "Status"), h("th", "Download"), h("th", "Upload"), h("th", "Ping"), showSource ? h("th", "Source") : null)),
        h("tbody", w.all.map((r) => h("tr",
          h("td", when(time(r))), h("td", resultStatus(r)), h("td", bitRate(r.download_bits)), h("td", bitRate(r.upload_bits)), h("td", ms(r.ping)),
          showSource ? h("td", r.source) : null)))))) : null;

    return h("div.speedtest.st-detail", head, staleMark(sources), cards, history, averages, tests, Hearth.W.errors(view.results));
  }

  function openDetail(ctx) {
    const body = h("div");
    const draw = () => {
      const view = ctx.el._stView;
      if (view) Hearth.W.put(body, detail(ctx, view, draw));
    };
    draw();
    ctx.el._stDetail = draw;
    Hearth.sheet({
      title: ctx.item.advancedOptions?.title || "Speed tests", body, wide: true, actions: [{ label: "Close" }],
      onClose: () => { if (ctx.el._stDetail === draw) ctx.el._stDetail = null; },
    });
  }

  // --- the board view (Homarr's compact view) ------------------------------------------------

  /** The widget's size in pixels. The height comes from the grid as well as the element: on a
   *  narrowed grid items shrink to their content (fitGrid in board.js), and measuring that
   *  would make the widget drop sections and shrink again. Its grid height, less the item's
   *  title above the body, is what it would have had. */
  function size(ctx) {
    const width = ctx.el.clientWidth || 300;
    const { w, h: hh } = ctx.item;
    const margins = 16; // the grid's margin around the card, and its border
    const title = ctx.el.parentElement?.querySelector(":scope > .item-title");
    const estimate = w > 0 ? (hh * (width + margins)) / w - margins - (title?.offsetHeight || 0) : 0;
    return { width, height: Math.max(ctx.el.clientHeight, estimate) };
  }

  function plan(ctx, view) {
    const o = ctx.options;
    const { combined: data } = view;
    const sourceNames = view.results.length > 1 ? view.sources.map((s) => s.integration.name).join(" · ") : null;
    const w = windowOf(data.results, view.now, RANGES.day.hours, true);
    const layout = layoutFor({
      ...size(ctx),
      showLatestResult: o.showLatestResult, showStats: o.showStats, showRecentResults: o.showRecentResults, showPingGraph: o.showPingGraph,
      hasLatestResult: !!data.latestResult, hasStats: !!data.stats, hasHistory: w.results.length >= 2, hasSourceLine: sourceNames !== null,
    });
    return { layout, w, sourceNames };
  }

  function compact(ctx, view, { layout, w, sourceNames }) {
    const { combined: data, state, sources } = view;
    const hours = RANGES.day.hours;
    const open = h("button.icon-button.tiny.st-open.no-drag", { type: "button", title: "Details", "aria-label": "Speed test details", onclick: () => openDetail(ctx) }, icon("stats"));
    const stale = staleMark(sources);

    // For example only the history is on, and fewer than two tests completed so far.
    if (layout.values === null && !layout.showChart && (!state || state.kind === "healthy")) {
      return h("div.speedtest", h("div.st-corner", stale, open), Hearth.W.note("Not enough speed tests to show yet."));
    }

    const abnormal = state && state.kind !== "healthy" ? state : null;
    let values = [], header = [];
    if (layout.values === "latest") {
      values = latestValues(data.latestResult, state);
      const at = when(time(data.latestResult));
      header = [h("span", "Latest result"), h("small", { title: at }, at)];
    } else {
      if (layout.values === "averages") {
        values = averageValues(data.stats, layout.kind === "column" || layout.kind === "board");
        header = [h("span", averagesLabel(data.stats))];
      }
      // A running, failed or unhealthy test is worth flagging beside the averages or alone.
      if (abnormal) values.push(stateValue(abnormal));
    }
    // A healthy state is the normal case and not worth the room in a tile or a strip.
    const withoutHealthy = values.filter((v) => v.key !== "status" || state?.kind !== "healthy");
    const label = windowLabel(w, hours);
    const speed = (legend) => chart(w.results, speedSeries, { format: bitRate, legend, label: `Download and upload, ${label.toLowerCase()}` });

    if (layout.kind === "tile") {
      return h("div.speedtest.st-tile-view",
        h("div.st-corner", layout.showChart && abnormal ? badge(abnormal) : null, stale, open),
        layout.showChart ? speed(false) : valueList(withoutHealthy, { labels: layout.showLabels, dense: layout.dense }));
    }
    if (layout.kind === "strip") {
      const shown = layout.showChart || layout.dense ? withoutHealthy : values;
      return h("div.speedtest.st-strip-view",
        h("div.st-corner", stale, open),
        shown.length ? valueRow(shown, { labels: layout.showLabels, dense: layout.dense }) : null,
        layout.showChart ? speed(false) : null);
    }

    const isBoard = layout.kind === "board";
    const list = (vs) => valueList(vs, { labels: layout.showLabels, columns: layout.valueColumns });
    return h("div.speedtest.st-" + layout.kind + "-view",
      sourceNames ? h("small.st-sources", sourceNames) : null,
      h("section.st-section",
        h("header", ...header, h("span.st-right", isBoard && state ? badge(state) : null, stale, open)),
        values.length ? (isBoard ? tiles(values.filter((v) => v.key !== "status")) : list(values)) : null),
      layout.showChart ? h("section.st-section.st-fill.st-fill-2", isBoard ? h("header", h("span", label)) : null, speed(isBoard)) : null,
      layout.showAverages && data.stats ? h("section.st-section",
        h("header", h("span", averagesLabel(data.stats))),
        isBoard ? tiles(averageValues(data.stats, true)) : list(averageValues(data.stats, true))) : null,
      layout.showPingChart ? h("section.st-section.st-fill", h("header", h("span", "Ping")),
        chart(w.results, pingSeries, { format: msShort, label: "Ping" })) : null);
  }

  Hearth.widget("speedtestTracker", {
    render(ctx) {
      const { pending, errors, needsIntegrations, note, put } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      const o = ctx.options;
      const results = ctx.data || [];
      const sources = results.filter((r) => r.data);
      if (!sources.length) return put(ctx.el, note("Can't get speed test data."), errors(results));
      const now = Date.now();
      const combined = combine(sources);
      const view = { results, sources, combined, state: stateOf(combined.results, now), now };
      ctx.el._stView = view;
      // An open detail sheet follows the refreshes.
      if (ctx.el._stDetail) ctx.el._stDetail();

      if (!o.showLatestResult && !o.showStats && !o.showRecentResults) return put(ctx.el, note("Turn on at least one section in this widget's settings."));
      if (!combined.results.length && !combined.stats) return put(ctx.el, note("No speed tests yet."), errors(results));

      const p = plan(ctx, view);
      put(ctx.el, compact(ctx, view, p), errors(results));

      // Lay out again when a resize changes the plan.
      if (ctx.el._stResize) ctx.el._stResize.disconnect();
      if (window.ResizeObserver) {
        const key = JSON.stringify(p.layout);
        let frame = 0;
        const ro = new ResizeObserver(() => {
          cancelAnimationFrame(frame);
          frame = requestAnimationFrame(() => {
            if (!ctx.el.isConnected || !ctx.el.clientWidth || ctx.el._stView !== view) return;
            if (JSON.stringify(plan(ctx, view).layout) !== key) Hearth.widgets.speedtestTracker.render(ctx);
          });
        });
        ro.observe(ctx.el);
        ctx.el._stResize = ro;
        ctx.onCleanup(() => { cancelAnimationFrame(frame); ro.disconnect(); });
      }
    },
  });
})();
