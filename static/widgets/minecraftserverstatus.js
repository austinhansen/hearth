// The "minecraftServerStatus" widget: online state and player count of a Minecraft server.
Hearth.widget("minecraftServerStatus", {
  render(ctx) {
    const { h, icon, num } = Hearth;
    const { pending, sized } = Hearth.W;
    if (pending(ctx)) return;
    sized(ctx);
    const o = ctx.options;
    const d = ctx.data;
    const title = (o.title || "").trim() || o.domain;
    const head = h("div.mc-head",
      h("span.mc-dot" + (d.online ? ".up" : ".down"), { title: d.online ? "Online" : "Offline" }),
      h("span.mc-sr", d.online ? "Online" : "Offline"),
      h("b.mc-title", { title }, title));
    const art = d.online && !o.isBedrockServer
      ? (d.icon ? h("img.mc-icon", { src: d.icon, alt: `Server icon of ${o.domain}` }) : h("span.mc-icon.mc-cube", icon("server")))
      : null;
    const players = d.online ? h("div.mc-players", icon("users"), h("span", `${num(d.players.online)} / ${num(d.players.max)}`)) : null;
    Hearth.W.put(ctx.el, h("div.mc-status", head, art, players, d.online ? null : h("small.mc-offline", "Offline")));
  },
});
