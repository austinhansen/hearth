// The "networkControllerStatus" widget: users and guests on Wi-Fi or wired, summed over controllers.
// Ported from Homarr's network-controller/network-status (styles live in networkcontrollersummary.css).
Hearth.widget("networkControllerStatus", {
  render(ctx) {
    const { h, num, icon } = Hearth;
    const { pending, errors, needsIntegrations, note, sized, put } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    sized(ctx);
    const results = ctx.data || [];
    const ok = results.filter((r) => r.data);
    if (!ok.length) return put(ctx.el, note("Can't reach the network controller."), errors(results));
    const wifi = ctx.options.content !== "wired";
    const key = wifi ? "wifi" : "lan";
    const sum = (k) => ok.reduce((s, r) => s + (r.data[key][k] || 0), 0);
    const figure = (value, label) => h("div.ncst-figure", h("b", num(value)), h("span", label));
    put(ctx.el, h("div.ncst",
      h("div.ncst-head", { style: { display: "grid", justifyItems: "center", gap: "2px" } },
        icon(wifi ? "globe" : "plug"), h("span.ncst-title", wifi ? "Wi-Fi" : "Wired")),
      h("div.ncst-figures", figure(sum("users"), "Users"), figure(sum("guests"), "Guests"))), errors(results));
  },
});
