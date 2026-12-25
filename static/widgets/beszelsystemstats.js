// The "beszelSystemStats" widget: charts of one Beszel system over a chosen period.
// Also defines Hearth.beszel, the helpers the other Beszel widgets use (they're only called
// at render time, after every widget file has loaded).
(() => {
  const { h } = Hearth;
  const SVG = "http://www.w3.org/2000/svg";
  const s = (tag, attrs = {}) => {
    const el = document.createElementNS(SVG, tag);
    for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
    return el;
  };

  const PERIODS = [["1m", "Live"], ["1h", "1h"], ["12h", "12h"], ["24h", "24h"], ["1w", "1w"], ["30d", "30d"]];
  const pct = (v) => `${Number(v || 0).toFixed(1)}%`;
  // Homarr's formatTemperatureFromCelsius: °F to one decimal, °C to two, a reading that rounds
  // to zero without a minus sign, and "—" for anything that isn't a finite number.
  const temp = (c, f) => {
    if (typeof c !== "number" || !Number.isFinite(c)) return "—";
    const digits = f ? 1 : 2;
    const text = (f ? c * 1.8 + 32 : c).toFixed(digits);
    return `${Number(text) === 0 ? (0).toFixed(digits) : text} ${f ? "°F" : "°C"}`;
  };
  const loadAvg = (la) => (la ? la.map((v) => v.toFixed(2)).join(" ") : "—");
  const uptime = (secs) => Hearth.duration((secs || 0) * 1000);
  const level = (v) => (v >= 90 ? "hot" : v >= 65 ? "warn" : "ok");
  const loadLevel = (la1, cores) => { const r = la1 / (cores || 1); return r >= 1.5 ? "hot" : r >= 0.8 ? "warn" : "ok"; };
  const meter = (v) => h("span.bz-meter." + level(v), h("i", { style: { width: `${Math.max(0, Math.min(100, v || 0))}%` } }));
  const dot = (status) => h("span.bz-dot." + (status || "pending"), { title: status || "" });
  const mount = (p) => (p === "/" ? "ROOT" : (p.split("/").filter(Boolean).pop() || p).toUpperCase());
  /** Disk percentage with a dot per extra filesystem; the title lists them all. */
  const disk = (sys) => {
    const extra = Object.entries(sys.extraFilesystems || {}).filter(([p]) => p !== "/");
    const title = [["/", sys.disk], ...extra].map(([p, v]) => `${mount(p)}: ${pct(v)}`).join("\n");
    return h("span.bz-disk", { title }, h("b", pct(sys.disk)), meter(sys.disk),
      extra.length ? h("span.bz-efs", extra.map(([, v]) => h("i." + level(v)))) : null);
  };

  const fmt = (unit) => ({
    percent: pct,
    bytes: (v) => Hearth.bytes(v),
    rate: (v) => Hearth.speed(v),
    watts: (v) => `${Number(v || 0).toFixed(1)} W`,
  })[unit] || ((v) => String(v));

  const timeLabel = (iso, period) => {
    const d = new Date(String(iso).replace(" ", "T"));
    if (isNaN(d)) return "";
    if (period === "1w" || period === "30d") return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
    return d.toLocaleTimeString(undefined, period === "1m" ? { hour: "numeric", minute: "2-digit", second: "2-digit" } : { hour: "numeric", minute: "2-digit" });
  };

  /** One chart panel: title, an SVG area chart, and a legend that follows the pointer. */
  function chart(c, period, lead = null, tail = null) {
    const W = 320, H = 110, n = c.times.length;
    const f = fmt(c.unit);
    // Stacked charts draw cumulative bands.
    const bands = c.values.map((row) => {
      let acc = 0;
      return row.map((v) => { const lo = acc; if (c.stacked) acc += v || 0; return c.stacked ? [lo, acc] : [0, v]; });
    });
    let max = 0;
    for (const row of bands) for (const b of row) if (b[1] !== null && b[1] > max) max = b[1];
    if (c.unit === "percent") max = Math.max(max, 1);
    max = max > 0 ? max * 1.08 : 1;
    const x = (i) => (n <= 1 ? W / 2 : (i / (n - 1)) * W);
    const y = (v) => H - (v / max) * H;
    const svg = s("svg", { viewBox: `0 0 ${W} ${H}`, preserveAspectRatio: "none", class: "bz-svg" });
    for (const frac of [0.25, 0.5, 0.75]) svg.append(s("line", { x1: 0, x2: W, y1: H * frac, y2: H * frac, class: "bz-gl" }));
    // Draw from the last series so the first sits on top, as Homarr's reverse stack order does.
    for (let k = c.series.length - 1; k >= 0; k--) {
      const color = c.series[k].color;
      const top = [], bottom = [];
      const segments = [];
      bands.forEach((row, i) => {
        const b = row[k];
        if (!b || b[1] === null || b[1] === undefined) { if (top.length) segments.push([top.splice(0), bottom.splice(0)]); return; }
        top.push(`${x(i).toFixed(1)},${y(b[1]).toFixed(1)}`);
        bottom.unshift(`${x(i).toFixed(1)},${y(b[0]).toFixed(1)}`);
      });
      if (top.length) segments.push([top, bottom]);
      for (const [t, b] of segments) {
        svg.append(s("polygon", { points: [...t, ...b].join(" "), fill: color, "fill-opacity": 0.22 }));
        svg.append(s("polyline", { points: t.join(" "), fill: "none", stroke: color, "stroke-width": 1.5, "vector-effect": "non-scaling-stroke" }));
      }
    }
    const cursor = s("line", { x1: 0, x2: 0, y1: 0, y2: H, class: "bz-cursor", visibility: "hidden" });
    svg.append(cursor);
    const legend = h("div.bz-legend");
    const when = h("small.bz-when");
    const show = (i) => {
      const row = c.values[i] || [];
      when.textContent = timeLabel(c.times[i], period);
      legend.replaceChildren(...c.series.map((ser, k) => (row[k] === null || row[k] === undefined ? null
        : h("span", h("i", { style: { background: ser.color } }), ser.name, " ", h("b", f(row[k]))))).filter(Boolean));
    };
    show(n - 1);
    const box = h("div.bz-plot", { title: "" }, svg, h("small.bz-max", f(max / 1.08)));
    box.addEventListener("pointermove", (e) => {
      const r = svg.getBoundingClientRect();
      const i = Math.max(0, Math.min(n - 1, Math.round(((e.clientX - r.left) / r.width) * (n - 1))));
      cursor.setAttribute("x1", x(i)); cursor.setAttribute("x2", x(i)); cursor.setAttribute("visibility", "visible");
      show(i);
    });
    box.addEventListener("pointerleave", () => { cursor.setAttribute("visibility", "hidden"); show(n - 1); });
    return h("section.bz-chart",
      h("header", lead, h("b", c.title), h("small", c.subtitle), tail),
      box,
      h("div.bz-axis", h("small", timeLabel(c.times[0], period)), when, h("small", timeLabel(c.times[n - 1], period))),
      legend);
  }

  /** The charts for a loaded selection, or a note. `lead` and `tail` go on the first chart's
   *  title line, in place of a header row. */
  function charts(d, lead = null, tail = null) {
    if (d.note) return Hearth.W.note(d.note);
    if (!d.charts || !d.charts.length) return Hearth.W.note("No stats recorded for this period yet.");
    return h("div.bz-charts", d.charts.map((c, i) => i === 0 ? chart(c, d.timePeriod, lead, tail) : chart(c, d.timePeriod)));
  }

  /** A period picker as one small menu, for where a row of buttons won't fit. */
  function periodMenu(current, onPick) {
    return h("select.bz-select.bz-period-menu.no-drag", { "aria-label": "Time period", onchange: (e) => onPick(e.target.value) },
      PERIODS.map(([v, l]) => h("option", { value: v, selected: v === current }, l)));
  }

  /** A period picker as a row of small buttons. */
  function periods(current, onPick) {
    return h("div.bz-periods", PERIODS.map(([v, l]) =>
      h("button.bz-period" + (v === current ? ".primary" : ""), { type: "button", onclick: () => onPick(v) }, l)));
  }

  /** Open a system's charts in a sheet (from the grid and the table). */
  function openSystem(ctx, sys) {
    let period = "1h";
    const body = h("div.bz-sheet", h("div.skeleton"));
    const load = async () => {
      try {
        const d = await ctx.action({ system: sys.rowKey, timePeriod: period });
        body.replaceChildren(periods(period, (p) => { period = p; load(); }), charts(d));
      } catch (e) {
        body.replaceChildren(Hearth.W.note(e.message, "error"));
      }
    };
    Hearth.sheet({ title: sys.name, body, wide: true, actions: [{ label: "Close" }] });
    load();
  }

  Hearth.beszel = { pct, temp, loadAvg, uptime, level, loadLevel, meter, dot, disk, chart, charts, periods, openSystem };

  const cache = new Map();
  const key = (ctx) => `hearth:beszel-stats:${ctx.item.id}`;
  const getLocal = (ctx) => { try { return JSON.parse(localStorage.getItem(key(ctx)) || "null"); } catch { return null; } };
  const setLocal = (ctx, v) => { try { localStorage.setItem(key(ctx), JSON.stringify(v)); } catch { /* private mode */ } };

  Hearth.widget("beszelSystemStats", {
    render(ctx) {
      const { pending, needsIntegrations, errors, put } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      // With no system named in the options, the widget shows the first system without its name
      // (and without the picker, which would show it).
      const named = String(ctx.options.systemId || "").trim() !== "";
      const draw = (d) => {
        const picker = !named ? null : d.systems && d.systems.length > 1 && ctx.item.id
          ? h("select.bz-select.no-drag", { onchange: (e) => choose({ system: e.target.value, timePeriod: d.timePeriod }) },
            d.systems.map((sys) => h("option", { value: sys.value, selected: d.selected && sys.value === d.selected.value }, sys.label)))
          : d.selected ? h("b.bz-name", d.selected.label) : null;
        const pick = (p) => choose({ system: d.selected ? d.selected.value : "", timePeriod: p });
        const status = d.selected ? dot(d.selected.status) : null;
        // Without a name there's no header row: the light and a period menu sit on the first
        // chart's title line, leaving the space to the charts.
        if (!named && d.charts && d.charts.length && !d.note) {
          const menu = ctx.item.id ? periodMenu(d.timePeriod, pick) : null;
          put(ctx.el, h("div.beszel.bz-stats", charts(d, status, menu)), errors(d.results));
          return;
        }
        const head = h("header.bz-head", status, picker, ctx.item.id ? periods(d.timePeriod, pick) : null);
        put(ctx.el, h("div.beszel.bz-stats", head, charts(d)), errors(d.results));
      };
      // A choice made in this browser overrides the saved options. It's fetched through the
      // widget's action, which refreshes (and so re-renders) the item: the cache below keeps
      // that re-render from fetching again.
      const fetchSel = async (sel) => {
        const id = ctx.item.id;
        const c = cache.get(id);
        if (c && c.busy && c.key === JSON.stringify(sel)) return;
        cache.set(id, { key: JSON.stringify(sel), busy: true, at: 0, data: c && c.data });
        try {
          const d = await ctx.action(sel);
          cache.set(id, { key: JSON.stringify(sel), busy: false, at: Date.now(), data: d });
          draw(d);
        } catch (e) {
          cache.delete(id);
          Hearth.toast(e.message);
        }
      };
      const choose = (sel) => { setLocal(ctx, sel); fetchSel(sel); };
      let local = ctx.item.id ? getLocal(ctx) : null;
      // A system picked here earlier can't be seen or changed without the picker: keep only the period.
      if (local && !named) local = { system: "", timePeriod: local.timePeriod };
      if (!local) { draw(ctx.data); return; }
      const c = cache.get(ctx.item.id);
      const fresh = c && c.key === JSON.stringify(local) && (c.busy || Date.now() - c.at < 8000);
      draw((c && c.data) || ctx.data);
      if (!fresh) fetchSel(local);
    },
  });
})();
