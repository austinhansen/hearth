// The "mediaMissing" widget: wanted media and what's downloading for it, as Missing and Queued
// tabs with their totals (Homarr's media-missing component).
(() => {
  const TYPE = { movie: "Movie", episode: "Episode", book: "Book" };
  // The open tab, per item: remembered in this browser only.
  const chosen = new Map();
  const storeKey = (id) => `hearth.mediaMissing.tab.${id}`;
  const readTab = (id) => { try { return localStorage.getItem(storeKey(id)); } catch { return null; } };
  const saveTab = (id, v) => { try { localStorage.setItem(storeKey(id), v); } catch { /* private mode */ } };

  /** Homarr's resolveMediaMissingTab: the chosen tab if it's enabled, else the first enabled. */
  const resolveTab = (current, showMissing, showQueued) => {
    if (current === "missing" && showMissing) return current;
    if (current === "queued" && showQueued) return current;
    if (showMissing) return "missing";
    if (showQueued) return "queued";
    return null;
  };

  const code = (i) => i.type === "episode" && i.seasonNumber != null && i.episodeNumber != null
    ? `S${String(i.seasonNumber).padStart(2, "0")}E${String(i.episodeNumber).padStart(2, "0")}` : null;
  const safeLink = (u) => (/^https?:\/\//i.test(u || "") ? u : null);

  Hearth.widget("mediaMissing", {
    render(ctx) {
      const { h, icon } = Hearth;
      const { pending, errors, note, needsIntegrations, meter, put } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      const o = ctx.options;
      if (!o.showMissing && !o.showQueued) { put(ctx.el, note("Turn on at least one tab in this item's settings.")); return; }

      const lists = {
        missing: ctx.data.missing || [],
        queued: ctx.data.queued || [],
      };
      const entries = (k) => lists[k].flatMap((r) => (r.data ? r.data.items.map((i) => ({ ...i, integration: r.integration })) : []));
      const total = (k) => lists[k].reduce((s, r) => s + (r.data ? r.data.totalCount : 0), 0);
      const id = ctx.item.id;
      const tab = resolveTab(chosen.get(id) || readTab(id) || "missing", o.showMissing, o.showQueued);
      const thin = ctx.el.clientWidth > 0 && ctx.el.clientWidth < 160;

      const tabs = [["missing", "Missing", "search", o.showMissing], ["queued", "Queued", "inbox", o.showQueued]]
        .filter(([, , , on]) => on)
        .map(([k, label, ic]) => {
          const shown = entries(k).length;
          const text = thin ? String(total(k)) : `${label} (${shown}/${total(k)})`;
          return h("button.mm-tab" + (k === tab ? ".on" : ""), {
            type: "button", role: "tab", "aria-selected": String(k === tab), title: label,
            onclick: () => { chosen.set(id, k); saveTab(id, k); this.render(ctx); },
          }, icon(ic), h("span", text));
        });

      const items = entries(tab);
      const row = (i) => {
        const queued = tab === "queued";
        const sub = i.type === "episode" ? [code(i), i.title].filter(Boolean).join(" · ") : i.type === "book" ? i.seriesTitle : i.year;
        const pct = Math.max(0, Math.min(100, Math.round(i.percentComplete || 0)));
        const href = safeLink(i.link);
        return h("li", h(href ? "a.media-row" : "div.media-row", { href, target: href ? "_blank" : null, rel: href ? "noopener noreferrer" : null },
          i.imageUrl ? h("img", { src: i.imageUrl, alt: "", loading: "lazy", referrerPolicy: "no-referrer" }) : h("span.poster-pad"),
          h("span",
            h("small.mm-type", TYPE[i.type] || i.type),
            h("b", i.type === "episode" ? (i.seriesTitle || i.title) : i.title),
            sub ? h("small", String(sub)) : null,
            queued ? h("small", [i.status, i.timeLeft].filter(Boolean).join(" · ")) : null,
            queued ? meter(pct) : null),
          queued ? h("span.mm-pct", `${pct}%`) : null));
      };

      put(ctx.el, h("div.missing",
        h("nav.mm-tabs.no-drag", { role: "tablist", "aria-label": "Missing media" }, tabs),
        items.length ? h("ul.media-list", items.map(row)) : note(tab === "queued" ? "No queued items." : "No missing items."),
        errors(lists[tab])));
    },
  });
})();
