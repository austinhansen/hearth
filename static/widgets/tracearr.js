// The "tracearr" widget: stats, active streams, rule violations and recent activity.
// Ported from Homarr's tracearr widget.
Hearth.widget("tracearr", {
  render(ctx) {
    const { h, icon, duration } = Hearth;
    const { pending, errors, note, needsIntegrations, meter } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const o = ctx.options;
    const results = ctx.data || [];
    const ok = results.filter((r) => r.data);
    const withSource = (list, r) => (list || []).map((x) => ({ ...x, source: r.integration.name }));
    const streams = ok.flatMap((r) => withSource(r.data.streams && r.data.streams.data, r));
    const violations = ok.flatMap((r) => withSource(r.data.violations && r.data.violations.data, r));
    const activity = ok.flatMap((r) => withSource(r.data.recentActivity && r.data.recentActivity.data, r));
    const showSource = results.length > 1;
    const bitrate = (kbps) => (!kbps || kbps <= 0 ? "—" : kbps >= 1000 ? `${(kbps / 1000).toFixed(1)} Mbps` : `${Math.round(kbps)} kbps`);
    const day = (d) => (d ? new Date(d).toLocaleDateString() : "");
    const avatar = (src, name) => h("span.ta-avatar", src ? h("img", { src, alt: "", loading: "lazy", onerror: (e) => e.target.remove() }) : null, h("span", (name || "?").charAt(0).toUpperCase()));
    const pill = (text, c) => h("span.ta-pill", { style: `--pill: var(--c-${c})` }, text);
    const episode = (x, withTitle) => x.mediaType === "episode" && x.showTitle
      ? `${x.showTitle} - S${x.seasonNumber ?? 0}E${x.episodeNumber ?? 0}${withTitle ? ` - ${x.mediaTitle}` : ""}`
      : x.mediaTitle;
    const sections = [];

    if (o.showStats) {
      const sum = (f) => ok.reduce((s, r) => s + (f(r.data) || 0), 0);
      const totalKbps = streams.reduce((s, x) => s + (x.bitrate > 0 ? x.bitrate : 0), 0);
      sections.push(h("div.ta-stats",
        [["video", "Active streams", sum((d) => d.stats.activeStreams)],
          ["users", "Total users", sum((d) => d.stats.totalUsers)],
          ["refresh", "Transcodes", `${sum((d) => d.streams.summary && d.streams.summary.transcodes)}/${sum((d) => d.streams.summary && d.streams.summary.total)}`],
          ["globe", "Bandwidth", bitrate(totalKbps)]]
          .map(([ic, label, value]) => h("div.ta-stat", icon(ic), h("span", h("small", label), h("b", value))))));
    }

    if (o.showStreams) {
      const decision = { directplay: ["Direct Play", "green"], transcode: ["Transcode", "orange"], copy: ["Direct Stream", "blue"] };
      sections.push(streams.length ? h("div.ta-list", streams.map((s) => {
        const pct = s.durationMs > 0 ? (s.progressMs / s.durationMs) * 100 : 0;
        const d = decision[s.videoDecision];
        return h("div.ta-card",
          s.posterUrl ? h("span.ta-poster", { style: `background-image: url("${s.posterUrl}")` }) : null,
          h("div.ta-line",
            icon(s.state === "playing" ? "play" : "pause", s.state === "playing" ? "ta-playing" : "ta-paused"),
            h("b", s.username),
            h("span.ta-badges", s.resolution ? pill(s.resolution, "blue") : null, d ? pill(d[0], d[1]) : null)),
          h("small.ta-media", { title: episode(s, true) }, episode(s, true)),
          s.durationMs > 0 ? h("div.ta-progress", meter(pct), h("small", `${duration(s.progressMs)} / ${duration(s.durationMs)}`)) : null,
          s.player || s.device || showSource ? h("small.ta-media", [s.player || s.device, showSource ? s.source : null].filter(Boolean).join(" · ")) : null);
      })) : note("No active streams"));
    }

    if (o.showViolations) {
      const sev = { high: "red", medium: "orange", low: "yellow" };
      sections.push(h("section.ta-section", h("h4", "Violations"),
        violations.length ? h("div.ta-list", violations.map((v) => h("div.ta-row",
          h("span.ta-sev", { style: `color: var(--c-${sev[v.severity] || "yellow"})` }, "▲"),
          avatar(v.user && v.user.avatarUrl, v.user && v.user.username),
          h("span.ta-text", h("b", v.user && v.user.username), h("small", `Rule: ${v.rule && v.rule.name}${showSource ? ` · ${v.source}` : ""}`)),
          h("span.ta-end", pill(v.severity, sev[v.severity] || "yellow"), h("small", day(v.createdAt)))))) : note("No recent violations")));
    }

    if (o.showRecentActivity) {
      sections.push(h("section.ta-section", h("h4", "Recent activity"),
        activity.length ? h("div.ta-list", activity.map((s) => h("div.ta-row",
          avatar(s.user && s.user.avatarUrl, s.user && s.user.username),
          h("span.ta-text", h("b", episode(s, false)), h("small", [s.user && s.user.username, s.serverName, showSource ? s.source : null].filter(Boolean).join(" • "))),
          h("span.ta-end", s.watched ? pill("Watched", "green") : pill("Partial", "blue"), h("small", day(s.startedAt)))))) : note("No recent activity")));
    }

    if (!sections.length) sections.push(note("No sections enabled"));
    Hearth.W.put(ctx.el, h("div.ta", showSource && ok.length ? h("small.ta-sources", ok.map((r) => r.integration.name).join(" · ")) : null, sections), errors(results));
  },
});
