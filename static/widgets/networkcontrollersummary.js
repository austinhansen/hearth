// The "networkControllerSummary" widget: WAN, web, Wi-Fi and VPN health from a network controller.
// Ported from Homarr's network-controller/summary (compact list, and a matrix per controller when roomy).
Hearth.widget("networkControllerSummary", {
  render(ctx) {
    const { h, num } = Hearth;
    const { pending, errors, needsIntegrations, note, sized, put } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    sized(ctx);
    const results = ctx.data || [];
    const ok = results.filter((r) => r.data);
    if (!ok.length) return put(ctx.el, note("Can't reach the network controller."), errors(results));

    const label = (s) => (s === "enabled" ? "Up" : s === "disabled" ? "Down" : "Unknown");
    const vpnCount = (n) => (n === null || n === undefined ? "Unknown" : `${num(n)} connected`);
    const dot = (s) => h("span.ncs-dot." + (s === "enabled" ? "up" : "down"), { title: label(s), role: "img", "aria-label": label(s) });
    const row = (status, name, extra, title) =>
      h("li.ncs-row", dot(status), h("span.ncs-name", { title: title || "" }, name), extra ? h("small", extra) : null);
    const uptime = (secs) => Hearth.duration((secs || 0) * 1000);

    const roomy = ctx.item.w >= 4 && ctx.item.h >= 2;
    if (!roomy) {
      const s = ok[0].data;
      return put(ctx.el, h("ul.ncs-list",
        row(s.wanStatus, "WAN"),
        row(s.www.status, "WWW", `${num(s.www.latency)} ms`, `${s.www.latency} ms`),
        row(s.wifi.status, "Wi-Fi"),
        row(s.vpn.status, "VPN", vpnCount(s.vpn.users), vpnCount(s.vpn.users))), errors(results));
    }

    // Each controller with every subsystem and its figures (Homarr's advanced view).
    const cell = (status, name, figures) => h("div.ncs-cell",
      h("div.ncs-cell-head", dot(status), h("b", name)),
      h("dl", figures.map(([k, v]) => [h("dt", k), h("dd", v)])));
    const cards = ok.map(({ integration, data: s }) => h("section.ncs-card",
      h("header", h("b", integration.name)),
      h("div.ncs-matrix",
        cell(s.wanStatus, "WAN", []),
        cell(s.www.status, "Web", [["Latency", `${num(s.www.latency)} ms`], ["Ping", `${num(s.www.ping)} ms`], ["Uptime", uptime(s.www.uptime)]]),
        cell(s.wifi.status, "Wi-Fi", [["Users", num(s.wifi.users)], ["Guests", num(s.wifi.guests)]]),
        cell(s.lan.status, "LAN", [["Users", num(s.lan.users)], ["Guests", num(s.lan.guests)]]),
        cell(s.vpn.status, "VPN", [["Users", s.vpn.users === null ? "Unknown" : num(s.vpn.users)]]))));
    put(ctx.el, h("div.ncs-cards", cards), errors(results));
  },
});
