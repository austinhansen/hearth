// The "ups" widget: each UPS with its battery charge ring, status, runtime, load and voltage.
// Ported from Homarr's ups widget (mini / compact / full layouts by size; most urgent first).
Hearth.widget("ups", {
  render(ctx) {
    const { h, duration } = Hearth;
    const { pending, errors, needsIntegrations, note, sized, put, meter } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    sized(ctx);
    const o = ctx.options;
    const results = ctx.data || [];
    const STATUS = { online: "Online", charging: "Charging", onBattery: "On battery", lowBattery: "Low battery", unknown: "Unknown" };
    const PRIORITY = { lowBattery: 0, onBattery: 1, charging: 2, unknown: 3, online: 4 };
    const devices = results
      .flatMap((r) => (r.data || []).map((s) => ({ key: `${r.integration.id}:${s.id}`, source: r.integration.name, s })))
      .sort((a, b) => PRIORITY[a.s.status] - PRIORITY[b.s.status]);
    if (!devices.length) return put(ctx.el, note(results.some((r) => r.data) ? "No UPS devices found." : "Can't get UPS data."), errors(results));

    const showSource = results.length > 1;
    const { w, h: hh } = ctx.item;
    const layout = w <= 1 || hh <= 1 ? (w <= 1 ? "mini" : "compact") : w <= 2 ? "compact" : "full";
    const clamp = (v) => Math.max(0, Math.min(100, v));
    const charge = (v) => (v > 50 ? "good" : v > 20 ? "warn" : "bad");
    const load = (v) => (v > 90 ? "bad" : v > 70 ? "warn" : "");
    const ring = (v, size) => {
      const c = 2 * Math.PI * 16;
      const el = h(`div.ups-ring.${size}.${charge(v)}`);
      el.innerHTML = `<svg viewBox="0 0 40 40"><circle cx="20" cy="20" r="16" class="track"/><circle cx="20" cy="20" r="16" class="bar" stroke-dasharray="${(clamp(v) / 100) * c} ${c}"/></svg>`;
      el.append(h("b", `${Math.round(v)}%`));
      return el;
    };
    const badge = (s) => h("span.ups-status." + s, STATUS[s] || s);
    const stat = (label, value) => h("div.ups-stat", h("span", label), h("b", value));

    const card = ({ key, source, s }) => {
      const showRing = o.showBattery && s.batteryCharge !== null;
      const name = h("b.ups-name", { title: s.name }, s.name);
      const src = showSource ? h("small.ups-source", source) : null;
      if (layout === "mini") {
        return h("div.ups-card.mini", { data: { key } },
          h("div.ups-line", h("span.ups-dot." + s.status, { title: STATUS[s.status] }), name), src,
          showRing ? ring(s.batteryCharge, "small") : null);
      }
      if (layout === "compact") {
        return h("div.ups-card.compact", { data: { key } },
          showRing ? ring(s.batteryCharge, "small") : null,
          h("div.ups-col", name, src, badge(s.status)));
      }
      return h("div.ups-card.full", { data: { key } },
        h("div.ups-line", h("div.ups-col", name, src), badge(s.status)),
        h("div.ups-body",
          showRing ? ring(s.batteryCharge, "big") : null,
          h("div.ups-col.grow",
            o.showBattery && s.batteryRuntime !== null ? stat("Runtime", duration(s.batteryRuntime * 1000)) : null,
            o.showLoad && s.load !== null ? h("div", stat("Load", `${Math.round(s.load)}%`), meter(clamp(s.load), load(s.load) === "bad" ? "hot" : "")) : null,
            o.showVoltage && (s.inputVoltage !== null || s.outputVoltage !== null)
              ? h("div.ups-volts",
                  s.inputVoltage !== null ? stat("Input", `${Math.round(s.inputVoltage)} V`) : null,
                  s.outputVoltage !== null ? stat("Output", `${Math.round(s.outputVoltage)} V`) : null)
              : null)));
    };
    put(ctx.el, h("div.ups.layout-" + layout, devices.map(card)), errors(results));
  },
});
