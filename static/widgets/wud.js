// The "wud" widget: watched containers and the share with image updates, with an optional
// list of the updates. Ported from Homarr's wud widget.
{
  const progressColor = (pct) => (pct < 40 ? "#6ff0b6" : pct < 60 ? "#ffd166" : pct < 90 ? "#ff9f5a" : "#ff7d8c");

  /** A ring as inline SVG: `pct` filled in `color`. */
  const ring = (pct, color, size) => {
    const r = 15.9155, dash = Math.max(0, Math.min(100, pct));
    return Hearth.h("span.wud-ring", { style: { width: size + "px", height: size + "px" }, html:
      `<svg viewBox="0 0 36 36"><circle cx="18" cy="18" r="${r}" fill="none" stroke="rgb(255 255 255 / 0.12)" stroke-width="3"/>` +
      `<circle cx="18" cy="18" r="${r}" fill="none" stroke="${color}" stroke-width="3" stroke-linecap="round" stroke-dasharray="${dash} ${100 - dash}" transform="rotate(-90 18 18)"/></svg>` });
  };

  const DIGEST = /^sha256:[0-9a-f]{64}$/i;
  const version = (v) => (!v ? v : DIGEST.test(v) ? v.slice(7, 19) : v.length > 20 ? v.slice(0, 17) + "…" : v);

  Hearth.widget("wud", {
    render(ctx) {
      const { h, icon } = Hearth;
      const { pending, note, needsIntegrations, iconImg } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      const r = (ctx.data || [])[0];
      if (!r) return;
      if (r.error) { Hearth.W.put(ctx.el, note(r.error, "error")); return; }
      const o = ctx.options;
      const s = r.data;
      if (!s.totalContainers) { Hearth.W.put(ctx.el, note("No containers are being watched.")); return; }
      const pct = Math.round((s.updatesAvailable / s.totalContainers) * 100);
      const color = s.updatesAvailable === 0 ? "#6ff0b6" : progressColor(pct);
      const tiny = ctx.item.w <= 1;
      const updatesText = `${s.updatesAvailable} update${s.updatesAvailable === 1 ? "" : "s"} available`;
      const ringEl = o.showRing
        ? h("div.wud-ringwrap", { title: `${s.totalContainers} watched, ${updatesText}` }, ring(pct, color, tiny ? 54 : 92), h("b.wud-pct", `${pct}%`))
        : null;
      const summary = h("div.wud-summary",
        h("small", icon("server"), `${s.totalContainers} watched`),
        h("span.wud-badge", { style: { "--c": color } }, updatesText));
      const title = o.showTitle && !tiny
        ? h("div.wud-title", iconImg(ctx.integrationDefs.wud?.icon, "What's Up Docker", "tiny"), h("span", "What's Up Docker"),
          s.updatesAvailable ? h("span.wud-count", { style: { "--c": color } }, String(s.updatesAvailable)) : null)
        : null;
      const body = tiny
        ? (ringEl || h("span.wud-badge", { style: { "--c": color } }, updatesText))
        : h("div.wud-body.layout-" + o.layout, ringEl, summary);
      const list = o.showUpdateList && s.updates.length
        ? h("ul.wud-list", s.updates.map((u) => {
          const cur = version(u.currentVersion), next = version(u.newVersion);
          const safe = u.link && /^https?:\/\//i.test(u.link) ? u.link : null;
          return h("li",
            h("span.wud-name", { title: u.name }, u.name),
            h("small", { title: [u.currentVersion, u.newVersion].filter(Boolean).join(" → ") }, cur && next ? `${cur} → ${next}` : next || "Update available"),
            safe ? h("a.icon-button.tiny", { href: safe, target: "_blank", rel: "noopener noreferrer", title: "Open release notes" }, icon("external")) : null);
        }))
        : null;
      Hearth.W.put(ctx.el, h("div.wud", title, body, list));
    },
  });
}
