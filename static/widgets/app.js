// The "app" widget: one app from the catalogue, with its status light. A linked Docker
// container (Homarr's app/docker) shows its state instead, with a start/stop button for
// administrators; the server sends container data only to them.
Hearth.widget("app", {
  render(ctx) {
    const { h, icon, toast } = Hearth;
    const { note, iconImg, sized } = Hearth.W;
    sized(ctx);
    const o = ctx.options;
    const app = ctx.apps[o.appId];
    if (!app) {
      Hearth.W.put(ctx.el, note(ctx.canModify ? "Choose an app in this item's settings." : "This app no longer exists."));
      return;
    }
    const showStatus = o.pingEnabled && !ctx.board.appearance.disableStatus;
    const linked = ctx.data && ctx.data.name ? ctx.data : null;
    let dot = null, toggle = null;
    if (linked) {
      if (linked.state) {
        const running = linked.state === "running";
        const active = ["running", "restarting", "paused"].includes(linked.state);
        const label = `${active ? "Stop" : "Start"} ${linked.name}`;
        if (showStatus) dot = h("span.dot.container-dot" + (running ? ".up" : ".down"), { title: `${linked.name}: ${linked.status || linked.state}` });
        toggle = h("button.icon-button.tiny.no-drag.app-container-toggle", {
          type: "button", "aria-label": label, title: ctx.editing ? `${linked.name}: ${linked.state}` : `${linked.status || linked.state} · ${label}`, disabled: ctx.editing,
          onclick: async (ev) => {
            ev.preventDefault();
            ev.stopPropagation();
            ev.currentTarget.disabled = true;
            try { await ctx.action({ op: active ? "stop" : "start" }); } catch (e) { toast(`Could not ${active ? "stop" : "start"} ${linked.name}: ${e.message}`, 6000); ctx.refresh(); }
          },
        }, icon(active ? "stop" : "play"));
      } else if (showStatus) {
        dot = h("span.dot.container-dot", { title: `${linked.name}: ${linked.unavailable ? "The Docker containers could not be loaded." : "The linked container could not be found."}` });
      }
    } else if (showStatus && (app.pingUrl || app.href)) {
      const st = ctx.status[app.id];
      dot = h("span.dot" + (st ? (st.up ? ".up" : ".down") : ""), { title: !st ? "Checking" : st.up ? `Up, answered in ${st.ms} ms` : `Down: ${st.error || "error " + st.code}` });
    }
    const desc = app.description && o.descriptionDisplayMode === "normal" ? h("span.app-desc", app.description) : null;
    const link = h(app.href && !ctx.editing ? "a.app-tile" : "div.app-tile", {
      href: app.href || null,
      target: o.openIn === "newTab" ? "_blank" : null,
      rel: o.openIn === "newTab" ? "noopener" : null,
      title: o.descriptionDisplayMode === "tooltip" && app.description ? `${app.name}: ${app.description}` : app.name,
      class: `layout-${o.layout}`,
    }, iconImg(app.iconUrl, app.name), o.showTitle ? h("span.app-text", h("span.app-name", app.name), desc) : null, dot, toggle);
    Hearth.W.put(ctx.el, link, suggestion());

    /** While editing an app without a container, offer the one that matches it (admins only). */
    function suggestion() {
      if (!ctx.editing || !ctx.canModify || !ctx.item.id || (o.dockerContainer || "").trim()) return null;
      const key = `${app.name}|${app.href}|${app.pingUrl}`;
      const box = h("div.app-suggest");
      const show = (name) => {
        if (!name) return;
        box.replaceChildren(h("button.button.small.no-drag", { type: "button", title: "Show this container's state and start or stop it",
          onclick: () => ctx.saveOptions({ dockerContainer: name }) }, icon("plus"), `Link container ${name}`));
      };
      if (ctx.el._appSuggest && ctx.el._appSuggest.key === key) show(ctx.el._appSuggest.name);
      else {
        ctx.el._appSuggest = { key, name: null };
        Hearth.api("POST", `/api/items/${ctx.item.id}/action`, { op: "suggest", app: { name: app.name, href: app.href || null, pingUrl: app.pingUrl || null } })
          .then((r) => { ctx.el._appSuggest = { key, name: r && r.suggestion }; show(r && r.suggestion); })
          .catch(() => {});
      }
      return box;
    }
  },
});
