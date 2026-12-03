// The "mediaServer" widget: who is streaming what, with progress, location and bitrate.
// Ported from Homarr's media-server widget.
Hearth.widget("mediaServer", {
  render(ctx) {
    const { h, icon } = Hearth;
    const { pending, errors, note, meter, needsIntegrations, iconImg } = Hearth.W;
    Hearth.W.sized(ctx);
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const o = ctx.options;
    const results = ctx.data || [];
    const sessions = results.flatMap((r) => (r.data || []).map((s) => ({ ...s, integration: r.integration })));

    const bitrate = (kbps) => (!kbps || kbps <= 0 ? null : kbps >= 1000 ? `${(kbps / 1000).toFixed(1)} Mbps` : `${Math.round(kbps)} kbps`);
    const clock = (ms) => {
      if (ms === null || ms === undefined || ms < 0) return null;
      const t = Math.floor(ms / 1000), hh = Math.floor(t / 3600), mm = Math.floor((t % 3600) / 60), ss = String(t % 60).padStart(2, "0");
      return hh > 0 ? `${hh}:${String(mm).padStart(2, "0")}:${ss}` : `${mm}:${ss}`;
    };
    const typeIcon = { audio: "music", movie: "film", tv: "tv", video: "video", book: "book", audiobook: "headphones" };
    // OrbitWatch's books have no transcoding, only reading or listening.
    const bookStatus = { book: "Reading", audiobook: "Listening" };
    const facts = (s) => {
      const p = s.currentlyPlaying;
      const pos = p.playback.positionMs, dur = p.playback.durationMs;
      const remaining = pos !== null && pos !== undefined && dur ? Math.max(0, Math.round((dur - pos) / 60000)) : null;
      const percent = p.playback.percent;
      return {
        p, pos, dur, remaining, percent,
        paused: p.playback.state === "paused",
        progress: pos !== null && pos !== undefined && dur > 0 ? Math.min(100, (pos / dur) * 100) : percent ?? null,
        status: bookStatus[p.type] || (p.transcoding ? "Transcoding" : "Direct play"),
        // Books fit on one row: author with the page or listening position, percent beside the title.
        isBook: Boolean(bookStatus[p.type]),
        subtitle: [p.authorName, p.pageNumber ? `Page ${p.pageNumber}` : bookStatus[p.type] && !dur ? clock(pos) : null,
          p.episodeName, p.seasonName, p.albumName].filter(Boolean).join(" · "),
      };
    };
    const detailEntries = (s) => {
      const f = facts(s);
      const endsAt = !f.paused && f.remaining !== null ? new Date(Date.now() + f.remaining * 60000).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" }) : null;
      return [
        ["Author", f.p.authorName], ["Episode", f.p.episodeName], ["Album", f.p.albumName],
        ["Progress", clock(f.pos) && clock(f.dur) ? `${clock(f.pos)} / ${clock(f.dur)}` : f.percent !== null && f.percent !== undefined ? `${Math.round(f.percent)}%` : null],
        ["Position", !f.dur ? clock(f.pos) : null], ["Page", f.p.pageNumber],
        ["Ends at", endsAt], ["Bitrate", bitrate(f.p.bitrateKbps)],
      ].filter(([, v]) => v);
    };
    const grid = (entries) => h("dl.ms-stats", entries.map(([k, v]) => h("div", h("dt", k), h("dd", v))));

    const details = (s) => {
      const p = s.currentlyPlaying;
      const entries = [["User", s.user.username || "Unknown user"], ["Device", s.sessionName], ["Server", s.integration.name], ["Session ID", s.sessionId]];
      if (p) {
        entries.push(["Status", facts(s).status], ["Location", p.location ? p.location.toUpperCase() : null], ...detailEntries(s));
      }
      Hearth.sheet({ title: p ? p.name : s.sessionName, body: grid(entries.filter(([, v]) => v)), actions: [{ label: "Close" }] });
    };

    const playing = sessions.filter((s) => s.currentlyPlaying);
    const showStats = o.detailedSessionLimit > 0 && playing.length > 0 && playing.length <= o.detailedSessionLimit;
    const rows = sessions.map((s) => {
      const p = s.currentlyPlaying;
      const f = p ? facts(s) : null;
      const location = p && o.showLocation ? p.location : null;
      const rate = p && o.showBitrate ? bitrate(p.bitrateKbps) : null;
      return h("li.ms-row", { tabIndex: 0, onclick: () => details(s), onkeydown: (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); details(s); } } },
        h("div.ms-main",
          h("span.ms-avatar", s.user.profilePictureUrl ? h("img", { src: s.user.profilePictureUrl, alt: "", loading: "lazy", referrerPolicy: "no-referrer", onerror: (e) => e.target.remove() }) : null,
            h("span", (s.user.username || "?").charAt(0).toUpperCase())),
          h("div.ms-who", h("b", s.user.username || "Unknown user"), h("small", s.sessionName)),
          h("div.ms-what",
            p ? h("div.ms-title", icon(f.paused ? "pause" : typeIcon[p.type] || "video"), h("span", { title: p.name }, p.name),
              f.paused ? h("small.ms-paused", "Paused") : f.remaining !== null ? h("small", `${f.remaining} min left`)
                : f.isBook && f.percent !== null && f.percent !== undefined ? h("small", `${Math.round(f.percent)}%`) : null) : h("small", s.sessionName),
            p && f.subtitle ? h("small.ms-sub", f.subtitle) : null,
            f && f.progress !== null ? meter(f.progress, f.paused ? "paused" : "") : null),
          p ? h("div.ms-status",
            h("span.ms-badge" + (p.transcoding ? ".transcode" : ""), f.status),
            location ? h("small", icon(location === "lan" ? "home" : "globe"), location.toUpperCase()) : null,
            rate ? h("small", rate) : null) : null),
        showStats && p && !f.isBook ? grid(detailEntries(s)) : null);
    });

    const total = o.showBitrate ? bitrate(sessions.reduce((sum, s) => sum + ((s.currentlyPlaying && s.currentlyPlaying.bitrateKbps) || 0), 0)) : null;
    const sources = results.filter((r) => r.data && r.data.length);
    const foot = h("footer.ms-foot",
      h("span", icon("video"), `${sessions.length} active stream${sessions.length === 1 ? "" : "s"}`, total ? h("small", ` · Total: ${total}`) : null),
      h("span.ms-sources", sources.map((r) => h("span", iconImg((ctx.integrationDefs[r.integration.kind] || {}).icon, r.integration.name, "tiny"), r.integration.name))));
    Hearth.W.put(ctx.el, h("div.ms",
      rows.length ? h("ul.ms-list", rows) : note(o.showOnlyPlaying ? "Nothing is playing right now." : "No one is connected right now."),
      foot), errors(results));
  },
});
