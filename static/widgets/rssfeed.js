// The "rssFeed" widget: the latest posts from the chosen feeds.
Hearth.widget("rssFeed", {
  render(ctx) {
    const { h, ago } = Hearth;
    const { pending, note } = Hearth.W;
    if (pending(ctx)) return;
    const o = ctx.options;
    const posts = ctx.data.posts || [];
    const thumbW = Number(o.thumbnailWidth) || 140;
    const thumbH = Number(o.thumbnailHeight) || 140;
    const imageAttrs = { alt: "", loading: "lazy", decoding: "async", referrerPolicy: "no-referrer" };
    const list = h("ol.feed", { dir: o.enableRtl ? "rtl" : null }, posts.map((p) => h("li",
      h("a.feed-post", { href: p.link, target: "_blank", rel: "noopener" },
        !o.hideBackgroundImage && p.image ? h("img.feed-bg", { ...imageAttrs, src: p.image, fetchPriority: "low" }) : null,
        o.showPosterImage && p.image
          ? h("img.feed-image", { ...imageAttrs, src: p.image, style: { width: `${thumbW}px`, aspectRatio: `${thumbW} / ${thumbH}` } })
          : null,
        h("span.feed-text",
          h("span.feed-meta", o.hideFeedTitle ? null : p.feed, p.published ? h("time", { datetime: p.published }, ago(p.published)) : null),
          h("b.feed-title", p.title),
          o.hideDescription || !p.description ? null : h("span.feed-desc", { style: { WebkitLineClamp: o.textLinesClamp } }, p.description))))));
    const errs = (ctx.data.errors || []).map((e) => h("p", `${e.url}: ${e.error}`));
    Hearth.W.put(ctx.el, posts.length ? list : note("No posts yet."), errs.length ? h("div.widget-errors", errs) : null);
  },
});
