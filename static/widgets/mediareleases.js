// The "mediaReleases" widget: what was added lately to your media servers.
// Ported from Homarr's media-releases widget.
Hearth.widget("mediaReleases", {
  render(ctx) {
    const { h, icon } = Hearth;
    const { pending, errors, note, needsIntegrations, iconImg } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const o = ctx.options;
    const results = ctx.data || [];
    const releases = results.flatMap((r) => (r.data || []).map((m) => ({ ...m, integration: r.integration })));
    const typeColor = { movie: "blue", tv: "violet", music: "green", book: "orange", game: "yellow", video: "red", article: "red" };
    const date = (d) => {
      if (!d) return "–";
      const dt = new Date(d);
      // Plex sends dates without a time; those are stored as midnight UTC.
      const dateOnly = dt.getUTCHours() === 0 && dt.getUTCMinutes() === 0 && dt.getUTCSeconds() === 0;
      return dt.toLocaleString(undefined, dateOnly
        ? { year: "numeric", month: "2-digit", day: "2-digit", timeZone: "UTC" }
        : { year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hour12: false });
    };
    const length = (m) => {
      if (!m.length) return null;
      if (m.type === "book") return [icon("notes"), `${m.length} pages`];
      return [icon("clock"), `${Math.round(m.length / 60)}min`];
    };
    const poster = o.layout === "poster";
    const items = releases.map((m) => {
      const info = [h("span", icon("calendar"), date(m.releaseDate)), length(m) ? h("span", length(m)) : null,
        m.producer ? h("span", m.producer) : null, m.rating ? h("span", "★ ", m.rating) : null].filter(Boolean);
      return h("li",
        h(m.href ? "a.rel-item" : "div.rel-item", { href: m.href || null, target: m.href ? "_blank" : null, rel: m.href ? "noopener" : null, title: o.showDescriptionTooltip && m.description ? m.description : m.title },
          !poster && m.backdrop ? h("img.rel-backdrop", { src: m.backdrop, alt: "", loading: "lazy", decoding: "async", referrerPolicy: "no-referrer", onerror: (e) => e.target.remove() }) : null,
          poster ? (m.poster ? h("img.rel-poster", { src: m.poster, alt: m.title, loading: "lazy", referrerPolicy: "no-referrer", onerror: (e) => e.target.remove() }) : h("span.rel-poster.pad")) : null,
          h("div.rel-text",
            h("b", m.title),
            m.subtitle ? h("span.rel-sub", m.subtitle) : null,
            h("div.rel-info", info),
            m.tags && m.tags.length ? h("div.rel-tags", m.tags.slice(0, 3).map((t) => h("small", t)), m.tags.length > 3 ? h("small", `+${m.tags.length - 3}`) : null) : null),
          o.showType || o.showSource ? h("div.rel-side",
            o.showType ? h("span.rel-type", { style: `--pill: var(--c-${typeColor[m.type] || "blue"})` }, m.type) : null,
            o.showSource ? h("span.rel-source", iconImg((ctx.integrationDefs[m.integration.kind] || {}).icon, m.integration.name, "tiny")) : null) : null));
    });
    Hearth.W.put(ctx.el, items.length ? h("ul.rel-list" + (poster ? ".poster" : ""), items) : note("Nothing new yet."), errors(results));
  },
});
