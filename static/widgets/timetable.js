// The "timetable" widget: next departures from a stop (search.ch).
Hearth.widget("timetable", {
  render(ctx) {
    const { h } = Hearth;
    const { pending, note, sized } = Hearth.W;
    if (pending(ctx)) return;
    sized(ctx);
    const d = ctx.data;
    const time = (iso) => new Date(iso).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
    const { w, h: rows } = ctx.item;
    const dense = w <= 2 || rows <= 1;
    const rowsEl = d.entries.length ? d.entries.map((e) => h("li.tt-row",
      h("span.tt-left",
        e.line ? h("span.tt-line" + (e.line.color ? ".colored" : ""), { style: e.line.color ? { background: e.line.color } : null, title: e.line.name }, e.line.name) : null,
        h("span.tt-time", time(e.timestamp), e.delay >= 1 ? h("span.tt-delay", ` +${e.delay}'`) : null),
        h("span.tt-dest", { title: e.location }, e.location)),
      e.platform ? h("span.tt-platform" + (e.platform.hasChanged ? ".changed" : ""), { title: e.platform.hasChanged ? "Platform changed" : "Platform" }, e.platform.name) : null))
      : [h("li", note("No departures right now."))];
    Hearth.W.put(ctx.el, h("div.timetable" + (dense ? ".dense" : ""),
      h("b.tt-title", { title: d.station.name }, `Departures ${d.station.name}`),
      h("ol.tt-list" + (w >= 6 && rows >= 3 ? ".two" : ""), rowsEl),
      w >= 3 && rows >= 3 ? h("small.tt-updated", time(d.timestamp)) : null));
  },
});
