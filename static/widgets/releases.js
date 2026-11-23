// The "releases" widget: latest releases grouped into New, Needs attention, Up to date and Quiet,
// like Homarr's. Viewed releases are remembered in this browser.
Hearth.widget("releases", {
  render(ctx) {
    const { h, icon, iconImg, ago, num, markdown, toast } = Hearth;
    const { pending, note, sized } = Hearth.W;
    if (pending(ctx)) return;
    sized(ctx);
    const o = ctx.options;
    const store = {
      get(key, fallback) { try { const v = JSON.parse(localStorage.getItem(key)); return v ?? fallback; } catch { return fallback; } },
      set(key, v) { try { localStorage.setItem(key, JSON.stringify(v)); } catch {} },
    };
    const viewedKey = `hearth.releases.viewed.${ctx.item.id}`;
    const collapsedKey = `hearth.releases.collapsed.${ctx.item.id}`;
    const viewed = store.get(viewedKey, {});
    const collapsed = new Set(store.get(collapsedKey, ["quiet"]));

    // --- classification (Homarr's display.ts) ---------------------------------------------------
    const UNIT = { h: 3600e3, d: 86400e3, w: 7 * 86400e3, M: 30 * 86400e3, y: 365 * 86400e3 };
    const within = (date, rel) => {
      const m = /^([1-9]\d*)([hdwMy])$/.exec(rel || "");
      return !!m && Date.now() - date.getTime() <= Number(m[1]) * UNIT[m[2]];
    };
    const SECTION = { new: "new", outdated: "attention", error: "attention", upToDate: "upToDate", quiet: "quiet" };
    const entries = (ctx.data.entries || []).map((e) => {
      const r = e.result || {};
      if (!r.success) return { ...e, kind: "error", error: (r.error && r.error.code) || "noProviderResponse" };
      const d = r.data;
      const publishedAt = d.latestReleaseAt ? new Date(d.latestReleaseAt) : null;
      const isViewed = viewed[e.id] === d.latestRelease;
      let kind = "upToDate";
      if (!isViewed && publishedAt && within(publishedAt, o.newReleaseWithin)) kind = "new";
      else if (e.integrations.some((i) => i.isUpToDate === false)) kind = "outdated";
      else if (o.staleReleaseWithin !== "never" && publishedAt && !within(publishedAt, o.staleReleaseWithin)) kind = "quiet";
      return { ...e, ...d, kind, isViewed, publishedAt, version: d.latestRelease };
    });
    const visibleSections = o.sections || ["new", "attention", "upToDate", "quiet"];
    const visible = entries.filter((e) => visibleSections.includes(SECTION[e.kind]));
    const byRecency = (a, b) => (b.publishedAt ? b.publishedAt.getTime() : 0) - (a.publishedAt ? a.publishedAt.getTime() : 0);

    const markViewed = (list) => {
      for (const e of list) if (e.version) viewed[e.id] = e.version;
      store.set(viewedKey, viewed);
      Hearth.widgets.releases.render(ctx);
    };

    // --- changelog digest (Homarr's summarizeChangelog) ----------------------------------------
    const digest = (notes) => {
      if (!notes) return { changes: 0 };
      const lines = notes.split(/\r?\n/);
      const changes = lines.filter((l) => /^\s*[-*+]\s+\S/.test(l)).length;
      const readable = lines.map((l) => l
        .replace(/!\[[^\]]*\]\([^)]*\)/g, "").replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
        .replace(/\s+by @[\w-]+(?:\[bot\])? in https?:\/\/\S+/g, "").replace(/https?:\/\/\S+/g, "")
        .replace(/<[^>]+>/g, " ").replace(/\[![A-Z]+\]/g, "").replace(/:[a-z][a-z0-9_+-]*:/g, "")
        .replace(/^\s*(#{1,6}|[-*+]|\d+\.|>)\s*/, "").replace(/[*_`~]/g, "").replace(/\s{2,}/g, " ").trim())
        .filter((l) => l.length > 3 && !/^(what'?s changed|changelog|release notes|full changelog|https?:)/i.test(l));
      return { snippet: readable.slice(0, 3).join(" · ") || undefined, changes };
    };
    const truncate = (v) => (v.length > 20 ? v.slice(0, 17) + "…" : v);

    // --- pieces ------------------------------------------------------------------------------------
    const repoIcon = (e) => iconImg(e.iconUrl || (e.provider && e.provider.iconUrl), e.name, "small");
    const STATUS = { new: "new, not viewed", outdated: "running an older version", error: "could not be checked", upToDate: "up to date", quiet: "quiet" };

    const detail = (e) => {
      const notes = e.releaseDescription;
      Hearth.sheet({
        title: `${e.name} ${e.version || ""}`,
        wide: true,
        body: h("div.rel-detail",
          e.projectDescription ? h("p.rel-desc", e.projectDescription) : null,
          h("div.rel-facts",
            e.publishedAt ? h("span", `Published ${ago(e.publishedAt)}`) : null,
            e.resolvedFromTag ? h("span", `from :${e.resolvedFromTag}`) : null,
            e.starsCount !== undefined ? h("span", `${num(e.starsCount)} stars`) : null,
            e.forksCount !== undefined ? h("span", `${num(e.forksCount)} forks`) : null,
            e.openIssues !== undefined ? h("span", `${num(e.openIssues)} open issue${e.openIssues === 1 ? "" : "s"}`) : null,
            e.createdAt ? h("span", `Created ${ago(e.createdAt)}`) : null),
          e.integrations.length ? h("div.rel-running", h("h4", "Running versions"), e.integrations.map((i) =>
            h("div.rel-run", h("span", i.name), h("code", i.version),
              h("span.rel-pill." + (i.isUpToDate === true ? "ok" : i.isUpToDate === false ? "bad" : "unknown"),
                i.isUpToDate === true ? "Up to date" : i.isUpToDate === false ? "Update available" : "Unknown")))) : null,
          h("h4", "What changed"),
          notes ? h("div.prose.rel-notes", { html: markdown(notes) }) : note(`${e.provider ? e.provider.name : "The provider"} doesn't publish release notes for this source.`),
          h("div.inline",
            e.releaseUrl ? h("a.button.small", { href: e.releaseUrl, target: "_blank", rel: "noopener" }, icon("external"), "Release") : null,
            e.projectUrl ? h("a.button.small", { href: e.projectUrl, target: "_blank", rel: "noopener" }, icon("external"), "Project") : null,
            e.version ? h("button.button.small", { type: "button", onclick: async () => {
              try { await navigator.clipboard.writeText(e.version); toast("Version copied."); } catch { toast(e.version); }
            } }, icon("copy"), "Copy version") : null)),
        actions: [
          ...(e.kind === "new" ? [{ label: "Mark as viewed", onClick: (close) => { close(); markViewed([e]); } }] : []),
          { spacer: true }, { label: "Close" },
        ],
      });
    };

    const row = (e) => {
      const d = o.showChangelogPreview && o.layout !== "compact" ? digest(e.releaseDescription) : null;
      const tags = [
        e.kind === "new" ? h("span.rel-tag.new", "New") : null,
        e.isPreRelease ? h("span.rel-tag", "Pre-release") : null,
        e.resolvedFromTag ? h("span.rel-tag", `from :${e.resolvedFromTag}`) : null,
        e.kind === "quiet" ? h("span.rel-tag", "Quiet") : null,
        e.isArchived ? h("span.rel-tag", "Archived") : null,
        e.isFork ? h("span.rel-tag", "Fork") : null,
      ];
      return h("li.rel-row.k-" + e.kind, { id: `rel-${ctx.item.id}-${e.id}`, title: `${e.name}: ${STATUS[e.kind]}` },
        h("button.rel-main.no-drag", { type: "button", onclick: () => detail(e) },
          repoIcon(e),
          h("span.rel-text",
            h("span.rel-line", h("b.rel-name", e.name), h("code.rel-version", { title: e.version }, truncate(e.version || "")), tags),
            o.layout !== "compact" ? h("small.rel-meta",
              e.publishedAt ? ago(e.publishedAt) : "",
              e.integrations.map((i) => h("span.rel-pill." + (i.isUpToDate === false ? "bad" : i.isUpToDate ? "ok" : "unknown"), { title: `${i.name} runs ${i.version}` }, `${i.name} ${truncate(i.version)}`))) : null,
            d && d.snippet ? h("small.rel-snippet", d.snippet) : null)),
        e.kind === "new" ? h("button.icon-button.tiny.no-drag", { type: "button", title: `Mark ${e.name} ${e.version} as viewed`, onclick: () => markViewed([e]) }, icon("check")) : null);
    };

    const ISSUE = {
      rateLimited: ["Rate limited by {p}", "Wait for the limit to reset. Results are kept for six hours once they load."],
      notFound: ["Repository or image not found", "Check the identifier and provider in the widget settings. Private projects aren't supported."],
      noMatchingVersion: ["No version matches the filter", "Loosen the prefix, suffix or precision of these repositories."],
      noReleasesFound: ["No releases published yet", "The provider has no releases or tags for this project yet."],
      invalidIdentifier: ["Invalid identifier", "Use the provider's format, like owner/name for GitHub or the image path for registries."],
      noProviderSelected: ["No provider selected", "Start the line with a provider, like github:owner/name."],
      noProviderResponse: ["No response from {p}", "They're checked again on the next refresh."],
      unexpected: ["Unexpected {p} error", "Something went wrong while checking. Try again later."],
    };
    const issues = () => {
      const groups = new Map();
      for (const e of visible.filter((x) => x.kind === "error")) {
        const key = `${e.provider ? e.provider.kind : "none"}:${e.error}`;
        const g = groups.get(key) || { code: e.error, provider: e.provider ? e.provider.name : "the provider", entries: [] };
        g.entries.push(e);
        groups.set(key, g);
      }
      return [...groups.values()].map((g) => {
        const [title, hint] = ISSUE[g.code] || ISSUE.unexpected;
        return h("li.rel-issue",
          h("b", title.replace("{p}", g.provider)),
          h("small", hint),
          h("small.rel-affected", `${g.entries.length} affected: ${g.entries.map((e) => e.name).join(", ")}`));
      });
    };

    // --- summary --------------------------------------------------------------------------------
    const counts = { new: 0, outdated: 0, error: 0 };
    for (const e of entries) if (counts[e.kind] !== undefined) counts[e.kind]++;
    let summary = null;
    if (o.summary !== "hidden" && entries.length) {
      const text = counts.new
        ? h("span", h("b", String(counts.new)), ` new release${counts.new === 1 ? "" : "s"} `, h("small", `of ${entries.length} tracked`))
        : h("span", "All caught up ", h("small", `· ${entries.length} tracked`));
      const extra = [counts.outdated ? h("small.rel-warn", `${counts.outdated} outdated`) : null, counts.error ? h("small.rel-warn", `${counts.error} failing`) : null];
      const bar = o.summary === "detailed"
        ? h("div.rel-bar", entries.map((e) => h("button.no-drag.k-" + e.kind, { type: "button", title: `${e.name}: ${STATUS[e.kind]}`, onclick: () => {
            const el = document.getElementById(`rel-${ctx.item.id}-${e.id}`);
            if (el) el.scrollIntoView({ block: "nearest", behavior: "smooth" });
          } })))
        : null;
      summary = h("div.rel-summary", h("div.rel-summary-line", text, extra), bar);
    }
    const serviceErrors = (ctx.data.serviceErrors || []).length
      ? h("small.rel-warn", `Couldn't read the running version of ${ctx.data.serviceErrors.map((s) => s.integrationName).join(", ")}.`) : null;

    // --- sections -------------------------------------------------------------------------------
    let body;
    if (!entries.length) body = note(ctx.canModify ? "Add repositories in this widget's settings." : "No repositories yet.");
    else if (!o.groupReleases) {
      body = h("ul.rel-list", visible.filter((e) => e.kind !== "error").sort(byRecency).map(row), issues());
    } else {
      const LABEL = { new: "New", attention: "Needs attention", upToDate: "Up to date", quiet: "Quiet" };
      body = ["new", "attention", "upToDate", "quiet"].filter((s) => visibleSections.includes(s)).map((s) => {
        const rows = visible.filter((e) => e.kind !== "error" && SECTION[e.kind] === s).sort(byRecency);
        const issueRows = s === "attention" ? issues() : [];
        const count = rows.length + visible.filter((e) => e.kind === "error" && s === "attention").length;
        if (!count) return null;
        const isCollapsed = collapsed.has(s);
        const toggle = () => {
          isCollapsed ? collapsed.delete(s) : collapsed.add(s);
          store.set(collapsedKey, [...collapsed]);
          Hearth.widgets.releases.render(ctx);
        };
        return h("section.rel-section",
          h("header.rel-section-head",
            h("button.rel-toggle.no-drag", { type: "button", "aria-expanded": String(!isCollapsed), onclick: toggle },
              icon(isCollapsed ? "chevron" : "chevron-down"), h("span", LABEL[s]), h("small", String(count))),
            s === "new" && rows.length > 1 ? h("button.button.small.no-drag", { type: "button", onclick: () => markViewed(rows) }, "Mark all as viewed") : null),
          isCollapsed ? null : h("ul.rel-list", rows.map(row), issueRows));
      });
    }
    Hearth.W.put(ctx.el, h("div.releases.layout-" + o.layout, summary, serviceErrors, h("div.rel-scroll", body)));
  },
});
