// The "immich-serverStats" widget: users, photos, videos and storage on an Immich server,
// plus its largest albums when the item is at least three cells tall.
Hearth.widget("immich-serverStats", {
  render(ctx) {
    const { h, icon, bytes, num } = Hearth;
    const { pending, needsIntegrations, note, meter, put } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const r = (ctx.data || [])[0];
    if (!r) return put(ctx.el, note("Nothing to show yet."));
    if (r.error) return put(ctx.el, note(r.error, "error"));
    const s = r.data, o = ctx.options;
    // Hearth's icon set has no database icon; draw it here.
    const disk = h("span.i", { "aria-hidden": "true", html: '<svg viewBox="0 0 24 24"><ellipse cx="12" cy="6.5" rx="7.5" ry="3"/><path d="M4.5 6.5v11c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3v-11M4.5 12c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3"/></svg>' });
    const rows = [
      o.showUsers && ["Users", icon("users"), num(s.userCount)],
      o.showPhotos && ["Photos", icon("image"), num(s.photoCount)],
      o.showVideos && ["Videos", icon("video"), num(s.videoCount)],
      o.showStorage && ["Used storage", disk, bytes(s.totalLibraryUsageInBytes)],
    ].filter(Boolean).map(([label, ic, value]) =>
      h("div.immich-stat", ic, h("span.immich-stat-label", label), h("b", { title: value }, value)));
    const albums = Array.isArray(s.albums) ? s.albums : [];
    const max = Math.max(albums[0] ? albums[0].assetCount : 1, 1);
    const list = ctx.item.h >= 3 && albums.length
      ? h("div.immich-albums",
          h("small.immich-albums-note", "Largest albums (up to 50 shown)"),
          h("ul", albums.map((a) => h("li",
            h("div.immich-album-line", h("span", { title: a.albumName }, a.albumName), h("small", num(a.assetCount))),
            meter((a.assetCount / max) * 100)))))
      : null;
    put(ctx.el, h("div.immich-stats", rows.length ? rows : note("Turn on at least one number in this item's settings."), list));
  },
});
