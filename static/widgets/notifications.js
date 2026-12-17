// The "notifications" widget: notification history from one or more services, newest first.
Hearth.widget("notifications", {
  render(ctx) {
    const { h, icon, toast, markdown, ago } = Hearth;
    const { pending, errors, note, needsIntegrations, iconImg } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    Hearth.W.sized(ctx);
    const o = ctx.options;
    const results = ctx.data || [];
    const items = results
      .flatMap((r) => (r.data || []).map((n) => ({ ...n, integration: r.integration })))
      .sort((a, b) => new Date(b.time || 0) - new Date(a.time || 0));

    // Home Assistant sends Markdown; other services send plain text unless chosen otherwise.
    // HTML is shown through the same safe Markdown subset, never as raw markup.
    const format = (n) => (o.messageFormat === "auto" ? (n.integration.kind === "homeAssistant" ? "markdown" : "plain") : o.messageFormat);
    const body = (n) => (format(n) === "plain"
      ? h("p.nt-body", { title: n.body }, n.body)
      : h("div.nt-body.prose", { html: markdown(n.body) }));

    const remove = async (n, button) => {
      button.disabled = true;
      try {
        await ctx.action({ integrationId: n.integration.id, notificationId: n.id });
        ctx.refresh();
      } catch (e) {
        button.disabled = false;
        toast("Couldn't delete the notification. " + e.message);
      }
    };
    const safeHref = (href) => (href && /^https?:\/\//i.test(href) ? href : null);
    // Ask every source again now, instead of waiting for the next poll.
    const refreshNow = async (button) => {
      button.disabled = true;
      try {
        await ctx.action({ refresh: true });
        ctx.refresh();
      } catch (e) {
        button.disabled = false;
        toast("Couldn't refresh the notifications. " + e.message);
      }
    };
    const refreshButton = h("button.icon-button.tiny.nt-refresh.no-drag", { type: "button", title: "Refresh", "aria-label": "Refresh", onclick: (e) => refreshNow(e.currentTarget) }, icon("refresh"));

    const canDelete = (n) => n.integration.interact && (n.integration.kind === "gotify" || n.integration.kind === "homeAssistant");
    // Delete everything listed at once (Homarr's deleteNotifications), at most a thousand.
    // Home Assistant notifications need their revision, so a changed one is left alone.
    const MAX_BULK = 1000;
    const eligible = items.filter((n) => canDelete(n) && (n.integration.kind !== "homeAssistant" || n.revision));
    const deletable = eligible.slice(0, MAX_BULK);
    const deleteAll = async () => {
      const groups = new Map();
      for (const n of deletable) {
        if (!groups.has(n.integration.id)) groups.set(n.integration.id, []);
        groups.get(n.integration.id).push(n.revision ? { id: n.id, revision: n.revision } : { id: n.id });
      }
      // The single delete and refresh buttons wait until the bulk deletion is done.
      const others = [...ctx.el.querySelectorAll(".nt-actions button, .nt-refresh")];
      others.forEach((b) => { b.disabled = true; });
      try {
        const r = await ctx.action({ deleteAll: [...groups].map(([integrationId, notifications]) => ({ integrationId, notifications })) });
        if (r.unconfirmed) toast("Couldn't confirm all deletions. The service may still delete messages. Wait until it finishes and check the service before trying again.");
        else if (r.busy) toast("Couldn't confirm all deletions. A previous deletion may still be running. Wait up to 90 seconds, then refresh the list.");
        else if (r.hasFailures) toast("Couldn't confirm all deletions. Some notifications changed or couldn't be deleted. Refresh and review the list before trying again.");
      } catch (e) {
        toast("Couldn't delete the notifications. " + e.message);
      } finally {
        others.forEach((b) => { b.disabled = false; });
      }
    };
    let bulkButton = null;
    if (deletable.length) {
      const count = deletable.length;
      const sources = [...new Set(deletable.map((n) => n.integration.name))].join(", ");
      const withHomeAssistant = deletable.some((n) => n.integration.kind === "homeAssistant");
      const confirmLabel = `Click again to delete ${count} ${count === 1 ? "notification" : "notifications"} across ${sources}`
        + (withHomeAssistant ? ". Home Assistant may dismiss a newer message with the same ID." : "");
      const label = eligible.length > MAX_BULK ? `Delete first ${MAX_BULK}` : "Delete all";
      bulkButton = Hearth.confirmButton(label, confirmLabel, deleteAll, "button small danger nt-bulk no-drag");
      bulkButton.title = confirmLabel;
    }

    const rows = items.map((n) => {
      const d = ctx.integrationDefs[n.integration.kind] || {};
      const href = safeHref(n.href);
      const label = n.integration.kind === "homeAssistant" ? "Dismiss notification in Home Assistant" : "Delete notification from Gotify";
      return h("li.nt-item",
        o.hideLogos ? null : iconImg(d.icon, n.integration.name, "small"),
        h("div.nt-text",
          n.title ? h("b.nt-title", { title: n.title }, n.title) : null,
          body(n),
          h("small.nt-meta", n.time ? ago(n.time) : null, results.length > 1 ? h("span", n.integration.name) : null)),
        h("div.nt-actions.no-drag",
          href ? h("a.icon-button.tiny", { href, target: "_blank", rel: "noopener noreferrer", title: "Open notification service", "aria-label": "Open notification service" }, icon("external")) : null,
          canDelete(n) ? h("button.icon-button.tiny", { type: "button", title: label, "aria-label": label, onclick: (e) => remove(n, e.currentTarget) }, icon("trash")) : null));
    });
    Hearth.W.put(ctx.el, h("div.notifications", h("div.nt-toolbar", bulkButton, refreshButton), rows.length ? h("ul.nt-list", rows) : note("No notifications to display.")), errors(results));
  },
});
