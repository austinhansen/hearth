// The "vpn" widget: whether each VPN runs, its DNS status, public address and location.
// Ported from Homarr's vpn widget (component, vpn-card, helpers).
Hearth.widget("vpn", {
  render(ctx) {
    const { h, icon } = Hearth;
    const { pending, errors, needsIntegrations, note, sized, put } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    sized(ctx);
    const results = ctx.data || [];
    if (!results.length) return put(ctx.el, note("VPN unavailable"));

    const RUNNING = "running";
    const statusText = (s) => (s === RUNNING ? "Running" : s ? "Not running" : "Unavailable");
    const shield = (s) => {
      const el = h("span.vpn-shield." + (s === RUNNING ? "up" : "down"), { role: "img", "aria-label": `VPN: ${statusText(s)}`, title: `VPN: ${statusText(s)}` }, icon("shield"));
      el.querySelector("svg").insertAdjacentHTML("beforeend", s === RUNNING ? '<path d="M9 12l2.2 2.2L15.5 10"/>' : '<path d="M9.5 9.5l5 5M14.5 9.5l-5 5"/>');
      return el;
    };
    const dns = (s) => h("span.vpn-dns" + (s ? (s === RUNNING ? ".up" : ".down") : ""), { title: `DNS: ${statusText(s)}` }, s === RUNNING ? "✓" : s ? "✕" : "?", " DNS");
    const list = results.length > 1;

    const card = (r) => {
      const v = r.data;
      if (!v) {
        return h("div.vpn-card" + (list ? ".boxed" : ""), h("div.vpn-status", shield(""), dns("")),
          h("div.vpn-info", list ? h("small.vpn-name", r.integration.name) : null, h("b.vpn-down", "VPN unavailable")));
      }
      const place = [v.city, v.country].filter(Boolean).join(", ");
      const provider = v.vpnProvider && (v.vpnProvider.provider || v.vpnProvider.protocol);
      return h("div.vpn-card" + (list ? ".boxed" : ""),
        h("div.vpn-status", shield(v.vpnStatus), dns(v.dnsStatus)),
        h("div.vpn-info",
          list ? h("small.vpn-name", r.integration.name) : null,
          h("b.vpn-ip", { title: v.publicIp || "" }, v.publicIp || "—"),
          place ? h("span.vpn-place", place) : null,
          provider ? h("span.vpn-provider", [v.vpnProvider.provider, v.vpnProvider.protocol].filter(Boolean).join(" ⇄ ")) : null));
    };
    put(ctx.el, h("div.vpn" + (list ? ".list" : ""), results.map(card)));
  },
});
