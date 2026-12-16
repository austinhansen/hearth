// The "dnsHoleControls" widget: switch blocking off for a while, and back on.
Hearth.widget("dnsHoleControls", {
  render(ctx) {
    const { h, icon, toast, sheet, field } = Hearth;
    const { pending, needsIntegrations, iconImg } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const results = ctx.data || [];
    const send = async (payload) => { try { await ctx.action(payload); } catch (e) { toast(e.message); } };
    const disableFor = (integrationId) => {
      const mins = h("select", ...[[5, "5 minutes"], [15, "15 minutes"], [30, "30 minutes"], [60, "1 hour"], [0, "Until I turn it back on"]].map(([v, l]) => h("option", { value: v }, l)));
      sheet({
        title: "Pause blocking", body: field("For how long", mins),
        actions: [{ label: "Cancel" }, { spacer: true }, { label: "Pause blocking", primary: true, onClick: async (close) => { close(); await send({ integrationId, enable: false, duration: Number(mins.value) * 60 }); } }],
      });
    };
    const rows = results.map((r) => {
      const d = ctx.integrationDefs[r.integration.kind] || {};
      const on = r.data && r.data.status !== "disabled";
      return h("div.dns-control",
        iconImg(d.icon, r.integration.name, "small"),
        h("span", h("b", r.integration.name), h("small", r.error ? r.error : on ? "Blocking" : "Paused")),
        r.data && r.integration.interact ? h("button.button.small" + (on ? "" : ".primary"), { type: "button", onclick: () => (on ? disableFor(r.integration.id) : send({ integrationId: r.integration.id, enable: true })) },
          icon(on ? "pause" : "play"), on ? "Pause" : "Resume") : null);
    });
    const anyInteract = results.some((r) => r.integration.interact);
    const all = ctx.options.showToggleAllButtons && results.length > 1 && anyInteract
      ? h("div.inline", h("button.button.small", { type: "button", onclick: () => send({ enable: true }) }, "Resume all"), h("button.button.small", { type: "button", onclick: () => disableFor(null) }, "Pause all"))
      : null;
    // "Fill available space" stretches each integration's card, its name and its button to the widget.
    Hearth.W.put(ctx.el, h("div.dns-controls" + (ctx.options.fillAvailableSpace ? ".fill" : ""), rows, all));
  },
});
