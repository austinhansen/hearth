// The "minecraftServerStatus" widget: online state and player count of a Minecraft server, and
// with MCAPI.TR its version, latency, MOTD and 24-hour player history.
Hearth.widget("minecraftServerStatus", {
  render(ctx) {
    const { h, icon, num } = Hearth;
    const { pending, sized } = Hearth.W;
    if (pending(ctx)) return;
    sized(ctx);
    const o = ctx.options;
    const d = ctx.data;
    const title = (o.title || "").trim() || o.domain;
    const stale = d.online && d.stale;
    const status = !d.online ? "Offline" : stale ? "Could not refresh. Showing the last known status." : "Online";
    const head = h("div.mc-head",
      h("span.mc-dot" + (!d.online ? ".down" : stale ? ".stale" : ".up"), { title: status }),
      h("span.mc-sr", status),
      h("b.mc-title", { title }, title));
    const art = d.online && !o.isBedrockServer
      ? (d.icon ? h("img.mc-icon", { src: d.icon, alt: `Server icon of ${o.domain}` }) : h("span.mc-icon.mc-cube", icon("server")))
      : null;
    const players = d.online && d.players ? h("div.mc-players", icon("users"), h("span", `${num(d.players.online)} / ${num(d.players.max)}`)) : null;

    // Only MCAPI.TR sends these.
    const mcapi = o.provider === "mcapi" && d.online;
    const details = mcapi && o.showDetails
      ? [d.version, typeof d.latencyMs === "number" ? `${num(d.latencyMs)} ms` : null].filter((x) => x)
      : [];
    const latencyHint = "Latency is measured from the status provider, not from your network";
    const detailLine = details.length
      ? h("small.mc-details", { title: typeof d.latencyMs === "number" ? latencyHint : null }, details.join(" · "))
      : null;
    const motd = mcapi && o.showDetails ? (d.motd || []).map((line) => h("small.mc-motd", { title: line }, line)) : [];
    const history = mcapi && o.showHistory && Array.isArray(d.history) ? sparkline(d.history) : null;

    Hearth.W.put(ctx.el, h("div.mc-status", head, art, players, detailLine, motd, history,
      d.online ? null : h("small.mc-offline", "Offline")));

    // Missing hours stay gaps, so a line only joins two consecutive hours.
    function sparkline(values) {
      const W = 100, H = 24;
      const max = Math.max(1, ...values.filter((v) => typeof v === "number"));
      const x = (i) => (values.length > 1 ? (i / (values.length - 1)) * W : W / 2);
      const y = (v) => H - (v / max) * (H - 2);
      const runs = [];
      let run = [];
      values.forEach((v, i) => {
        if (typeof v === "number") run.push([x(i), y(v)]);
        else { if (run.length > 1) runs.push(run); run = []; }
      });
      if (run.length > 1) runs.push(run);
      if (!runs.length) return null;
      const area = runs.map((r) => `M${r[0][0].toFixed(1)},${H} ${r.map(([px, py]) => `L${px.toFixed(1)},${py.toFixed(1)}`).join(" ")} L${r[r.length - 1][0].toFixed(1)},${H} Z`).join(" ");
      const line = runs.map((r) => `M${r.map(([px, py]) => `${px.toFixed(1)},${py.toFixed(1)}`).join(" L")}`).join(" ");
      const el = h("div.mc-history", { title: "Average players over the last 24 hours" }, h("span.mc-sr", "Average players over the last 24 hours"));
      el.insertAdjacentHTML("beforeend", `<svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none" aria-hidden="true"><path class="mc-area" d="${area}"/><path class="mc-line" d="${line}"/></svg>`);
      return el;
    }
  },
});
