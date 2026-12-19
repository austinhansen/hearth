// The "healthMonitoring" widget: system health (NAS and servers) and Proxmox cluster health.
// Ported from Homarr's rebuilt health-monitoring widget (system-view, system-tile,
// system-fleet, system-table, system-detail, system-history, cluster/*).
//
// The server sends each system already projected (src/widgets/kinds/healthmonitoring.rs):
// its snapshot (readings, volumes, alerts), a display name, details, and the readings Hearth
// has recorded over the last 15 minutes. A reading that wasn't received is null and shows as
// a dash. The view follows the "System layout" option and the item's size:
//   one system: a tile whose readings fill the space it has;
//   several: a list (or cards), with a filter for those that need attention;
//   table: the System info table's rows; history: the systems compared on one chart.
// Choosing a system opens its details in a sheet, with its history and storage.
(() => {
  const DASH = "—";
  // The design's data series colours.
  const SERIES = ["#7fb4ff", "#77e0a8", "#b99bff", "#ffd76e", "#ffad72", "#ff8f9c"];
  const LABELS = { cpu: "CPU", memory: "Memory", storage: "Storage", temperature: "CPU temp" };
  const HISTORY = [["cpu", "CPU"], ["memory", "Memory"], ["temperature", "Temperature"]];
  const WINDOWS = [["5m", "5 min", 5 * 60_000], ["15m", "15 min", 15 * 60_000]];
  const SECTIONS = { node: ["Nodes", "server"], qemu: ["VMs", "app"], lxc: ["LXCs", "board"], storage: ["Storage", "disk"] };
  const SECTION_LIST = { node: "nodes", qemu: "vms", lxc: "lxcs", storage: "storages" };

  // What a viewer picks in the widget lasts until the page reloads, as Homarr's preferences
  // do: per item, the tab, the attention filter, the chart's metric and window, the cluster.
  const session = new Map();
  const stateOf = (ctx) => {
    const key = ctx.item.id || "preview";
    if (!session.has(key)) session.set(key, {});
    return session.get(key);
  };
  // The cluster section shown stays chosen in this browser (Homarr keeps it in local storage).
  const sectionKey = (ctx, id) => `hearth:health-section:${ctx.item.id}:${id}`;
  const readSection = (ctx, id) => { try { return localStorage.getItem(sectionKey(ctx, id)); } catch { return null; } };
  const saveSection = (ctx, id, v) => { try { localStorage.setItem(sectionKey(ctx, id), v); } catch { /* private mode */ } };

  const known = (v) => typeof v === "number" && Number.isFinite(v);
  const pct = (v) => (known(v) ? `${v.toFixed(1)}%` : DASH);
  // Homarr's temperature(): one decimal, and a reading that rounds to zero without a minus sign.
  const temp = (c, f) => {
    if (!known(c)) return DASH;
    const s = (f ? c * 1.8 + 32 : c).toFixed(1);
    return `${Number(s) === 0 ? "0.0" : s}°${f ? "F" : "C"}`;
  };
  const plural = (n, one, many) => `${n} ${n === 1 ? one : many}`;
  const time = (ms, seconds = false) => new Date(ms).toLocaleTimeString(undefined,
    seconds ? { hour: "numeric", minute: "2-digit", second: "2-digit" } : { hour: "numeric", minute: "2-digit" });
  /** When a reading was received: the time, with the date when it wasn't today. */
  const stamp = (ms, seconds = false) => {
    const d = new Date(ms);
    if (d.toDateString() === new Date().toDateString()) return time(ms, seconds);
    return `${d.toLocaleDateString(undefined, { month: "short", day: "numeric" })} ${time(ms, seconds)}`;
  };

  /** Homarr's uptime: "3d 4h", "4h 12m" or "12m". */
  function uptime(secs) {
    if (!known(secs) || secs < 0) return DASH;
    const d = Math.floor(secs / 86400), hh = Math.floor((secs % 86400) / 3600), m = Math.floor((secs % 3600) / 60);
    if (d > 0) return `${d}d ${hh}h`;
    if (hh > 0) return `${hh}h ${m}m`;
    return `${m}m`;
  }

  function alertLabel(a) {
    switch (a.type) {
      case "reboot": return "Restart required";
      case "updates": return plural(a.count, "update available", "updates available");
      case "storage": return plural(a.count, "storage warning", "storage warnings");
      case "capacity": return a.count === 1 ? "High storage usage" : `High usage on ${a.count} volumes`;
      case "cpu": return "High CPU usage";
      default: return "High memory usage";
    }
  }

  /** What a system's dot and status line say: ok, attention or na (unavailable or stale). */
  const state = (s) => (!s.snapshot.available || s.stale ? "na" : s.snapshot.alerts.length ? "attention" : "ok");
  function status(s) {
    if (!s.snapshot.available) return "Unavailable";
    if (s.stale) return "Stale";
    return s.snapshot.alerts.length ? alertLabel(s.snapshot.alerts[0]) : "";
  }

  /** Homarr's glance reading of one metric, or null when the system didn't report it. */
  function reading(s, metric, o) {
    const snap = s.snapshot;
    const level = (v, limit) => (v >= limit ? "hot" : "");
    switch (metric) {
      case "cpu":
        return known(snap.cpuPercent) ? { value: pct(snap.cpuPercent), percent: snap.cpuPercent, level: level(snap.cpuPercent, o.cpuThreshold) } : null;
      case "memory": {
        const m = snap.memory;
        return m ? { value: pct(m.percent), percent: m.percent, level: level(m.percent, o.memoryThreshold), context: `${Hearth.bytes(m.used)} / ${Hearth.bytes(m.total)}` } : null;
      }
      case "storage": {
        const v = snap.fullestVolume;
        if (v && known(v.percent)) return { value: pct(v.percent), percent: v.percent, level: level(v.percent, o.storageThreshold), context: v.name };
        if (snap.storageHealth === "healthy") return { value: "Healthy" };
        if (snap.storageHealth === "attention") return { value: "Needs attention", level: "hot" };
        return null;
      }
      case "temperature":
        return known(snap.temperature) ? { value: temp(snap.temperature, o.fahrenheit) } : null;
      default:
        return null;
    }
  }

  /** "Glances · up 3d 4h": the provider (unless the name already says it) and the uptime. */
  function details(s, o) {
    const out = [];
    if (s.displayName === s.integration.name) out.push(s.provider);
    if (o.showUptime && s.info && known(s.info.uptime)) out.push(`up ${uptime(s.info.uptime)}`);
    return out;
  }

  // --- charts --------------------------------------------------------------------------------

  const SVG = "http://www.w3.org/2000/svg";
  const svgEl = (tag, attrs = {}) => {
    const el = document.createElementNS(SVG, tag);
    for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
    return el;
  };

  /** A line per series over [from, to], with gaps where there was no reading. A legend follows
   *  the pointer. series: [{ name, color, points: [[time, value|null]] }]. */
  function lineChart({ series, from, to, max, format, plotHeight = 110 }) {
    const { h } = Hearth;
    const W = 320, H = 100;
    const span = Math.max(1, to - from);
    const x = (t) => ((t - from) / span) * W;
    const y = (v) => H - (Math.max(0, Math.min(max, v)) / max) * H;
    const svg = svgEl("svg", { viewBox: `0 0 ${W} ${H}`, preserveAspectRatio: "none", class: "bz-svg" });
    for (const frac of [0.25, 0.5, 0.75]) svg.append(svgEl("line", { x1: 0, x2: W, y1: H * frac, y2: H * frac, class: "bz-gl" }));
    for (const ser of series) {
      const segments = [];
      let run = [];
      for (const [t, v] of ser.points) {
        if (t < from) continue;
        if (!known(v)) { if (run.length) segments.push(run); run = []; continue; }
        run.push([x(t), y(v)]);
      }
      if (run.length) segments.push(run);
      for (const seg of segments) {
        // A lone reading between gaps still shows, as a short dash.
        const pts = seg.length === 1 ? [[seg[0][0] - 1.5, seg[0][1]], [seg[0][0] + 1.5, seg[0][1]]] : seg;
        svg.append(svgEl("polyline", {
          points: pts.map(([a, b]) => `${a.toFixed(1)},${b.toFixed(1)}`).join(" "),
          fill: "none", stroke: ser.color, "stroke-width": 1.6, "stroke-linejoin": "round", "vector-effect": "non-scaling-stroke",
        }));
      }
    }
    const cursor = svgEl("line", { x1: 0, x2: 0, y1: 0, y2: H, class: "bz-cursor", visibility: "hidden" });
    svg.append(cursor);
    const legend = h("div.bz-legend");
    const when = h("small.bz-when");
    // Each series' reading nearest to `t` (within half a minute), or its latest one.
    const at = (ser, t) => {
      let best = null;
      for (const p of ser.points) {
        if (p[0] < from) continue;
        if (t === null) { if (known(p[1])) best = p; continue; }
        if (Math.abs(p[0] - t) <= 30_000 && (!best || Math.abs(p[0] - t) < Math.abs(best[0] - t))) best = p;
      }
      return best && known(best[1]) ? best[1] : null;
    };
    const show = (t) => {
      when.textContent = t === null ? "Latest" : time(t, true);
      legend.replaceChildren(...series.map((ser) => {
        const v = at(ser, t);
        return h("span", h("i", { style: { background: ser.color } }), ser.name, " ", h("b", v === null ? DASH : format(v)));
      }));
    };
    show(null);
    const plot = h("div.bz-plot.hm-plot", { style: plotHeight ? { height: `${plotHeight}px` } : null }, svg, h("small.bz-max", format(max)));
    plot.addEventListener("pointermove", (e) => {
      const r = svg.getBoundingClientRect();
      const frac = Math.max(0, Math.min(1, (e.clientX - r.left) / (r.width || 1)));
      cursor.setAttribute("x1", frac * W); cursor.setAttribute("x2", frac * W); cursor.setAttribute("visibility", "visible");
      show(from + frac * span);
    });
    plot.addEventListener("pointerleave", () => { cursor.setAttribute("visibility", "hidden"); show(null); });
    return h("div.hm-chart", plot, h("div.bz-axis", h("small", time(from)), when, h("small", "Now")), legend);
  }

  /** The chart scale and format of a history metric. */
  function scale(metric, values, o) {
    if (metric !== "temperature") return { max: 100, format: (v) => `${Math.round(v)}%` };
    const conv = (c) => (o.fahrenheit ? c * 1.8 + 32 : c);
    const top = Math.max(o.fahrenheit ? 120 : 50, ...values.filter(known).map(conv));
    return { max: Math.ceil((top * 1.1) / 10) * 10, format: (v) => temp(o.fahrenheit ? (v - 32) / 1.8 : v, o.fahrenheit), conv };
  }

  /** History points of one metric, converted for display. */
  function points(s, metric, conv) {
    return s.history.map((p) => [p.time, p.unavailable || !known(p[metric]) ? null : conv ? conv(p[metric]) : p[metric]]);
  }

  // --- the widget ----------------------------------------------------------------------------

  /** The space the content has, in pixels, less the item's padding. The height comes from the
   *  grid as well as the element, as in speedtesttracker.js: on a narrowed grid items shrink to
   *  their content (fitGrid in board.js), and measuring only that would pick a smaller layout
   *  on every refresh. Its grid height, less the item's title, is what it would have had. */
  function measure(ctx) {
    const width = ctx.el.clientWidth || 300;
    const { w, h: hh } = ctx.item;
    const margins = 16; // the grid's margin around the card, and its border
    const title = ctx.el.parentElement?.querySelector(":scope > .item-title");
    const estimate = w > 0 ? (hh * (width + margins)) / w - margins - (title?.offsetHeight || 0) : 0;
    return { w: Math.max(80, width - 28), h: Math.max(40, Math.max(ctx.el.clientHeight, estimate) - 24) };
  }

  Hearth.widget("healthMonitoring", {
    render(ctx) {
      const { h, bytes, sheet } = Hearth;
      const { pending, errors, note, meter, needsIntegrations, icon, put } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      Hearth.W.sized(ctx);
      const rerender = () => Hearth.widgets.healthMonitoring.render(ctx);
      const o = ctx.options;
      const st = stateOf(ctx);
      const d = ctx.data || {};
      const systems = d.systems || [];
      const clusters = d.clusters || [];
      const metrics = d.metrics || [];
      // The space the content has, in pixels (the grid size until the item is laid out).
      const box = measure(ctx);
      const segmented = (choices, current, pick, label) => h("div.segmented.hm-seg.no-drag", { role: "group", "aria-label": label },
        choices.map(([v, l]) => h("button" + (v === current ? ".active" : ""), {
          type: "button", "aria-pressed": String(v === current), data: { key: `${label}:${v}` }, onclick: () => pick(v),
        }, l)));
      const dot = (s) => h("span.hm-dot." + state(s), { "aria-hidden": "true" });
      const windowMs = () => (WINDOWS.find(([k]) => k === (st.window || o.historyWindow)) || WINDOWS[0])[2];

      // --- system: details sheet ------------------------------------------------------------
      const detailBody = (s) => {
        const snap = s.snapshot;
        const info = s.info || {};
        const head = h("div.hm-detail-status", dot(s),
          h("span", [status(s) || "Healthy", s.provider, s.updatedAt ? `${s.stale ? "Last reading" : "Updated"} ${stamp(s.updatedAt, true)}` : null].filter(Boolean).join(" · ")));
        const alerts = snap.alerts.length > 1 ? h("ul.hm-alerts", snap.alerts.map((a) => h("li", alertLabel(a)))) : null;
        const err = s.error ? h("p.hm-error", s.stale ? `Couldn't refresh: ${s.error}` : s.error) : null;
        if (!snap.available) return [head, err, note("This system couldn't be reached. Check its integration's address and credentials.")];
        // Every metric, in the chosen order first.
        const order = [...metrics, ...Object.keys(LABELS).filter((m) => !metrics.includes(m))];
        const cells = order.map((m) => {
          const r = reading(s, m, o);
          return h("div.hm-reading", h("small", LABELS[m]), h("b", r ? r.value : DASH),
            r && known(r.percent) ? meter(r.percent, r.level) : null, r && r.context ? h("small.hm-context", r.context) : null);
        });
        // History: the window picker and a chart per metric the system reports.
        const span = windowMs();
        const to = d.now || Date.now();
        const charts = HISTORY.filter(([m]) => s.history.some((p) => known(p[m]))).map(([m, label], i) => {
          const sc = scale(m, s.history.map((p) => p[m]), o);
          return h("section.hm-history-chart", h("b", label),
            lineChart({ series: [{ name: label, color: SERIES[i], points: points(s, m, sc.conv) }], from: to - span, to, max: sc.max, format: sc.format, plotHeight: 90 }));
        });
        const history = h("section.hm-detail-section",
          h("header", h("h3", "Recent activity"), segmented(WINDOWS.map(([k, l]) => [k, l]), st.window || o.historyWindow, (v) => { st.window = v; rerender(); }, "History window")),
          charts.length ? h("div.hm-history-charts", charts) : note("Collecting readings…"),
          h("small.hm-hint", "Readings Hearth has received from this system since it last started."));
        // Storage: each volume with its use and health.
        const scopeLabel = { disk: "Disk health", pool: "Pool health", volume: "Volume health" }[snap.capabilities.healthScope];
        const volumes = snap.volumes.map((v) => {
          const health = v.health === "healthy" ? h("span.hm-smart.ok", { title: scopeLabel }, icon("check"), "Healthy")
            : v.health === "attention" ? h("span.hm-smart.bad", { title: scopeLabel }, icon("x"), "Needs attention")
              : scopeLabel ? h("small.hm-na", "Health not reported") : null;
          return h("div.hm-disk",
            h("div.hm-disk-head", h("span.hm-disk-name", icon("disk"), v.name),
              h("span.hm-disk-status", health, known(v.temperature) ? h("small", temp(v.temperature, o.fahrenheit)) : null)),
            known(v.percent) ? meter(v.percent, v.percent >= o.storageThreshold ? "hot" : "") : null,
            h("div.hm-disk-foot", known(v.percent) ? h("small", pct(v.percent)) : null,
              h("small", known(v.used) && known(v.free) ? `${bytes(v.used)} used · ${bytes(v.free)} free` : "Capacity not reported")));
        });
        const storage = o.fileSystem !== false || metrics.includes("storage")
          ? h("section.hm-detail-section", h("header", h("h3", "Storage")), volumes.length ? volumes : note("No storage information is available."))
          : null;
        // Details, as the old information list had them.
        const caps = snap.capabilities;
        const load = info.loadAverage ? info.loadAverage.map((v) => (!known(v) ? DASH : caps.loadUnit === "percent" ? pct(v) : v.toFixed(2))).join(" / ") : null;
        const rows = [
          ["Processor", info.cpuModelName],
          ["Memory", known(info.memoryTotal) ? bytes(info.memoryTotal) : null],
          ["Version", info.version],
          ["Uptime", known(info.uptime) ? uptime(info.uptime) : null],
          [caps.loadUnit === "percent" ? "Average CPU · 1 / 5 / 15 min" : "Load average · 1 / 5 / 15 min", load],
          ["Updates", caps.updates && known(info.availablePkgUpdates) ? plural(info.availablePkgUpdates, "update available", "updates available") : null],
          ["Restart", caps.reboot && typeof info.rebootRequired === "boolean" ? (info.rebootRequired ? "Restart required" : "Not needed") : null],
        ].filter(([, v]) => v);
        const facts = h("section.hm-detail-section", h("header", h("h3", "Info")),
          h("dl.hm-facts", rows.map(([k, v]) => [h("dt", k), h("dd", v)])));
        return [head, alerts, err, h("div.hm-readings.hm-detail-readings", cells), history, storage, facts];
      };
      const openDetail = (id) => {
        const s = systems.find((x) => x.integration.id === id);
        if (!s || ctx.editing) return;
        const body = h("div.hm-detail", detailBody(s));
        st.detail = { id, body };
        sheet({ title: s.displayName, body, wide: true, actions: [{ label: "Close" }], onClose: () => { if (st.detail && st.detail.body === body) st.detail = null; } });
      };
      // An open sheet follows the new readings, keeping keyboard focus on the same control and
      // the scroll position. While the pointer is over a chart it waits, so the legend and
      // cursor the person is reading stay put; the next refresh catches up.
      const openBody = st.detail && st.detail.body;
      if (openBody && openBody.isConnected && !openBody.querySelector(".hm-plot:hover")) {
        const s = systems.find((x) => x.integration.id === st.detail.id);
        if (s) {
          const active = document.activeElement;
          const key = openBody.contains(active) && active.dataset ? active.dataset.key : null;
          const scroller = openBody.closest(".fields");
          const top = scroller ? scroller.scrollTop : 0;
          put(openBody, detailBody(s));
          if (scroller) scroller.scrollTop = top;
          if (key) {
            const again = [...openBody.querySelectorAll("[data-key]")].find((el) => el.dataset.key === key);
            if (again) again.focus();
          }
        }
      }

      // --- system: a tile -------------------------------------------------------------------
      // Homarr's SystemTile: as many readings as fit across (two rows when it's tall), the rest
      // on one line below when there's room.
      const tile = (s, size, standalone = false) => {
        const all = metrics.map((m) => [m, reading(s, m, o)]).filter(([, r]) => r);
        const compact = o.density === "compact" || size.h < 110;
        const roomy = size.h >= 185 && o.density !== "compact";
        const colW = compact ? 67 : o.density === "comfortable" ? 100 : 80;
        const cols = Math.max(1, Math.min(4, Math.floor(size.w / colW)));
        const capacity = cols * (roomy && size.h >= 250 ? 2 : 1);
        const primary = all.slice(0, capacity);
        const rest = all.slice(capacity);
        const sub = roomy ? [status(s), ...details(s, o)].filter(Boolean).join(" · ") : status(s);
        const describe = [status(s), ...details(s, o), ...all.map(([m, r]) => `${LABELS[m]} ${r.value}`)].filter(Boolean).join(", ");
        return h("button.hm-tile." + state(s) + (compact ? ".compact" : "") + (roomy ? ".roomy" : "") + (standalone ? ".standalone" : ""), {
          type: "button", title: describe, "aria-label": `Details for ${s.displayName}: ${describe}`, onclick: () => openDetail(s.integration.id),
        },
        h("span.hm-tile-head", dot(s), h("b.hm-name", s.displayName), icon("chevron")),
        sub ? h("small.hm-sub", sub) : null,
        primary.length ? h("span.hm-readings", { style: { gridTemplateColumns: `repeat(${Math.min(primary.length, cols)}, minmax(0, 1fr))` } },
          primary.map(([m, r]) => h("span.hm-reading", h("small", LABELS[m]), h("b", r.value),
            !compact && known(r.percent) ? meter(r.percent, r.level) : null,
            roomy && r.context ? h("small.hm-context", r.context) : null))) : null,
        !s.snapshot.available && size.h >= 115 ? h("small.hm-sub", "This system couldn't be reached. Check its connection.") : null,
        s.snapshot.available && !all.length ? h("small.hm-sub", "None of the chosen metrics are reported by this system.") : null,
        roomy && rest.length ? h("small.hm-sub", rest.map(([m, r]) => `${LABELS[m]} ${r.value}`).join(" · ")) : null);
      };

      // --- system: several ------------------------------------------------------------------
      const attention = systems.filter((s) => s.attention);
      const filterOn = (st.filter || o.healthFilter) === "attention";
      const filterBar = () => (attention.length || filterOn
        ? segmented([["all", "All systems"], ["attention", `Needs attention (${attention.length})`]], filterOn ? "attention" : "all",
          (v) => { st.filter = v; rerender(); }, "Show systems")
        : null);
      const shown = filterOn ? attention : systems;
      const empty = () => note(filterOn ? "No systems need attention." : "No health information yet.");

      // Homarr's SystemFleet: rows with a column per metric, or cards.
      const fleet = () => {
        if (!shown.length) return [filterBar(), empty()];
        if (o.presentation === "cards") {
          const size = o.density === "compact" ? { w: 165, h: 94 } : o.density === "comfortable" ? { w: 300, h: 174 } : { w: 245, h: 138 };
          const cols = Math.max(1, Math.min(shown.length, Math.floor((box.w + 6) / (size.w + 6))));
          const w = Math.floor((box.w - (cols - 1) * 6) / cols);
          return [filterBar(), h("div.hm-cards", { style: { gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))` } },
            shown.map((s) => h("div.hm-card", { style: { minHeight: `${Math.min(size.h, 140)}px` } }, tile(s, { w: w - 16, h: size.h }))))];
        }
        const narrow = box.w < 560;
        const limit = Math.max(1, Math.floor((narrow ? box.w : box.w - 130) / (narrow ? 108 : 90)));
        const columns = metrics.filter((m) => shown.some((s) => reading(s, m, o))).slice(0, limit);
        const compact = o.density === "compact" || (o.density !== "comfortable" && box.h < 150);
        const template = `minmax(0, 1.5fr)${" minmax(0, 1fr)".repeat(columns.length)}`;
        const labels = !narrow && box.h >= 140
          ? h("div.hm-row.hm-row-labels", { style: { gridTemplateColumns: template } }, h("small", "System"), columns.map((m) => h("small", LABELS[m])))
          : null;
        const rows = shown.map((s) => {
          let cols = columns;
          if (narrow) {
            cols = metrics.filter((m) => reading(s, m, o)).slice(0, limit);
            // With the automatic order, a reading that's raising the alarm comes first.
            const alert = (s.snapshot.alerts[0] || {}).type;
            const hot = { capacity: "storage", cpu: "cpu", memory: "memory" }[alert];
            if (!(o.metricOrder || []).length && !s.stale && hot && metrics.includes(hot) && !cols.includes(hot)) cols = [hot, ...cols.slice(0, limit - 1)];
          }
          const sub = [status(s), ...details(s, o)].filter(Boolean).join(" · ");
          const cells = cols.map((m) => {
            const r = reading(s, m, o);
            return h("span.hm-cell", { title: r && r.context ? `${LABELS[m]}: ${r.value} · ${r.context}` : LABELS[m] },
              narrow ? h("small", LABELS[m]) : null, h("b", r ? r.value : DASH),
              !compact && r && known(r.percent) ? meter(r.percent, r.level) : null);
          });
          const describe = [sub, ...cols.map((m) => `${LABELS[m]} ${(reading(s, m, o) || { value: "not reported" }).value}`)].filter(Boolean).join(", ");
          return h("button.hm-row." + state(s) + (narrow ? ".narrow" : "") + (compact ? ".compact" : ""), {
            type: "button", style: narrow ? null : { gridTemplateColumns: template }, title: describe,
            "aria-label": `Details for ${s.displayName}: ${describe}`, onclick: () => openDetail(s.integration.id),
          },
          h("span.hm-ident", dot(s), h("span.hm-ident-text", h("b.hm-name", s.displayName), sub && !compact ? h("small.hm-sub", sub) : null)),
          narrow ? h("span.hm-cells", cells) : cells);
        });
        return [filterBar(), h("div.hm-fleet", labels, rows)];
      };

      // The System info table's rows, with this widget's names and statuses.
      const table = () => {
        const columns = metrics.map((m) => ({ cpu: "showCpu", memory: "showMemory", storage: "showDisk", temperature: "showTemp" })[m]);
        if (o.showUptime) columns.push("showUptime");
        const rows = shown.filter((s) => s.row).map((s) => ({
          ...s.row,
          statusDot: !s.snapshot.available ? "down" : s.stale ? "paused" : s.snapshot.alerts.length ? "warn" : "up",
          statusLabel: status(s) || "Available",
          statusDetail: s.stale && s.updatedAt ? `Last known reading · ${stamp(s.updatedAt)}` : "",
        }));
        if (!rows.length) return [filterBar(), empty()];
        return [filterBar(), Hearth.systemTable(ctx, rows, { columns, fahrenheit: o.fahrenheit, sortBy: "", sortDirection: "asc" }, (r) => openDetail(r.integrationId))];
      };

      // Homarr's history comparison: every system on one chart of the chosen metric.
      const comparison = () => {
        const to = d.now || Date.now();
        const span = windowMs();
        const observed = HISTORY.filter(([m]) => shown.some((s) => s.history.some((p) => p.time >= to - span && known(p[m]))));
        if (!observed.length) return null;
        const metric = observed.some(([m]) => m === st.metric) ? st.metric : observed[0][0];
        const sc = scale(metric, shown.flatMap((s) => s.history.map((p) => p[metric])), o);
        const series = shown.map((s, i) => ({ name: s.displayName, color: SERIES[i % SERIES.length], points: points(s, metric, sc.conv) }));
        // The plot takes the height the controls, legend and names leave (see the CSS).
        return h("div.hm-compare",
          h("div.hm-chart-bar", filterBar(),
            segmented(observed, metric, (v) => { st.metric = v; rerender(); }, "Chart metric"),
            segmented(WINDOWS.map(([k, l]) => [k, l]), st.window || o.historyWindow, (v) => { st.window = v; rerender(); }, "History window")),
          lineChart({ series, from: to - span, to, max: sc.max, format: sc.format, plotHeight: null }),
          h("div.hm-chart-names", shown.map((s, i) => h("button.hm-chart-name", { type: "button", onclick: () => openDetail(s.integration.id) },
            h("i", { style: { background: SERIES[i % SERIES.length] } }), s.displayName))));
      };

      const systemView = () => {
        if (!systems.length) return note("No health information yet.");
        const p = o.presentation;
        let body = null;
        if (p === "table") body = table();
        else if (p === "history" && box.w >= 290 && box.h >= 210) body = comparison();
        if (!body && systems.length === 1 && p !== "list" && p !== "table" && p !== "history" && !filterOn) {
          body = tile(systems[0], box, true);
        }
        return [body || fleet(), errors(systems.filter((s) => !s.snapshot.available))];
      };

      // --- cluster --------------------------------------------------------------------------
      const capacityCell = (label, cap, context) => {
        const v = cap ? (cap.used / cap.total) * 100 : null;
        return h("div.hm-reading", h("small", label), h("b", pct(v)), known(v) ? meter(v, v >= 90 ? "hot" : "") : null,
          h("small.hm-context", cap ? context(cap) : "Not reported"));
      };
      const resourceDetail = (r) => {
        const cap = (used, total) => (known(used) && known(total) ? `${bytes(used)} / ${bytes(total)}` : DASH);
        const rows = r.type === "storage"
          ? [["Status", r.status], ["Node", r.node], ["Plugin", r.storagePlugin], ["Sharing", typeof r.isShared === "boolean" ? (r.isShared ? "Shared" : "Local") : null],
            ["Used", cap(r.used, r.total)], ["Use", pct(r.percent.storage)]]
          : [["Status", r.status], [r.type === "node" ? "Node" : "Runs on", r.node], ["VM ID", r.vmId], ["Cores", known(r.cpu.cores) ? String(r.cpu.cores) : null],
            ["CPU", pct(r.percent.cpu)], ["Memory", `${pct(r.percent.memory)} · ${cap(r.memory.used, r.memory.total)}`],
            ["Disk", `${pct(r.percent.storage)} · ${cap(r.storage.used, r.storage.total)}`],
            ["Uptime", known(r.uptime) && r.uptime > 0 ? uptime(r.uptime) : null], ["HA state", r.haState],
            ["Network", known(r.network && r.network.in) ? `${bytes(r.network.in)} received · ${bytes(r.network.out)} sent` : null],
            ["Disk I/O", known(r.storage.read) ? `${bytes(r.storage.read)} read · ${bytes(r.storage.write)} written` : null]];
        sheet({ title: r.name, body: h("dl.hm-facts", rows.filter(([, v]) => v !== null && v !== undefined && v !== "").map(([k, v]) => [h("dt", k), h("dd", String(v))])), actions: [{ label: "Close" }] });
      };
      const resourceTable = (type, list) => {
        if (!list.length) return note("No resources in this section.");
        const metricsShown = type === "storage" ? ["storage"]
          : [o.cpu !== false ? "cpu" : null, o.memory !== false ? "memory" : null, box.w >= 520 ? "storage" : null].filter(Boolean);
        const label = { cpu: "CPU", memory: "Memory", storage: type === "storage" ? "Used" : "Disk" };
        const sorted = [...list].sort((a, b) => a.name.localeCompare(b.name));
        const cell = (v) => h("td.hm-pct", h("span", pct(v)), known(v) ? meter(v, v >= 90 ? "hot" : "") : null);
        return h("table.hm-table",
          h("thead", h("tr", h("th", "Name"), metricsShown.map((m) => h("th", label[m])))),
          h("tbody", sorted.map((r) => h("tr.clickable", {
            tabindex: ctx.editing ? null : "0",
            title: [r.name, r.status, r.type !== "node" ? r.node : null].filter(Boolean).join(" · "),
            onclick: () => { if (!ctx.editing) resourceDetail(r); },
            onkeydown: (e) => { if ((e.key === "Enter" || e.key === " ") && !ctx.editing) { e.preventDefault(); resourceDetail(r); } },
          }, h("td", h("span.hm-res-dot." + (r.isRunning ? "on" : "off")), r.name, r.type !== "node" && r.node ? h("small.hm-sub", ` ${r.node}`) : null),
          metricsShown.map((m) => cell(r.percent[m]))))));
      };
      const clusterPanel = (c) => {
        const data = c.data;
        const id = c.integration.id;
        const sections = data.sections || [];
        const saved = readSection(ctx, id);
        const current = sections.find((s) => s.key === saved) || sections[0];
        const pick = (v) => { saveSection(ctx, id, v); rerender(); };
        const showCapacity = box.h >= 230 && (o.cpu !== false || o.memory !== false);
        const meta = [o.showUptime && known(data.longestUptime) ? `Up ${uptime(data.longestUptime)}` : null, `${data.nodesActive} / ${data.nodes.length} nodes active`].filter(Boolean).join(" · ");
        let picker = null;
        if (current && box.w < 420) {
          picker = h("select.hm-select.no-drag", { "aria-label": "Cluster resources", onchange: (e) => pick(e.target.value) },
            sections.map((s) => h("option", { value: s.key, selected: s.key === current.key }, `${SECTIONS[s.key][0]} · ${s.active}/${s.total}${s.state === "attention" ? " · needs attention" : ""}`)));
        } else if (current) {
          picker = h("div.segmented.hm-seg.no-drag", { role: "group", "aria-label": "Cluster resources" }, sections.map((s) => h("button" + (s.key === current.key ? ".active" : ""), {
            type: "button", "aria-pressed": String(s.key === current.key), onclick: () => pick(s.key),
            title: s.state === "attention" ? "Needs attention" : s.state === "healthy" ? "Healthy" : "No resources",
          }, SECTIONS[s.key][0], h("b.hm-count." + s.state, `${s.active}/${s.total}`))));
        }
        return h("section.hm-cluster",
          h("header.hm-cluster-head", h("b.hm-name", c.integration.name), h("small.hm-sub", meta)),
          showCapacity ? h("div.hm-readings.hm-capacity",
            o.cpu !== false ? capacityCell("CPU", data.capacity.cpu, (cap) => plural(cap.total, "core", "cores")) : null,
            o.memory !== false ? capacityCell("Memory", data.capacity.memory, (cap) => `${bytes(cap.used)} / ${bytes(cap.total)}`) : null) : null,
          picker,
          current ? resourceTable(current.key, data[SECTION_LIST[current.key]] || []) : null);
      };
      const clusterView = () => {
        if (!clusters.length) return note("No cluster information yet.");
        const chosen = clusters.find((c) => c.integration.id === st.cluster) || clusters[0];
        const picker = clusters.length > 1
          ? h("select.hm-select.no-drag", { "aria-label": "Cluster", onchange: (e) => { st.cluster = e.target.value; rerender(); } },
            clusters.map((c) => h("option", { value: c.integration.id, selected: c === chosen },
              `${c.integration.name}${!c.data ? " · unavailable" : c.data.attention ? " · needs attention" : ""}`)))
          : null;
        const body = chosen.data ? clusterPanel(chosen)
          : note(`${chosen.integration.name} couldn't be reached. Check its connection and permissions.`);
        return [picker, body, errors(clusters)];
      };

      // --- layout ---------------------------------------------------------------------------
      if (!clusters.length) return put(ctx.el, h("div.health-monitoring", systemView()));
      if (!systems.length) return put(ctx.el, h("div.health-monitoring", clusterView()));
      const tabs = o.tabOrder === "cluster-first" ? ["cluster", "system"] : ["system", "cluster"];
      st.tab = st.tab || o.defaultTab || "system";
      const warn = clusters.some((c) => !c.data || c.data.attention);
      const bar = h("div.segmented.hm-tabs.no-drag", { role: "group", "aria-label": "View" }, tabs.map((t) => h("button" + (st.tab === t ? ".active" : ""), {
        type: "button", "aria-pressed": String(st.tab === t), onclick: () => { st.tab = t; rerender(); },
      }, t === "system" ? "System" : "Cluster", t === "cluster" && warn ? h("span.hm-dot.attention", { title: "Needs attention" }) : null)));
      put(ctx.el, h("div.health-monitoring", bar, h("div.hm-tab-body", st.tab === "cluster" ? clusterView() : systemView())));
    },
  });
})();
