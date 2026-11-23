// The "audioStats" widget: library and playback numbers from Navidrome or Audiobookshelf,
// with what's playing (Navidrome) or each library (Audiobookshelf) when there's room.
// Ported from Homarr's audio-stats widget.
Hearth.widget("audioStats", {
  render(ctx) {
    const { h, icon, num, bytes, duration } = Hearth;
    const { pending, errors, note, needsIntegrations } = Hearth.W;
    Hearth.W.sized(ctx);
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const o = ctx.options;
    const r = (ctx.data || [])[0];
    if (!r || !r.data) { Hearth.W.put(ctx.el, errors(ctx.data) || note("No data yet.")); return; }
    const d = r.data;
    const kind = r.integration.kind;
    // Icons drawn for this widget where Hearth's set has none.
    const svg = (p) => h("span.i", { "aria-hidden": "true", html: `<svg viewBox="0 0 24 24">${p}</svg>` });
    const mic = svg('<rect x="9" y="3.5" width="6" height="11" rx="3"/><path d="M6 11.5a6 6 0 0 0 12 0M12 17.5v3"/>');
    const album = svg('<circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="12" r="2.5"/>');
    const book = svg('<path d="M5 5.5A2 2 0 0 1 7 3.5h12v14H7a2 2 0 0 0-2 2zM5 19.5a2 2 0 0 0 2 1h12"/>');
    const headphones = svg('<path d="M4.5 16v-4a7.5 7.5 0 0 1 15 0v4"/><rect x="3.5" y="14" width="4" height="6" rx="1.5"/><rect x="16.5" y="14" width="4" height="6" rx="1.5"/>');
    const tiles = kind === "navidrome"
      ? [["showArtists", "Artists", mic, num(d.artistCount)], ["showAlbums", "Albums", album, num(d.albumCount)], ["showSongs", "Songs", icon("music"), num(d.songCount)]]
      : [["showLibraryCount", "Libraries", icon("section"), num(d.libraryCount)], ["showAudiobooks", "Audiobooks", book, num(d.totalAudiobooks)],
        ["showPodcasts", "Podcasts", mic, num(d.totalPodcasts)], ["showListeningTime", "Listening time", headphones, duration(d.totalListeningTimeSeconds * 1000)],
        ["showActiveSessions", "Active sessions", icon("play"), num(d.activeSessions)]];
    const shown = tiles.filter(([k]) => o[k]);
    const grid = h("div.as-grid" + (o.compactMode ? ".compact" : ""), shown.map(([, label, ic, value]) => h("div.as-tile", ic, h("b", value), h("small", label))));

    // Below the tiles, when the item is tall enough: Navidrome's listeners, Audiobookshelf's libraries.
    let more = null;
    if (ctx.item.h >= 3) {
      if (kind === "navidrome") {
        const playing = (r.sessions || []).filter((s) => s.currentlyPlaying);
        more = playing.length ? h("ul.as-list", playing.map((s) => h("li",
          h("span", h("b", s.currentlyPlaying.name), h("small", s.currentlyPlaying.seasonName || s.currentlyPlaying.albumName || s.user.username || "—")),
          h("small.as-tag", s.sessionName)))) : null;
      } else {
        more = (d.libraries || []).length ? h("ul.as-list", d.libraries.map((l) => h("li",
          h("span", h("b", l.name), h("small", `${l.totalDurationSeconds === null ? "—" : duration(l.totalDurationSeconds * 1000)} · ${l.totalSizeBytes === null ? "—" : bytes(l.totalSizeBytes)}`)),
          h("small.as-tag", num(l.totalItems))))) : null;
      }
    }
    Hearth.W.put(ctx.el, h("div.as", shown.length ? grid : note("Turn on some numbers in this item's settings."), more), errors(ctx.data));
  },
});
