// The "thingport-activityHeatmap" widget: GitHub's contribution graph, as on the Thingport
// profile page. A column per week, darker the busier the day.
(() => {
  const chosen = new Map(); // item id -> { year, data } for a year other than the last 12 months
  const KINDS = [["import", "Imported"], ["upload", "Uploaded"], ["download", "Downloaded"], ["slicer", "Opened in slicer"], ["delete", "Deleted"]];
  const DAY = 86400000;
  const toDate = (iso) => new Date(`${iso}T00:00:00Z`);
  const toIso = (d) => d.toISOString().slice(0, 10);
  const addDays = (iso, n) => toIso(new Date(toDate(iso).getTime() + n * DAY));
  const total = (counts) => Object.values(counts || {}).reduce((s, n) => s + (n || 0), 0);
  /** 0 for none, then 1-4 by share of the busiest day. */
  const level = (n, max) => (n <= 0 || max <= 0 ? 0 : Math.min(4, Math.ceil((n / max) * 4)));

  /** Weeks of 7 days from `from` to `to`, the first starting on `weekStart` (0 = Sunday). */
  function buildWeeks(from, to, weekStart) {
    const lead = (toDate(from).getUTCDay() - weekStart + 7) % 7;
    const weeks = [];
    let date = addDays(from, -lead);
    while (date <= to) {
      const week = [];
      for (let i = 0; i < 7; i++) { week.push({ date, inRange: date >= from && date <= to }); date = addDays(date, 1); }
      weeks.push(week);
    }
    return weeks;
  }

  /** The column each month's label sits over; months with under 3 columns go unlabelled. */
  function monthStarts(weeks) {
    const starts = [];
    weeks.forEach((week, column) => {
      const first = week.find((c) => c.inRange);
      if (!first) return;
      const month = toDate(first.date).getUTCMonth();
      if (starts.at(-1)?.month !== month) starts.push({ column, month });
    });
    return starts.filter((s, i) => (starts[i + 1]?.column ?? weeks.length) - s.column >= 3);
  }

  Hearth.widget("thingport-activityHeatmap", {
    render(ctx) {
      const { h, toast } = Hearth;
      const { pending, needsIntegrations, note, put } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      const o = ctx.options;
      const picked = chosen.get(ctx.item.id);
      const d = picked ? picked.data : ctx.data;
      const r = (d.results || [])[0];
      if (!r) return put(ctx.el, note("No data."));
      if (r.error) return put(ctx.el, note(r.error, "error"));
      const a = r.data;
      const thisYear = Number(d.today.slice(0, 4));

      const byDate = new Map(a.days.map((day) => [day.date, day.counts]));
      const max = Math.max(0, ...a.days.map((day) => total(day.counts)));
      const weekStart = o.weekStart === "monday" ? 1 : 0;
      const allWeeks = buildWeeks(d.from, d.to, weekStart);

      // Square cells sized to the height; when every week can't fit across, the oldest go.
      const W = ctx.el.clientWidth || 600, H = ctx.el.clientHeight || 160;
      const years = (a.years || []).filter((y) => y !== thisYear);
      const showHeader = o.showTitle || o.showTotal || years.length > 0;
      const showWeekdays = W >= 240;
      const availH = H - 16 - (showHeader ? 36 : 0) - (o.showLegend ? 20 : 0) - 18;
      const availW = W - 16 - (showWeekdays ? 32 : 0);
      const byHeight = (availH - 6 * 4) / 7;
      const across = (availW + 3) / allWeeks.length - 3;
      const cell = Math.max(6, Math.min(18, byHeight, across >= 9 ? across : 18));
      const gap = cell >= 14 ? 4 : 3;
      const count = Math.max(1, Math.min(allWeeks.length, Math.floor((availW + gap) / (cell + gap))));
      const weeks = allWeeks.slice(-count);

      const monthName = new Intl.DateTimeFormat(undefined, { month: "short", timeZone: "UTC" });
      const weekdayName = new Intl.DateTimeFormat(undefined, { weekday: "short", timeZone: "UTC" });
      const longDate = new Intl.DateTimeFormat(undefined, { dateStyle: "long", timeZone: "UTC" });
      // Every other row is labelled. 4 January 2026 was a Sunday.
      const rowLabel = (row) => (row % 2 === 1 ? weekdayName.format(new Date(Date.UTC(2026, 0, 4 + ((row + weekStart) % 7)))) : "");

      const tip = (date) => {
        const counts = byDate.get(date) || {};
        const n = total(counts);
        const label = longDate.format(toDate(date));
        const lines = KINDS.filter(([k]) => counts[k]).map(([k, l]) => `${l}: ${counts[k]}`);
        return [n ? `${Hearth.num(n)} ${n === 1 ? "activity" : "activities"} on ${label}` : `No activity on ${label}`, ...lines].join("\n");
      };

      const totalText = d.year
        ? `${Hearth.num(a.total)} ${a.total === 1 ? "activity" : "activities"} in ${d.year}`
        : `${Hearth.num(a.total)} ${a.total === 1 ? "activity" : "activities"} in the last year`;
      const pickYear = async (value) => {
        const year = value === "last" ? null : Number(value);
        try {
          const data = await ctx.action({ year });
          if (year === null) chosen.delete(ctx.item.id); else chosen.set(ctx.item.id, { year, data });
          Hearth.widgets["thingport-activityHeatmap"].render(ctx);
        } catch (e) { toast(e.message); }
      };
      const select = years.length
        ? h("select.tp-year", { onchange: (e) => pickYear(e.target.value), "aria-label": "Year" },
          h("option", { value: "last", selected: !d.year }, "Last 12 months"),
          years.map((y) => h("option", { value: y, selected: d.year === y }, String(y))))
        : null;
      const totalLink = o.showTotal ? h("a.tp-total", { href: a.profileUrl, target: "_blank", rel: "noopener noreferrer" }, totalText) : null;
      const header = showHeader
        ? (o.showTitle ? Hearth.ThingportUI.header(ctx, totalLink || "Activity", select) : h("div.tp-head", totalLink || h("span"), select))
        : null;

      const months = monthStarts(weeks);
      const grid = h("div.tp-grid", weeks.flat().map(({ date, inRange }) => {
        if (!inRange) return h("span");
        return h("span.tp-cell", { title: tip(date), data: { level: level(total(byDate.get(date)), max), ...(date > d.today ? { future: "1" } : {}) } });
      }));
      const calendar = h("div.tp-calendar", { style: { gridTemplateColumns: showWeekdays ? "auto auto" : "auto" } },
        showWeekdays ? h("div") : null,
        h("div.tp-months", { style: { width: `${weeks.length * (cell + gap) - gap}px` } },
          months.map(({ column, month }) => h("span", { style: { left: `${column * (cell + gap)}px` } }, monthName.format(new Date(Date.UTC(2026, month, 1)))))),
        showWeekdays ? h("div.tp-weekdays", Array.from({ length: 7 }, (_, row) => h("span", rowLabel(row)))) : null,
        grid);
      const legend = o.showLegend
        ? h("div.tp-legend", h("span", "Less"), [0, 1, 2, 3, 4].map((l) => h("span.tp-cell", { data: { level: l } })), h("span", "More"))
        : null;
      put(ctx.el, h("div.tp-heatmap", { style: { "--cell": `${cell}px`, "--gap": `${gap}px` } }, header, h("div.tp-heat-body", calendar), legend));
    },
  });
})();
