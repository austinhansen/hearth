// The "bookmarks" widget: links to apps and direct addresses ("url:<href>" in items), as a
// list, grid or icons, optionally under collapsible groups. The layout plan follows Homarr's
// bookmarks/layout.ts: the widget's size picks columns, card orientation and what each card shows.
(() => {
  const URL_PREFIX = "url:";
  const SPACING = { xs: 10, sm: 12, md: 16, lg: 20, xl: 32 };
  const GROUP_CONTROL = 28;
  const GROUP_SPACING = 4;
  const UNGROUPED_HEADING = 18;

  const WIDTHS = [
    { minWidth: 900, adaptiveColumns: 4, compactColumns: 4, gridColumns: 5, iconColumns: 10, rowItemWidth: 180, adaptiveOrientation: "vertical", showHostname: true, showTitle: true },
    { minWidth: 720, adaptiveColumns: 3, compactColumns: 3, gridColumns: 4, iconColumns: 8, rowItemWidth: 172, adaptiveOrientation: "horizontal", showHostname: true, showTitle: true },
    { minWidth: 480, adaptiveColumns: 2, compactColumns: 2, gridColumns: 3, iconColumns: 6, rowItemWidth: 160, adaptiveOrientation: "horizontal", showHostname: true, showTitle: true },
    { minWidth: 300, adaptiveColumns: 2, compactColumns: 1, gridColumns: 2, iconColumns: 4, rowItemWidth: 144, adaptiveOrientation: "horizontal", showHostname: false, showTitle: true },
    { minWidth: 180, adaptiveColumns: 1, compactColumns: 1, gridColumns: 1, iconColumns: 3, rowItemWidth: 136, adaptiveOrientation: "horizontal", showHostname: false, showTitle: true },
    { minWidth: 0, adaptiveColumns: 1, compactColumns: 1, gridColumns: 1, iconColumns: 2, rowItemWidth: 112, adaptiveOrientation: "icon", showHostname: false, showTitle: false },
  ];
  const HEIGHTS = [
    { minHeight: 300, columnItemHeight: 72, itemHeight: 128, rowItemHeight: 128, orientation: "vertical", showHostname: true, showTitle: true },
    { minHeight: 180, columnItemHeight: 64, itemHeight: 128, rowItemHeight: 112, orientation: "horizontal", showHostname: true, showTitle: true },
    { minHeight: 110, columnItemHeight: 56, itemHeight: 80, rowItemHeight: 80, orientation: "horizontal", showHostname: false, showTitle: true },
    { minHeight: 60, columnItemHeight: 48, itemHeight: 48, rowItemHeight: 56, orientation: "icon", showHostname: false, showTitle: false },
    { minHeight: 0, columnItemHeight: 32, itemHeight: 32, rowItemHeight: 40, orientation: "icon", showHostname: false, showTitle: false },
  ];

  // The densest height setting, from the preferred one down, at which every row fits.
  function density(columns, gap, height, count, preferred) {
    const rows = Math.ceil(count / Math.max(1, columns));
    const totalGap = Math.max(0, rows - 1) * Math.max(0, gap);
    return HEIGHTS.slice(HEIGHTS.indexOf(preferred)).find((s) => rows * s.itemHeight + totalGap <= height) || HEIGHTS[4];
  }
  const densityGap = (gap, s) => (s.itemHeight > 32 && s.columnItemHeight > 32 ? gap : Math.min(gap, 4));

  /** Homarr's getBookmarkDisplayPlan (without the advanced display mode). */
  function plan({ width, height, gap, count, layout, hideHostname, hideIcon, hideTitle, showFullUrls }) {
    count = Math.max(1, count);
    const w = WIDTHS.find((b) => Math.max(0, width) >= b.minWidth);
    const hs = HEIGHTS.find((b) => Math.max(0, height) >= b.minHeight);
    if (layout === "row") {
      let itemWidth = w.rowItemWidth;
      if (hs.rowItemHeight <= 56) itemWidth = 112;
      if (hs.rowItemHeight <= 40) itemWidth = 96;
      return { columns: count, scroll: true, gap: Math.min(gap, 8), itemHeight: Math.min(hs.rowItemHeight, 64), itemWidth,
        orientation: w.showTitle ? "horizontal" : "icon", showHostname: w.showHostname && hs.showHostname, showTitle: w.showTitle };
    }
    if (layout === "column") {
      const itemGap = Math.min(gap, 4);
      const each = (height - Math.max(0, count - 1) * itemGap) / count;
      const showTitle = w.showTitle || (showFullUrls && hideIcon && !hideTitle);
      const itemHeight = (!hideHostname || showFullUrls) && showTitle && each >= 48 ? 48 : 32;
      return { columns: 1, scroll: false, gap: itemGap, itemHeight, orientation: "horizontal", showHostname: w.showTitle, showTitle: w.showTitle };
    }
    if (layout === "icons") {
      return { columns: Math.min(count, w.iconColumns), scroll: false, gap: Math.min(gap, 8), itemHeight: 56, orientation: "icon", showHostname: false, showTitle: false };
    }
    if (layout === "gridHorizontal") {
      return { columns: Math.min(count, w.compactColumns), scroll: false, gap: Math.min(gap, 8), itemHeight: 56, orientation: "horizontal",
        showHostname: w.showHostname && hs.showHostname, showTitle: w.showTitle && hs.showTitle };
    }
    let columns = w.adaptiveColumns;
    let orientation = w.adaptiveOrientation;
    if (layout === "grid") {
      columns = w.gridColumns;
      orientation = "vertical";
    } else {
      if (hs.orientation === "icon") orientation = "icon";
      if (hs.orientation === "horizontal" && orientation === "vertical") orientation = "horizontal";
    }
    const visible = Math.min(count, columns);
    const d = density(visible, gap, height, count, hs);
    if (layout !== "grid" && d.itemHeight < 80 && orientation === "vertical") orientation = "horizontal";
    const showHostname = orientation !== "icon" && w.showHostname && hs.showHostname && d.showHostname;
    let showTitle = orientation !== "icon" && w.showTitle && hs.showTitle;
    if (layout === "grid") {
      showTitle = showTitle && d.showTitle;
      if (!showHostname && !showTitle) orientation = "icon";
    }
    return { columns: visible, scroll: false, gap: densityGap(gap, d), itemHeight: d.itemHeight, orientation, showHostname, showTitle };
  }

  /** Homarr's getBookmarkCardDisplay: the hide switches applied to a plan. */
  function cardDisplay(p, o) {
    let orientation = p.orientation;
    let showTitle = !o.hideTitle && p.showTitle;
    if (o.hideIcon && !o.hideTitle && !showTitle) {
      orientation = "horizontal";
      showTitle = true;
    }
    let showHostname = !o.hideHostname && p.showHostname;
    if (p.itemHeight <= 32 && showTitle) showHostname = false;
    const showIcon = !o.hideIcon || (!showTitle && !showHostname);
    return { orientation, showHostname, showIcon, showTitle };
  }

  const host = (u) => { try { return new URL(u).hostname; } catch { return ""; } };
  const favicon = (u) => { try { return new URL(u).origin + "/favicon.ico"; } catch { return ""; } };

  /** Items as bookmarks: { id, name, href, iconUrl, description, appId }. */
  function bookmarks(ctx) {
    return (ctx.options.items || []).flatMap((id) => {
      if (typeof id !== "string") return [];
      if (id.startsWith(URL_PREFIX)) {
        const href = id.slice(URL_PREFIX.length);
        const name = host(href);
        return name ? [{ id, name, href, iconUrl: favicon(href), description: "" }] : [];
      }
      const a = ctx.apps[id];
      return a ? [{ id, name: a.name, href: a.href || "", iconUrl: a.iconUrl || favicon(a.href), description: a.description, appId: a.id }] : [];
    });
  }

  Hearth.widget("bookmarks", {
    render(ctx) {
      const { h, icon, toast } = Hearth;
      const { note, iconImg } = Hearth.W;
      const o = ctx.options;
      const data = bookmarks(ctx);

      // Groups, in order; each bookmark appears under the first group naming it.
      const taken = new Set();
      const sections = (Array.isArray(o.groups) ? o.groups : []).flatMap((g) => {
        const items = data.filter((b) => (g.itemIds || []).includes(b.id) && !taken.has(b.id));
        items.forEach((b) => taken.add(b.id));
        return items.length ? [{ id: g.id, name: g.name, items }] : [];
      });
      const ungrouped = data.filter((b) => !taken.has(b.id));
      const collapsedKey = `hearth-bookmarks-collapsed-${ctx.item.id}`;
      let collapsed = [];
      try { collapsed = JSON.parse(localStorage.getItem(collapsedKey) || "[]"); } catch { /* none */ }

      const showTitle = o.showTitle && !!o.title;
      const gap = SPACING[o.spacing] ?? SPACING.xs;
      const open = sections.filter((s) => !collapsed.includes(s.id));
      const count = sections.length && o.layout === "column"
        ? ungrouped.length + open.reduce((n, s) => n + s.items.length, 0) : data.length;
      // The plan for the widget's current size, less the title and group headings.
      const planNow = () => {
        let height = Math.max(0, (ctx.el.clientHeight || 200) - (showTitle ? o.titleSize * 1.2 + 8 : 0));
        if (sections.length && o.layout === "column") {
          height -= sections.length * GROUP_CONTROL + open.length * GROUP_SPACING;
          if (ungrouped.length) height -= UNGROUPED_HEADING + GROUP_SPACING * 2;
        }
        return plan({ width: ctx.el.clientWidth || 300, height: Math.max(0, height), gap, count, layout: o.layout,
          hideHostname: o.hideHostname, hideIcon: o.hideIcon, hideTitle: o.hideTitle, showFullUrls: o.showFullUrls });
      };
      const p = planNow();
      const show = cardDisplay(p, o);
      const fullUrls = o.showFullUrls && show.orientation !== "icon";

      const card = (b) => {
        const st = b.appId ? ctx.status[b.appId] : null;
        const iconOnly = show.orientation === "icon" || (!show.showTitle && !show.showHostname);
        const dot = st && !ctx.board.appearance.disableStatus ? h("span.dot" + (st.up ? ".up" : ".down")) : null;
        const text = iconOnly ? null : h("span.bm-text",
          show.showTitle && !(fullUrls && p.itemHeight <= 32) ? h("span.bm-name", b.name) : null,
          fullUrls ? h("small", { title: b.href }, b.href) : show.showHostname && b.href ? h("small", host(b.href)) : null);
        const body = [show.showIcon ? iconImg(b.iconUrl, b.name, iconOnly && p.itemHeight > 48 ? "" : "small") : null, text, dot];
        const cls = `.bookmark.o-${iconOnly ? "icon" : show.orientation}.v-${o.variant}${o.withBorder || o.variant === "outline" ? ".bordered" : ""}`;
        const style = { minHeight: `${p.itemHeight}px` };
        if (p.scroll) Object.assign(style, { width: `${p.itemWidth}px`, minWidth: `${p.itemWidth}px` });
        const linkAttrs = { href: b.href || null, target: o.openNewTab ? "_blank" : null, rel: o.openNewTab ? "noopener noreferrer" : null };
        const title = [b.name, b.href ? host(b.href) : ""].filter(Boolean).join("\n");
        if (ctx.editing || !b.href) return h("span" + cls, { style, title }, body);
        if (!fullUrls) return h("a" + cls, { ...linkAttrs, style, title, "aria-label": b.name }, body);
        // Full addresses: the link, and a button that copies it.
        const copy = h("button.icon-button.small.bm-copy", { type: "button", title: "Copy address", onclick: async () => {
          try { await navigator.clipboard.writeText(b.href); toast("Address copied"); } catch { toast("Couldn't copy the address"); }
        } }, icon("copy"));
        return h("div" + cls, { style }, h("a.bm-link", { ...linkAttrs, "aria-label": b.name }, body), copy);
      };

      const list = (items) => {
        const cls = `div.bookmarks${p.scroll ? ".scroll" : ""}${o.grow ? ".grow" : ""}`;
        const style = { gap: `${p.gap}px` };
        if (!p.scroll) style.gridTemplateColumns = `repeat(${p.columns}, minmax(0, 1fr))`;
        // Grow: a last row with fewer cards stretches them across the width (Mantine's Grid grow).
        const cards = items.map(card);
        if (o.grow && !p.scroll && p.columns > 1) {
          const rest = items.length % p.columns;
          if (rest) {
            const span = Math.floor(p.columns / rest);
            cards.slice(items.length - rest).forEach((c, i) => {
              c.style.gridColumn = `span ${i === rest - 1 ? p.columns - span * (rest - 1) : span}`;
            });
          }
        }
        return h(cls, { style }, cards);
      };

      let content;
      if (!data.length) {
        content = h("div.bm-empty", icon("bookmark"), note(ctx.canModify ? "Add apps or links in this item's settings." : "No bookmarks yet."));
      } else if (sections.length) {
        content = h("div.bm-groups", { style: { gap: `${GROUP_SPACING}px` } },
          sections.map((s) => {
            const d = h("details.bm-group", { open: !collapsed.includes(s.id) },
              h("summary", h("span", s.name), h("small", String(s.items.length))), list(s.items));
            d.addEventListener("toggle", () => {
              const rest = collapsed.filter((x) => x !== s.id);
              collapsed = d.open ? rest : [...rest, s.id];
              try { localStorage.setItem(collapsedKey, JSON.stringify(collapsed)); } catch { /* private mode */ }
            });
            return d;
          }),
          ungrouped.length ? h("div.bm-ungrouped", h("h4", "Ungrouped"), list(ungrouped)) : null);
      } else {
        content = list(data);
      }

      Hearth.W.put(ctx.el,
        showTitle ? h("h3.widget-title.bm-title", { style: { fontSize: `${o.titleSize}px` } }, o.title) : null,
        h("div.bm-body.layout-" + o.layout, content));

      // Lay out again when a resize changes the plan.
      if (ctx.el._bmResize) ctx.el._bmResize.disconnect();
      if (window.ResizeObserver) {
        const key = JSON.stringify(p);
        let frame = 0;
        const ro = new ResizeObserver(() => {
          cancelAnimationFrame(frame);
          frame = requestAnimationFrame(() => {
            if (!ctx.el.isConnected || !ctx.el.clientWidth) return;
            if (JSON.stringify(planNow()) !== key) Hearth.widgets.bookmarks.render(ctx);
          });
        });
        ro.observe(ctx.el);
        ctx.el._bmResize = ro;
        ctx.onCleanup(() => { cancelAnimationFrame(frame); ro.disconnect(); });
      }
    },
  });
})();
