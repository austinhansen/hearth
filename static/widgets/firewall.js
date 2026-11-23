// The "firewall" widget: CPU and memory rings, version and interface traffic for each firewall.
// Ported from Homarr's firewall widget (component, bandwidth, firewall-version).
Hearth.widget("firewall", {
  render(ctx) {
    const { h, icon } = Hearth;
    const { pending, errors, needsIntegrations, note, sized, put } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    sized(ctx);
    const results = ctx.data || [];
    const ok = results.filter((r) => r.data);
    if (!ok.length) return put(ctx.el, note("Can't get data from the firewall."), errors(results));

    // Bits per second from the two newest byte-counter samples (calculateBandwidth).
    const bandwidth = (samples) => {
      const s = (samples || []).filter((x) => Number.isFinite(new Date(x.timestamp).getTime()))
        .sort((a, b) => new Date(b.timestamp) - new Date(a.timestamp));
      const [latest, previous] = s;
      if (!latest || !previous) return [];
      const secs = (new Date(latest.timestamp) - new Date(previous.timestamp)) / 1000;
      if (secs <= 0) return [];
      return latest.data.flatMap((i) => {
        const p = previous.data.find((x) => x.name === i.name);
        if (!p) return [];
        return [{ name: i.name, receive: Math.max(0, (8 * (i.receive - p.receive)) / secs), transmit: Math.max(0, (8 * (i.transmit - p.transmit)) / secs) }];
      });
    };
    const bitRate = (bits) => {
      const units = ["bps", "Kbps", "Mbps", "Gbps", "Tbps"];
      let v = bits || 0, i = 0;
      while (v >= 1000 && i < units.length - 1) { v /= 1000; i++; }
      return `${i === 0 ? Math.round(v) : v.toFixed(1)} ${units[i]}`;
    };
    const formatVersion = (s) => (/([\d._]+)/.exec(s || "") || [])[1] || "Unknown version";
    const level = (v) => (v >= 75 ? "critical" : v > 50 ? "warning" : "normal");
    const LEVEL = { normal: "Normal", warning: "Warning", critical: "Critical" };
    const ring = (value, label) => {
      const v = Math.max(0, Math.min(100, Number.isFinite(value) ? value : 0));
      const c = 2 * Math.PI * 16;
      const el = h("div.fw-ring." + level(v), { role: "img", "aria-label": `${label}: ${v.toFixed(1)}%, ${LEVEL[level(v)]}` });
      el.innerHTML = `<svg viewBox="0 0 40 40"><circle cx="20" cy="20" r="16" class="track"/><circle cx="20" cy="20" r="16" class="bar" stroke-dasharray="${(v / 100) * c} ${c}"/></svg>`;
      el.append(h("div.fw-ring-label", h("b", `${v.toFixed(1)}%`), h("span", label)));
      return el;
    };

    let selected = ctx.el.dataset.selected;
    if (!ok.some((r) => r.integration.id === selected)) selected = ok[0].integration.id;
    const wide = ctx.item.w >= 4;
    const shown = wide ? ok : ok.filter((r) => r.integration.id === selected);

    const panel = ({ integration, data: d }) => {
      const rates = bandwidth(d.interfaces);
      const failed = d.errors && d.errors.length;
      return h("section.fw-panel",
        wide || ok.length === 1 ? h("header.fw-head", h("b", integration.name), h("span.fw-version", formatVersion(d.version))) : null,
        h("div.fw-rings",
          d.cpu ? ring(d.cpu.total, "CPU") : null,
          d.memory ? ring(d.memory.percent, "Memory") : null),
        h("details.fw-ifaces", { open: ctx.el.dataset.closed !== "1", ontoggle: (e) => { ctx.el.dataset.closed = e.target.open ? "" : "1"; } },
          h("summary", icon("server"), "Network interfaces"),
          rates.map((r) => h("div.fw-iface",
            h("span.fw-iface-name", { title: r.name }, r.name),
            h("span.fw-tx", { title: "Sent" }, icon("arrowUp"), bitRate(r.transmit)),
            h("span.fw-rx", { title: "Received" }, icon("arrowDown"), bitRate(r.receive)))),
          !rates.length ? note(d.interfaces ? "No network interface data yet" : "Can't get interface data.") : null),
        failed ? h("p.fw-partial", { title: d.errors.join("\n") }, "Some figures couldn't be read.") : null);
    };

    const picker = !wide && ok.length > 1
      ? h("header.fw-head",
          h("select.fw-select.no-drag", { "aria-label": "Firewall", onchange: (e) => { ctx.el.dataset.selected = e.target.value; Hearth.widgets.firewall.render(ctx); } },
            ok.map((r) => h("option", { value: r.integration.id, selected: r.integration.id === selected }, r.integration.name))),
          h("span.fw-version", formatVersion(shown[0].data.version)))
      : null;
    put(ctx.el, h("div.firewall" + (wide ? ".wide" : ""), picker, h("div.fw-panels", shown.map(panel))), errors(results));
  },
});
