// The "bookmarks" widget: a titled group of links to apps.
Hearth.widget("bookmarks", {
  render(ctx) {
    const { h } = Hearth;
    const { note, iconImg } = Hearth.W;
    const o = ctx.options;
    const list = (o.items || []).map((id) => ctx.apps[id]).filter(Boolean);
    const host = (u) => { try { return new URL(u).host; } catch { return ""; } };
    const links = list.map((a) => {
      const st = ctx.status[a.id];
      return h(ctx.editing ? "span.bookmark" : "a.bookmark", { href: a.href || null, target: o.openNewTab ? "_blank" : null, rel: "noopener", title: a.description || a.name },
        o.hideIcons ? null : iconImg(a.iconUrl, a.name, "small"),
        h("span.bm-text", h("span.bm-name", a.name), o.hideHostnames || !a.href ? null : h("small", host(a.href))),
        st && !ctx.board.appearance.disableStatus ? h("span.dot" + (st.up ? ".up" : ".down")) : null);
    });
    Hearth.W.put(ctx.el, 
      o.hideTitle || !o.title ? null : h("h3.widget-title", o.title),
      list.length ? h("div.bookmarks.layout-" + o.layout, links) : note(ctx.canModify ? "Add apps in this item's settings." : "No links yet."),
    );
  },
});
