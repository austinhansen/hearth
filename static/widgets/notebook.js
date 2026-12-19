// The "notebook" widget: Markdown notes, edited in place by people who may change the board.
Hearth.widget("notebook", {
  render(ctx) {
    const { h, api, toast, markdown, toggleCheck, icon } = Hearth;
    const o = ctx.options;
    let text = o.content || "";
    const view = h("div.notebook-view.prose", { html: markdown(text) || '<p class="widget-note">Empty. ' + (ctx.canModify ? "Choose Edit to write something." : "") + "</p>" });
    const save = async (content, checkboxOnly) => {
      await api("POST", `/api/items/${ctx.item.id}/action`, { content, checkboxOnly });
      ctx.item.options.content = content;
    };
    const paint = () => { view.innerHTML = markdown(text) || ""; };
    view.addEventListener("change", async (e) => {
      const cb = e.target.closest("input[data-check]");
      if (!cb) return;
      if (!ctx.canModify && !o.allowReadOnlyCheck) { cb.checked = !cb.checked; return; }
      // Send which checkbox changed on the text this tab shows, so the server can keep ticks
      // made in another tab since (Homarr's reapplyNotebookTaskChecked).
      const previous = text;
      const task = { index: Number(cb.dataset.check), checked: cb.checked };
      text = toggleCheck(previous, task.index, task.checked);
      try {
        const res = await api("POST", `/api/items/${ctx.item.id}/action`, { content: text, checkboxOnly: true, previous, task });
        if (typeof res?.content === "string" && res.content !== text) { text = res.content; paint(); }
        ctx.item.options.content = text;
      } catch (x) { text = previous; cb.checked = !cb.checked; toast(x.message); }
    });
    const parts = [view];
    if (ctx.canModify && !ctx.editing) {
      const edit = h("button.icon-button.small.notebook-edit", { type: "button", title: "Edit the text" }, icon("edit"));
      edit.addEventListener("click", () => {
        const area = h("textarea.notebook-editor", { value: text, spellcheck: true });
        const tools = o.showToolbar ? h("div.notebook-toolbar",
          ...[["**", "**", "Bold"], ["*", "*", "Italic"], ["- [ ] ", "", "Checkbox"], ["- ", "", "List"], ["## ", "", "Heading"], ["[", "](https://)", "Link"]]
            .map(([pre, post, label]) => h("button.ghost", { type: "button", onclick: () => {
              const { selectionStart: s, selectionEnd: e } = area;
              area.setRangeText(pre + area.value.slice(s, e) + post, s, e, "end");
              area.focus();
            } }, label))) : null;
        const done = h("button.button.small.primary", { type: "button", onclick: async () => {
          try { await save(area.value, false); text = area.value; ctx.options.content = text; ctx.refresh(); Hearth.widgets.notebook.render(ctx); }
          catch (x) { toast(x.message); }
        } }, "Save");
        const cancel = h("button.button.small", { type: "button", onclick: () => Hearth.widgets.notebook.render(ctx) }, "Cancel");
        Hearth.W.put(ctx.el, h("div.notebook-editing.no-drag", tools, area, h("div.inline", cancel, done)));
        area.focus();
      });
      parts.push(edit);
    }
    Hearth.W.put(ctx.el, h("div.notebook", parts));
  },
});
