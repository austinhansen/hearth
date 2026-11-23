// The "anchorNote" widget: a note from Anchor (stored as a Quill delta), editable in place.
Hearth.widget("anchorNote", {
  render(ctx) {
    const { h, icon, toast, ago } = Hearth;
    const { pending, needsIntegrations, note: noteEl } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const o = ctx.options;
    const d = ctx.data || {};

    // No note chosen: list the notes and their ids for the settings.
    if (d.notes) {
      const r = d.notes[0];
      if (!r || r.error) return Hearth.W.put(ctx.el, noteEl(r ? r.error : "No Anchor integration chosen.", "error"));
      const list = r.data || [];
      Hearth.W.put(ctx.el, h("div.anchor-pick",
        noteEl(ctx.canModify ? "Choose a note: copy its id into this widget's settings." : "Select a note to display."),
        list.length ? h("ul.anchor-list", list.map((n) => h("li",
          h("b", n.title || "Untitled"), n.isPinned ? h("small.anchor-tag", "Pinned") : null,
          ctx.canModify ? h("button.button.small.no-drag", { type: "button", title: "Copy the id", onclick: async () => {
            try { await navigator.clipboard.writeText(n.id); toast("Note id copied."); } catch { toast(n.id); }
          } }, icon("copy"), h("code", n.id)) : null))) : noteEl("No notes found.")));
      return;
    }

    const r = (d.note || [])[0];
    if (!r) return Hearth.W.put(ctx.el, noteEl("No Anchor integration chosen."));
    if (r.error) return Hearth.W.put(ctx.el, noteEl(r.error, "error"));
    const note = r.data;

    // --- Quill delta to safe DOM --------------------------------------------------------------
    let ops = [{ insert: "\n" }];
    let plainFallback = false;
    try {
      const parsed = JSON.parse(note.content || "");
      if (parsed && Array.isArray(parsed.ops)) ops = parsed.ops; else plainFallback = true;
    } catch { plainFallback = !!note.content; }
    if (plainFallback) ops = [{ insert: note.content.endsWith("\n") ? note.content : note.content + "\n" }];
    const plainText = ops.map((op) => (typeof op.insert === "string" ? op.insert : "")).join("");
    const hasFormatting = ops.some((op) => op.attributes && Object.keys(op.attributes).length);

    function renderDelta() {
      const out = h("div.anchor-doc");
      let line = [];
      let list = null;
      const span = (text, a = {}) => {
        let el = document.createTextNode(text);
        const wrap = (tag) => { const w = document.createElement(tag); w.append(el); el = w; };
        if (a.code) wrap("code");
        if (a.bold) wrap("strong");
        if (a.italic) wrap("em");
        if (a.underline) wrap("u");
        if (a.strike) wrap("s");
        if (typeof a.link === "string" && /^(https?:|mailto:)/i.test(a.link)) {
          el = h("a", { href: a.link, target: "_blank", rel: "noopener" }, el);
        }
        return el;
      };
      const endLine = (a = {}) => {
        const kids = line.length ? line : [document.createElement("br")];
        line = [];
        let block;
        if (a.list) {
          const tag = a.list === "ordered" ? "ol" : "ul";
          if (!list || list.dataset.kind !== a.list) {
            list = h(tag + (a.list === "checked" || a.list === "unchecked" ? ".checklist" : ""), { data: { kind: a.list } });
            out.append(list);
          }
          const li = h("li", kids);
          if (a.list === "checked" || a.list === "unchecked") li.prepend(h("input", { type: "checkbox", checked: a.list === "checked", disabled: true }), " ");
          if (a.indent) li.style.marginLeft = `${a.indent * 1.2}em`;
          list.append(li);
          return;
        }
        list = null;
        if (a.header) block = h("h" + Math.min(6, Number(a.header) + 2), kids);
        else if (a.blockquote) block = h("blockquote", kids);
        else if (a["code-block"]) block = h("pre", h("code", kids));
        else block = h("p", kids);
        if (a.align) block.style.textAlign = a.align;
        if (a.indent) block.style.marginLeft = `${a.indent * 1.2}em`;
        out.append(block);
      };
      for (const op of ops) {
        if (typeof op.insert !== "string") continue;
        const parts = op.insert.split("\n");
        parts.forEach((part, i) => {
          if (part) line.push(span(part, op.attributes || {}));
          if (i < parts.length - 1) endLine(op.attributes || {});
        });
      }
      if (line.length) endLine();
      return out;
    }

    const canEdit = (note.permission === "owner" || note.permission === "editor") && r.integration.interact;
    const { w, h: rows } = ctx.item;
    const large = w >= 3 && rows >= 3;

    const head = h("div.anchor-head",
      h("div.anchor-titles",
        o.showTitle || large ? h("b.anchor-title", note.title || "Untitled") : null,
        o.showUpdatedAt || large ? h("small", `Updated ${ago(note.updatedAt)}`) : null,
        note.permission === "viewer" ? h("small", "You have viewer access to this note. Editing is off.") : null,
        large ? h("div.anchor-tags",
          h("span.anchor-tag", { owner: "Owner", editor: "Editor", viewer: "Viewer" }[note.permission]),
          note.isPinned ? h("span.anchor-tag", "Pinned") : null,
          note.isArchived ? h("span.anchor-tag", "Archived") : null,
          h("small", `Created ${new Date(note.createdAt).toLocaleDateString()}`)) : null),
      canEdit && !ctx.editing ? h("button.icon-button.small.no-drag", { type: "button", title: "Edit", onclick: () => edit() }, icon("edit")) : null);

    const body = plainText.trim() ? renderDelta() : noteEl("This note has no content.");
    Hearth.W.put(ctx.el, h("div.anchor-note" + (large ? ".large" : ""), head, h("div.anchor-body", body)));

    function edit() {
      const title = h("input.anchor-title-input", { value: note.title, "aria-label": "Title" });
      const area = h("textarea.anchor-editor", { spellcheck: true }, plainText.replace(/\n$/, ""));
      const save = h("button.button.small.primary", { type: "button" }, "Save");
      save.addEventListener("click", async () => {
        const newTitle = title.value.trim() || note.title || "Untitled";
        const changedText = area.value !== plainText.replace(/\n$/, "");
        if (newTitle === note.title && !changedText) return Hearth.widgets.anchorNote.render(ctx);
        save.disabled = true;
        try {
          const payload = { integrationId: r.integration.id, title: newTitle };
          if (changedText) payload.content = area.value;
          await ctx.action(payload);
        } catch (e) {
          toast(e.message || "Couldn't save this note. Try again.");
          save.disabled = false;
        }
      });
      const cancel = h("button.button.small", { type: "button", onclick: () => Hearth.widgets.anchorNote.render(ctx) }, "Cancel");
      Hearth.W.put(ctx.el, h("div.anchor-note.editing.no-drag", title,
        area,
        hasFormatting ? h("small.anchor-warn", "Editing the text saves it without formatting.") : null,
        h("div.inline", cancel, save)));
      area.focus();
    }
  },
});
