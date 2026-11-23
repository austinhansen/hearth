// The "calendar" widget: a month of release dates and events, or an upcoming list.
Hearth.widget("calendar", {
  render(ctx) {
    const { h, icon } = Hearth;
    const { pending, errors, note } = Hearth.W;
    if (pending(ctx)) return;
    const results = ctx.data || [];
    const events = results.flatMap((r) => (r.data || []).map((e) => ({ ...e, integration: r.integration }))).map((e) => ({ ...e, start: new Date(e.startDate) }));
    events.sort((a, b) => a.start - b.start);
    const key = (d) => `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
    const byDay = {};
    for (const e of events) (byDay[key(e.start)] ||= []).push(e);

    const showDay = (day, list) => {
      Hearth.sheet({
        title: day.toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" }),
        wide: true,
        body: h("div.events", list.map((e) => h("article.event",
          e.image ? h("div.event-poster", h("img", { src: e.image.src, alt: "", loading: "lazy", referrerPolicy: "no-referrer" }), e.image.badge ? h("span.badge", e.image.badge.content) : null) : null,
          h("div.event-text",
            h("small", e.subTitle || ""), h("h3", e.title),
            h("small.event-time", e.isAllDay ? "All day" : e.start.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" }), " · ", e.integration.name),
            e.description ? h("p", e.description) : null,
            h("div.inline", (e.links || []).map((l) => h("a.button.small", { href: l.href, target: "_blank", rel: "noopener" }, l.name))))))),
        actions: [{ label: "Close" }],
      });
    };

    if (ctx.options.viewMode === "list") {
      const today = new Date(); today.setHours(0, 0, 0, 0);
      const upcoming = events.filter((e) => e.start >= today).slice(0, 50);
      Hearth.W.put(ctx.el, upcoming.length ? h("ol.cal-list", upcoming.map((e) => h("li", { onclick: () => showDay(e.start, [e]) },
        h("span.cal-date", e.start.toLocaleDateString(undefined, { month: "short", day: "numeric" })),
        h("span", h("b", e.subTitle || e.title), e.subTitle ? h("small", e.title) : null)))) : note("Nothing coming up."), errors(results));
      return;
    }

    const state = ctx.el._cal || (ctx.el._cal = { offset: 0 });
    const now = new Date();
    const month = new Date(now.getFullYear(), now.getMonth() + state.offset, 1);
    const startDow = (month.getDay() + 6) % 7; // weeks start on Monday
    const days = new Date(month.getFullYear(), month.getMonth() + 1, 0).getDate();
    const cells = [];
    for (let i = 0; i < startDow; i++) cells.push(h("span.cal-cell.pad"));
    for (let d = 1; d <= days; d++) {
      const day = new Date(month.getFullYear(), month.getMonth(), d);
      const list = byDay[key(day)] || [];
      const isToday = key(day) === key(now);
      cells.push(h(list.length ? "button.cal-cell.has" : "span.cal-cell", { type: list.length ? "button" : null, class: isToday ? "today" : null, onclick: list.length ? () => showDay(day, list) : null, title: list.map((e) => e.subTitle ? `${e.subTitle}: ${e.title}` : e.title).join("\n") },
        h("span", d), list.length ? h("span.cal-dots", list.slice(0, 3).map((e) => h("i", { style: { background: `var(--c-${e.indicatorColor || "blue"}, var(--accent))` } }))) : null));
    }
    const nav = (n) => () => { state.offset += n; Hearth.widgets.calendar.render(ctx); };
    Hearth.W.put(ctx.el, h("div.calendar",
      ctx.options.hideHeader ? null : h("header.cal-head",
        h("button.icon-button.small", { type: "button", title: "Previous month", onclick: nav(-1) }, icon("chevron-left")),
        h("b", month.toLocaleDateString(undefined, { month: "long", year: "numeric" })),
        h("button.icon-button.small", { type: "button", title: "Next month", onclick: nav(1) }, icon("chevron"))),
      h("div.cal-grid", ["M", "T", "W", "T", "F", "S", "S"].map((d) => h("span.cal-dow", d)), cells)), errors(results));
  },
});
