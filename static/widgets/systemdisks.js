// The "systemDisks" widget: how full each disk is.
Hearth.widget("systemDisks", {
  render(ctx) {
    const { h, bytes } = Hearth;
    const { pending, meter, note } = Hearth.W;
    if (pending(ctx)) return;
    const disks = ctx.data || [];
    if (!disks.length) return Hearth.W.put(ctx.el, note("No disks found. In Docker, mount the drives you want to see."));
    Hearth.W.put(ctx.el, h("div.disks", disks.map((d) => {
      const pct = d.total ? (d.used / d.total) * 100 : 0;
      return h("div.res-row", { title: `${d.name} (${d.fs})` },
        h("span.res-label", d.mount), h("span.res-value", `${bytes(d.used)} / ${bytes(d.total)}`), meter(pct, pct >= 90 ? "hot" : ""));
    })));
  },
});
