// The "app" widget: one app from the catalogue, with its status light.
Hearth.widget("app", {
  render(ctx) {
    const { h } = Hearth;
    const { note, iconImg, sized } = Hearth.W;
    sized(ctx);
    const o = ctx.options;
    const app = ctx.apps[o.appId];
    if (!app) {
      Hearth.W.put(ctx.el, note(ctx.canModify ? "Choose an app in this item's settings." : "This app no longer exists."));
      return;
    }
    const st = ctx.status[app.id];
    const dot = o.pingEnabled && !ctx.board.appearance.disableStatus && (app.pingUrl || app.href)
      ? h("span.dot" + (st ? (st.up ? ".up" : ".down") : ""), { title: !st ? "Checking" : st.up ? `Up, answered in ${st.ms} ms` : `Down: ${st.error || "error " + st.code}` })
      : null;
    const desc = app.description && o.descriptionDisplayMode === "normal" ? h("span.app-desc", app.description) : null;
    const link = h(app.href && !ctx.editing ? "a.app-tile" : "div.app-tile", {
      href: app.href || null,
      target: o.openIn === "newTab" ? "_blank" : null,
      rel: o.openIn === "newTab" ? "noopener" : null,
      title: o.descriptionDisplayMode === "tooltip" && app.description ? `${app.name}: ${app.description}` : app.name,
      class: `layout-${o.layout}`,
    }, iconImg(app.iconUrl, app.name), o.showTitle ? h("span.app-text", h("span.app-name", app.name), desc) : null, dot);
    Hearth.W.put(ctx.el, link);
  },
});
