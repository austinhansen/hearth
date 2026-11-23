// The "mediaRequests-requestList" widget: latest requests, pending first, with approve and
// decline for people allowed to interact. Ported from Homarr's media-requests list widget.
//
// Hearth.mediaRequests holds what the request stats widget shares: colours and the search
// sheet that requests new titles (Homarr's search button).
Hearth.mediaRequests = (() => {
  const { h, icon, toast } = Hearth;
  const color = (c) => (c === "gray" ? "var(--ink-3)" : `var(--c-${c})`);
  const availability = {
    available: ["Available", "green"], partiallyAvailable: ["Partial", "yellow"], processing: ["Processing", "blue"],
    requested: ["Requested", "violet"], pending: ["Pending", "violet"], unknown: ["Unknown", "orange"],
    deleted: ["Deleted", "red"], blacklisted: ["Blacklisted", "gray"],
  };
  const status = {
    pending: ["Pending", "blue", 1], approved: ["Approved", "green", 2], declined: ["Declined", "red", 3],
    failed: ["Failed", "red", 4], completed: ["Completed", "green", 5],
  };
  const pill = ([label, c]) => h("span.mr-pill", { style: `--pill: ${color(c)}` }, label);

  /** The integrations this viewer may search and request through. */
  const searchable = (ctx) => (ctx.data || []).map((r) => r.integration).filter((i) => i.interact);

  /** A button that opens the search sheet, or nothing for people who can't request. */
  function searchButton(ctx) {
    const targets = searchable(ctx);
    if (!targets.length || ctx.editing) return null;
    return h("button.icon-button.tiny.no-drag.mr-search", { type: "button", title: "Search to request", onclick: () => openSearch(ctx, targets) }, icon("search"));
  }

  function openSearch(ctx, targets) {
    let target = targets[0];
    const input = h("input", { type: "search", placeholder: "Search for a movie or show", autocomplete: "off" });
    const list = h("ul.mr-results");
    const picker = targets.length > 1
      ? h("select", { onchange: (e) => { target = targets.find((t) => t.id === e.target.value); run(); } }, targets.map((t) => h("option", { value: t.id }, t.name)))
      : null;
    let seq = 0, timer;
    const request = async (r, button) => {
      button.disabled = true;
      try {
        await ctx.action({ integrationId: target.id, action: "request", mediaType: r.mediaType, mediaId: r.id });
        button.replaceWith(h("small.mr-done", icon("check"), "Requested"));
      } catch (e) { button.disabled = false; toast(e.message); }
    };
    async function run() {
      const q = input.value.trim();
      const mine = ++seq;
      if (!q) { list.replaceChildren(); return; }
      list.replaceChildren(h("li.widget-note", "Searching…"));
      try {
        const results = await ctx.action({ integrationId: target.id, action: "search", query: q });
        if (mine !== seq) return;
        list.replaceChildren(...(results.length ? results.map((r) => {
          const b = r.mediaType === "person" ? null : h("button.button.small", { type: "button", onclick: (e) => request(r, e.currentTarget) }, r.mediaType === "tv" ? "Request all seasons" : "Request");
          return h("li.mr-result",
            r.image ? h("img", { src: r.image, alt: "", loading: "lazy", referrerPolicy: "no-referrer" }) : h("span.mr-poster-pad"),
            h("div",
              h("a", { href: r.href, target: "_blank", rel: "noopener" }, h("b", r.name)),
              h("small", [r.year, { movie: "Movie", tv: "Show", person: "Person" }[r.mediaType]].filter(Boolean).join(" · ")),
              r.overview ? h("p", r.overview) : null),
            b);
        }) : [h("li.widget-note", "Nothing found.")]));
      } catch (e) {
        if (mine === seq) list.replaceChildren(h("li.widget-note.error", e.message));
      }
    }
    input.addEventListener("input", () => { clearTimeout(timer); timer = setTimeout(run, 350); });
    Hearth.sheet({ title: "Request media", wide: true, body: [h("div.mr-search-bar", input, picker), list], actions: [{ label: "Close" }] });
  }

  return { availability, status, pill, color, searchButton };
})();

Hearth.widget("mediaRequests-requestList", {
  render(ctx) {
    const { h, icon, toast } = Hearth;
    const { pending, errors, note, needsIntegrations } = Hearth.W;
    const M = Hearth.mediaRequests;
    Hearth.W.sized(ctx);
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const o = ctx.options;
    const results = ctx.data || [];
    const requests = results.flatMap((r) => (r.data || []).map((q) => ({ ...q, integration: r.integration })));
    requests.sort((a, b) => a.status === b.status
      ? new Date(b.createdAt || 0) - new Date(a.createdAt || 0)
      : (M.status[a.status] || [0, 0, 9])[2] - (M.status[b.status] || [0, 0, 9])[2]);
    const tiny = ctx.item.w <= 2;
    const multi = new Set(requests.map((r) => r.integration.id)).size > 1;
    const target = o.linksTargetNewTab ? "_blank" : "_self";
    const link = (href, cls, text) => (href ? h("a." + cls, { href, target, rel: "noopener", title: text }, text) : h("span." + cls, { title: text }, text));

    const answer = async (r, verb, row) => {
      row.querySelectorAll(".mr-decide button").forEach((b) => (b.disabled = true));
      try { await ctx.action({ integrationId: r.integration.id, action: verb, requestId: r.id }); }
      catch (e) { toast(e.message); row.querySelectorAll(".mr-decide button").forEach((b) => (b.disabled = false)); }
    };

    const rows = requests.map((r) => {
      const year = r.airDate ? new Date(r.airDate).getFullYear() : null;
      const by = r.requestedBy;
      const row = h("li.mr-item." + r.status,
        r.backdropImageUrl ? h("img.mr-backdrop", { src: r.backdropImageUrl, alt: "", loading: "lazy", referrerPolicy: "no-referrer", onerror: (e) => e.target.remove() }) : null,
        tiny ? null : h("img.mr-poster", { src: r.posterImagePath, alt: "", loading: "lazy", referrerPolicy: "no-referrer", onerror: (e) => e.target.remove() }),
        h("div.mr-body",
          h("div.mr-top",
            h("small", Number.isFinite(year) ? year : "TBD"),
            tiny ? null : M.pill(M.availability[r.availability] || M.availability.unknown),
            multi && !tiny ? h("small.mr-source", r.integration.name) : null,
            h("span.mr-user",
              by && by.avatar ? h("img", { src: by.avatar, alt: "", loading: "lazy", referrerPolicy: "no-referrer", onerror: (e) => e.target.remove() }) : null,
              link(by && by.link, "mr-user-name", (by && by.displayName) || "Unknown"))),
          h("div.mr-bottom",
            link(r.href, "mr-title", r.name || "Unknown"),
            r.status === "pending" && r.integration.interact
              ? h("span.mr-decide.no-drag",
                h("button.icon-button.tiny.approve", { type: "button", title: "Approve request", onclick: () => answer(r, "approve", row) }, icon("check")),
                h("button.icon-button.tiny.decline", { type: "button", title: "Decline request", onclick: () => answer(r, "decline", row) }, icon("x")))
              : M.pill(M.status[r.status] || M.status.failed))));
      return row;
    });

    const failed = results.some((r) => r.error);
    const body = rows.length
      ? h("ul.mr-list", rows)
      : failed ? null : h("div.mr-empty", h("b", "No media requests yet"), note("Search for a movie or show to start a request."));
    const search = M.searchButton(ctx);
    const head = search && rows.length ? h("header.mr-head", h("small", `${rows.length} request${rows.length === 1 ? "" : "s"}`), search) : null;
    Hearth.W.put(ctx.el, h("div.mr", head, body, !rows.length && search ? h("div.mr-empty-search", search) : null), errors(results));
  },
});
