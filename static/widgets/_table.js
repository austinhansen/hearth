// Column layouts that people arrange in the widget itself: drag a header to move its column,
// drag the edge between two headers to resize them. Ported from Homarr's
// use-persisted-table-layout and homarr-data-table.
//
// The layout lives in two hidden options of the item, in Homarr's format:
//   columnOrder:  a JSON array of column keys, e.g. ["name","state","cpuUsage"]
//   columnWidths: a JSON object of widths in pixels, e.g. {"name":180,"state":80}
// Widths are proportions: the table always fills the widget, and columns share its width in
// the saved ratio. Unknown keys are ignored and widths clamped when read.
//
//   const layout = Hearth.tableLayout(ctx, ALL_KEYS);
//   const shown = layout.arrange(columns);  // columns: [{ key, width }], width a default in px
//   const table = h("table", h("thead", h("tr", shown.map((c) => h("th", { data: { col: c.key } }, …)))), …);
//   layout.attach(table, shown);            // widths, and the handles when they're allowed
//   layout.settingsButton(shown);            // optional: arrange by keyboard (columns need a label)
"use strict";

Hearth.tableLayout = (() => {
  const MIN = 40;
  const MAX = 4000;
  const FALLBACK = 60;
  // The keyboard steps and the widest a column gets by them (dragging goes further).
  const STEP = 20;
  const KEY_MAX = 600;

  function parseOrder(value, allowed) {
    try {
      const list = JSON.parse(value || "[]");
      if (!Array.isArray(list)) return [];
      return list.filter((k, i) => typeof k === "string" && allowed.has(k) && list.indexOf(k) === i);
    } catch { return []; }
  }

  function parseWidths(value, allowed) {
    try {
      const map = JSON.parse(value || "{}");
      if (!map || typeof map !== "object" || Array.isArray(map)) return {};
      return Object.fromEntries(Object.entries(map)
        .filter(([k, w]) => allowed.has(k) && typeof w === "number" && Number.isFinite(w) && w > 0)
        .map(([k, w]) => [k, Math.min(MAX, Math.max(MIN, Math.round(w)))]));
    } catch { return {}; }
  }

  return (ctx, allKeys) => {
    const allowed = new Set(allKeys);
    const order = parseOrder(ctx.options.columnOrder, allowed);
    const widths = parseWidths(ctx.options.columnWidths, allowed);
    // Arranging changes the board, so not while it's being edited (items are dragged then),
    // and not in the settings preview, which has no item to save to.
    const live = !ctx.editing && !!ctx.item.id && typeof ctx.saveOptions === "function";

    /** The visible columns in the saved order; columns not in it keep their place after. */
    function arrange(columns) {
      const byKey = new Map(columns.map((c) => [c.key, c]));
      const keys = [...order.filter((k) => byKey.has(k)), ...columns.map((c) => c.key).filter((k) => !order.includes(k))];
      return keys.map((k) => byKey.get(k));
    }

    /** The whole order after the visible columns became `visible`: hidden columns keep their
     *  slots, so showing one again puts it back where it was. */
    function mergedOrder(visible) {
      const full = [...order, ...allKeys.filter((k) => !order.includes(k))];
      const shown = new Set(visible);
      const queue = [...visible];
      return full.map((k) => (shown.has(k) ? queue.shift() ?? k : k));
    }

    function save(changes) {
      ctx.saveOptions(changes);
    }

    function attach(table, columns) {
      const ths = [...table.querySelectorAll("thead th[data-col]")];
      const base = (c) => widths[c.key] ?? c.width ?? FALLBACK;
      const applyWidths = (px) => {
        const total = columns.reduce((s, c) => s + px(c), 0) || 1;
        for (const th of ths) {
          const c = columns.find((x) => x.key === th.dataset.col);
          // Plain percentages: browsers ignore calc() widths on table cells. Columns outside the
          // layout (a row's checkbox, …) keep their own width and these share the rest.
          if (c) th.style.width = `${((px(c) / total) * 100).toFixed(3)}%`;
        }
        table.classList.add("tl-fixed");
      };
      if (columns.some((c) => widths[c.key] !== undefined)) applyWidths(base);
      if (!live) return;
      table.classList.add("tl-live");

      // --- moving a column -----------------------------------------------------------------
      let dragged = null;
      for (const th of ths) {
        th.draggable = true;
        th.title = th.title || "Drag to move this column";
        th.addEventListener("dragstart", (e) => {
          if (e.target.closest(".tl-handle, .tl-settings")) { e.preventDefault(); return; }
          dragged = th.dataset.col;
          e.dataTransfer.effectAllowed = "move";
          e.dataTransfer.setData("text/plain", dragged);
          th.classList.add("tl-dragging");
        });
        th.addEventListener("dragend", () => {
          dragged = null;
          ths.forEach((x) => x.classList.remove("tl-dragging", "tl-over"));
        });
        th.addEventListener("dragover", (e) => {
          if (!dragged || dragged === th.dataset.col) return;
          e.preventDefault();
          e.dataTransfer.dropEffect = "move";
          th.classList.add("tl-over");
        });
        th.addEventListener("dragleave", () => th.classList.remove("tl-over"));
        th.addEventListener("drop", (e) => {
          e.preventDefault();
          const from = dragged;
          const to = th.dataset.col;
          if (!from || from === to) return;
          const keys = columns.map((c) => c.key);
          keys.splice(keys.indexOf(from), 1);
          keys.splice(columns.findIndex((c) => c.key === to), 0, from);
          save({ columnOrder: JSON.stringify(mergedOrder(keys)) });
        });
      }

      // --- resizing: the edge between a column and the next one moves --------------------
      ths.slice(0, -1).forEach((th, i) => {
        const next = ths[i + 1];
        const handle = Hearth.h("span.tl-handle", { title: "Drag to resize, double-click to reset", "aria-hidden": "true" });
        th.append(handle);
        handle.addEventListener("pointerdown", (e) => {
          e.preventDefault();
          e.stopPropagation();
          // Measure everything as drawn, so the first drag starts from what people see.
          const drawn = Object.fromEntries(ths.map((x) => [x.dataset.col, x.offsetWidth]));
          const scale = th.getBoundingClientRect().width / (th.offsetWidth || 1) || 1;
          const a = drawn[th.dataset.col], b = drawn[next.dataset.col];
          const startX = e.clientX;
          let moved = 0;
          try { handle.setPointerCapture(e.pointerId); } catch { /* moves still arrive over the handle */ }
          document.body.classList.add("tl-resizing");
          const px = () => Object.fromEntries(Object.entries(drawn).map(([k, w]) => [k, k === th.dataset.col ? a + moved : k === next.dataset.col ? b - moved : w]));
          const move = (ev) => {
            moved = Math.min(b - MIN, Math.max(MIN - a, (ev.clientX - startX) / scale));
            const now = px();
            applyWidths((c) => now[c.key] ?? base(c));
          };
          const end = () => {
            handle.removeEventListener("pointermove", move);
            handle.removeEventListener("pointerup", end);
            handle.removeEventListener("pointercancel", end);
            document.body.classList.remove("tl-resizing");
            if (!moved) return;
            const kept = { ...widths };
            for (const [k, w] of Object.entries(px())) kept[k] = Math.round(w);
            save({ columnWidths: JSON.stringify(kept) });
          };
          handle.addEventListener("pointermove", move);
          handle.addEventListener("pointerup", end);
          handle.addEventListener("pointercancel", end);
        });
        // Back to the column's natural width.
        handle.addEventListener("dblclick", (e) => {
          e.stopPropagation();
          if (widths[th.dataset.col] === undefined) return;
          const kept = { ...widths };
          delete kept[th.dataset.col];
          save({ columnWidths: Object.keys(kept).length ? JSON.stringify(kept) : "" });
        });
        // A click on the edge isn't a click on the header (which may sort).
        handle.addEventListener("click", (e) => e.stopPropagation());
      });
    }

    /** A button that opens the visible columns as a list to arrange with buttons, so people
     *  who can't drag (keyboard, screen reader, touch) can move and resize them too. `columns`
     *  are the visible ones in order, each with a `label`. Null when the layout can't change. */
    function settingsButton(columns) {
      if (!live) return null;
      return Hearth.h("button.icon-button.tiny.tl-settings", {
        type: "button",
        title: "Column settings",
        "aria-label": "Column settings",
        "aria-haspopup": "dialog",
        onclick: (e) => { e.stopPropagation(); openSettings(columns); },
      }, Hearth.icon("settings"));
    }

    function openSettings(columns) {
      const { h, icon } = Hearth;
      const keys = columns.map((c) => c.key);
      const label = Object.fromEntries(columns.map((c) => [c.key, c.label || c.key]));
      const kept = { ...widths };
      const px = Object.fromEntries(columns.map((c) => [c.key, widths[c.key] ?? c.width ?? FALLBACK]));
      const announce = h("p.sr", { "aria-live": "polite" });
      const list = h("ol.tl-columns");
      const say = (text) => { announce.textContent = text; };
      // aria-disabled, not disabled, so the focused button stays focused at either end.
      const control = (id, name, glyph, off, run) => h("button.icon-button.small", {
        type: "button", title: name, "aria-label": name, "aria-disabled": off ? "true" : "false",
        data: { control: id }, onclick: () => { if (!off) run(); },
      }, icon(glyph));
      function draw(focus) {
        list.replaceChildren(...keys.map((k, i) => {
          const name = label[k];
          return h("li",
            h("div.tl-column-name", h("b", name), h("small", `Position ${i + 1} of ${keys.length}`)),
            h("div.tl-column-controls",
              control(`${k}:earlier`, `Move ${name} earlier`, "chevron-up", i === 0, () => move(i, -1)),
              control(`${k}:later`, `Move ${name} later`, "chevron-down", i === keys.length - 1, () => move(i, 1)),
              control(`${k}:narrower`, `Make ${name} narrower`, "minus", px[k] <= MIN, () => resize(k, -1)),
              h("small.tl-width", `Width ${Math.round(px[k])}`),
              control(`${k}:wider`, `Make ${name} wider`, "plus", px[k] >= KEY_MAX, () => resize(k, 1))));
        }));
        if (focus) [...list.querySelectorAll("[data-control]")].find((b) => b.dataset.control === focus)?.focus();
      }
      function move(i, by) {
        const k = keys[i];
        keys.splice(i, 1);
        keys.splice(i + by, 0, k);
        save({ columnOrder: JSON.stringify(mergedOrder(keys)) });
        say(`${label[k]} moved to position ${i + by + 1} of ${keys.length}`);
        draw(`${k}:${by < 0 ? "earlier" : "later"}`);
      }
      function resize(k, by) {
        px[k] = by < 0 ? Math.max(MIN, px[k] - STEP) : Math.min(KEY_MAX, px[k] + STEP);
        kept[k] = Math.round(px[k]);
        save({ columnWidths: JSON.stringify(kept) });
        say(`${label[k]} width ${kept[k]}`);
        draw(`${k}:${by < 0 ? "narrower" : "wider"}`);
      }
      draw();
      Hearth.sheet({
        title: "Column settings",
        body: [
          h("p.tl-columns-hint", "Widths are shares of the table: a wider column makes the others narrower."),
          list,
          announce,
        ],
        actions: [{ label: "Done", primary: true }],
        // The widget has redrawn behind the sheet; give focus back to its new button.
        onClose: () => ctx.el && ctx.el.querySelector(".tl-settings")?.focus(),
      });
    }

    return { arrange, attach, settingsButton, order, widths, live };
  };
})();
