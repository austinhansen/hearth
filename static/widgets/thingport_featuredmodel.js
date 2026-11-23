// The "thingport-featuredModel" widget: Thingport's model of the day. Homarr spins it in 3D;
// here it is the model's thumbnail.
Hearth.widget("thingport-featuredModel", {
  render(ctx) {
    const { h } = Hearth;
    const { pending, needsIntegrations, note } = Hearth.W;
    const T = Hearth.ThingportUI;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const r = T.first(ctx);
    if (!r) return;
    const m = r.data;
    if (!m) return Hearth.W.put(ctx.el, note("No 3D models to feature yet."));
    const meta = [m.author, T.plural(m.viewCount, "view", "views"), T.plural(m.printCount, "print", "prints")].filter(Boolean).join(" · ");
    const stage = m.thumbnailUrl
      ? h("a.tp-stage", { ...T.link(ctx, m.href), "aria-label": m.name }, h("img", { src: m.thumbnailUrl, alt: "" }))
      : h("div.tp-stage.empty", T.cube(), h("small", "No preview for this model yet."));
    Hearth.W.put(ctx.el, h("div.tp-featured",
      T.header(ctx, "Featured model"),
      stage,
      ctx.options.showDetails ? h("a.tp-details", T.link(ctx, m.href), h("b", { title: m.name }, m.name), h("small", meta)) : null));
  },
});
