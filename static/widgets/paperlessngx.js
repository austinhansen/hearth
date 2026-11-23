// The "paperlessNgx" widget: inbox ratio and archive counts from Paperless-ngx.
Hearth.widget("paperlessNgx", {
  render(ctx) {
    const { h, num } = Hearth;
    const { pending, needsIntegrations, note, put } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const r = (ctx.data || [])[0];
    if (!r) return put(ctx.el, note("Nothing to show yet."));
    if (r.error) return put(ctx.el, note("Couldn't fetch Paperless-ngx data. " + r.error, "error"));
    const s = r.data, o = ctx.options;
    const svg = (paths) => h("span.i", { "aria-hidden": "true", html: `<svg viewBox="0 0 24 24">${paths}</svg>` });
    const ICONS = {
      documentsTotal: '<path d="M6 3.5h9l3.5 3.5v13.5H6z"/><path d="M14.5 3.5V7H18M9 11h6M9 14.5h6M9 18h3"/>',
      documentsInbox: '<path d="M3.5 13.5l2.5-8h12l2.5 8v6h-17z"/><path d="M3.5 13.5h5l1 2h5l1-2h5"/>',
      correspondents: '<circle cx="9" cy="9" r="3.2"/><path d="M3 19.5c.6-3 3-5 6-5s5.4 2 6 5M16 5.8a3.2 3.2 0 0 1 0 6.4M17.5 14.6c1.8.6 3.1 2.4 3.5 4.9"/>',
      tags: '<path d="M4 4h7l9 9-7 7-9-9z"/><circle cx="8" cy="8" r="1.3"/>',
      documentTypes: '<path d="M6 3.5h9l3.5 3.5v13.5H6z"/><path d="M14.5 3.5V7H18M9 12h6M9 16h4"/>',
    };
    const LABELS = { documentsTotal: "Total documents", documentsInbox: "Inbox", correspondents: "Correspondents", tags: "Tags", documentTypes: "Document types" };
    const VALUES = { documentsTotal: s.documentsTotal, documentsInbox: s.documentsInbox, correspondents: s.correspondentsCount, tags: s.tagsCount, documentTypes: s.documentTypesCount };
    const BY_OPTION = { showDocumentsTotal: "documentsTotal", showDocumentsInbox: "documentsInbox", showCorrespondents: "correspondents", showTags: "tags", showDocumentTypes: "documentTypes" };
    // As in Homarr: the ratio shows only when both counts are on, and then stands in for them.
    const showHero = o.showInboxRatio && o.showDocumentsInbox && o.showDocumentsTotal;
    const keys = Object.entries(BY_OPTION).filter(([opt]) => o[opt]).map(([, k]) => k)
      .filter((k) => !(showHero && (k === "documentsTotal" || k === "documentsInbox")));
    const pct = s.documentsTotal > 0 ? Math.round((s.documentsInbox / s.documentsTotal) * 100) : 0;
    const ring = () => {
      const rad = 15.9155, c = 2 * Math.PI * rad;
      return h("span.pl-ring",
        h("span", { html: `<svg viewBox="0 0 36 36"><circle cx="18" cy="18" r="${rad}" class="pl-ring-track"/><circle cx="18" cy="18" r="${rad}" class="pl-ring-value" stroke-dasharray="${(pct / 100) * c} ${c}"/></svg>` }),
        h("b", `${pct}%`));
    };
    const hero = showHero
      ? h("div.pl-hero" + (keys.length ? "" : ".expanded") + (o.showInboxRing ? "" : ".text-only"),
          h("div.pl-hero-text", h("small", "Inbox ratio"),
            h("div.pl-hero-counts", h("b", `${num(s.documentsInbox)} inbox`), h("span", `/ ${num(s.documentsTotal)} total`))),
          o.showInboxRing ? ring() : null)
      : null;
    const grid = keys.length
      ? h("div.pl-grid", keys.map((k) => h("div.pl-tile", svg(ICONS[k]), h("b", num(VALUES[k])), h("small", LABELS[k]))))
      : null;
    put(ctx.el, h("div.paperless", hero, grid, !hero && !grid ? note("Turn on at least one number in this item's settings.") : null));
  },
});
