// The "mediaMissing" widget: wanted media, or what's downloading for it.
Hearth.widget("mediaMissing", {
  render(ctx) {
    const { h } = Hearth;
    const { pending, errors, note, needsIntegrations, meter } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const { view, results } = ctx.data;
    const items = results.flatMap((r) => (r.data ? r.data.items.map((i) => ({ ...i, integration: r.integration })) : []));
    const total = results.reduce((s, r) => s + (r.data ? r.data.totalCount : 0), 0);
    const label = (i) => i.seasonNumber !== null && i.seasonNumber !== undefined ? `S${String(i.seasonNumber).padStart(2, "0")}E${String(i.episodeNumber).padStart(2, "0")} · ${i.title}` : i.title;
    Hearth.W.put(ctx.el, h("div.missing",
      h("header.dl-head", h("span", view === "queue" ? `${total} in the queue` : `${total} wanted`)),
      items.length ? h("ul.media-list", items.map((i) => h("li", h("a.media-row", { href: i.link, target: "_blank", rel: "noopener" },
        i.imageUrl ? h("img", { src: i.imageUrl, alt: "", loading: "lazy", referrerPolicy: "no-referrer" }) : h("span.poster-pad"),
        h("span", h("b", i.seriesTitle || i.title), h("small", i.seriesTitle ? label(i) : (i.year || "")),
          view === "queue" ? h("small", `${i.status}${i.timeLeft ? ", " + i.timeLeft + " left" : ""}`) : null,
          view === "queue" ? meter(i.percentComplete) : null))))) : note(view === "queue" ? "Nothing downloading." : "Nothing missing.")),
      errors(results));
  },
});
