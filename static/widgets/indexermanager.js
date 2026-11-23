// The "indexerManager" widget: indexers from Prowlarr or Jackett and their health, with
// "Test all". Ported from Homarr's widgets/src/indexer-manager.
Hearth.widget("indexerManager", {
  render(ctx) {
    const { h, icon, toast } = Hearth;
    const { pending, note, needsIntegrations } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const results = ctx.data || [];
    const el = ctx.el;

    // healthy | unhealthy | disabled | unknown, as Homarr's getIndexerDisplayStatus.
    const statusOf = (i) => (!i.enabled ? "disabled" : i.status === null || i.status === undefined ? "unknown" : i.status ? "healthy" : "unhealthy");
    const LABEL = { healthy: "Healthy", unhealthy: "Unhealthy", disabled: "Disabled", unknown: "Health unavailable" };
    const unknownMark = () => h("span.ix-unknown", { "aria-hidden": "true" }, "?");
    const mark = (s) => h("span.ix-status." + s, { title: LABEL[s], role: "img", "aria-label": LABEL[s] },
      s === "healthy" ? icon("check") : s === "unknown" ? unknownMark() : icon("x"));
    const safeUrl = (u) => { try { const url = new URL(u); return url.protocol === "http:" || url.protocol === "https:" ? url.href : null; } catch { return null; } };

    const canInteract = results.length > 0 && results.every((r) => r.integration.interact);
    const testAll = async () => {
      if (!canInteract || el.dataset.testing === "1" || ctx.editing) return;
      el.dataset.testing = "1";
      el.dataset.testFailed = "";
      draw();
      try {
        const r = await ctx.action({ action: "testAll" });
        const bad = ((r && r.results) || []).filter((x) => x.error);
        if (bad.length) {
          el.dataset.testFailed = "1";
          toast(bad.map((x) => `${x.integrationName}: ${x.error}`).join(" "), 6000);
        } else {
          toast("Every indexer passed its test.");
        }
      } catch (e) {
        el.dataset.testFailed = "1";
        toast(e.message || "The indexer test failed. Try again.");
      } finally {
        el.dataset.testing = "";
        draw();
      }
    };

    function draw() {
      const busy = el.dataset.testing === "1";
      const err = el.dataset.testFailed === "1";
      const short = ctx.item.h <= 2;
      const disabled = ctx.editing || !canInteract || busy;
      const label = busy ? "Testing…" : "Test all";
      const title = !canInteract ? "You don't have permission to test these indexers." : label;
      const head = h("header.ix-head",
        icon("search"), h("b", "Indexer manager"),
        short ? h("button.icon-button.tiny.no-drag" + (err ? ".ix-error" : ""), { type: "button", title, "aria-label": "Test all", disabled, onclick: testAll }, icon(busy ? "refresh" : "check")) : null);
      const indexerCount = results.reduce((n, r) => n + (r.data ? r.data.length : 0), 0);
      const anyError = results.some((r) => r.error);
      const groups = results.map((r) => {
        const showName = results.length > 1 || r.error;
        return h("section.ix-group",
          showName ? h("div.ix-group-head", h("span", r.integration.name), r.error ? h("span.ix-badge", { title: r.error }, "Error") : null) : null,
          r.error && results.length === 1 ? h("p.widget-note.error", r.error) : null,
          (r.data || []).map((i) => {
            const s = statusOf(i);
            const href = safeUrl(i.url);
            const name = href
              ? h("a.ix-name.no-drag", { href, title: href, target: ctx.options.openIndexerSiteInNewTab ? "_blank" : "_self", rel: ctx.options.openIndexerSiteInNewTab ? "noopener noreferrer" : null }, i.name)
              : h("span.ix-name", i.name);
            return h("div.ix-row", name, mark(s));
          }));
      });
      const list = indexerCount === 0 && !anyError ? note("No indexers yet.") : h("div.ix-list", groups);
      const button = short ? null : h("button.button.small.ix-test.no-drag" + (err ? ".ix-error" : ""), { type: "button", title, disabled, onclick: testAll }, icon(busy ? "refresh" : "check"), label);
      Hearth.W.put(el, h("div.indexer-manager", head, list, button));
    }
    draw();
  },
});
