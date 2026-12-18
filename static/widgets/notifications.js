// The "notifications" widget: notification history from one or more services, newest first.
(() => {
  // --- optional sound (Homarr's notifications/notification-sound.ts) -----------------------
  // Widgets with sound on subscribe to their integrations. Each integration remembers what it
  // listed last, shared by every widget in the tab, so a new message chimes once. The first
  // load is silent, and nothing plays until someone clicks "Enable and test sound" in the tab
  // (browsers allow audio only after a click).

  // The most notification IDs remembered per integration. Beyond that, IDs are counted in
  // hashed buckets, so a long list still notices new ones (rarely missing one).
  const MAX_TRACKED = 5000;
  const subscriptions = new Map(); // integration id -> { count, history }
  let audio; // AudioContext, made on the first "Enable and test sound" click

  const bucket = (s) => {
    let hash = 2166136261;
    for (let i = 0; i < s.length; i++) hash = Math.imul(hash ^ s.charCodeAt(i), 16777619);
    return (hash >>> 0) % MAX_TRACKED;
  };
  const buckets = (id, revision) => (revision == null ? [bucket(id)] : [bucket(id), bucket(JSON.stringify([id, revision]))]);

  /** Remember the listed IDs (and revisions); the first that wasn't seen before is new. */
  function updateSeen(list, previous) {
    const seen = { ids: new Map(), overflow: null };
    const remaining = previous?.overflow?.slice();
    let firstNew;
    for (const { id, revision } of list) {
      if (previous && firstNew === undefined) {
        if (previous.ids.has(id)) {
          if (revision != null && previous.ids.get(id) !== revision) firstNew = id;
        } else {
          for (const b of buckets(id, revision)) {
            if (remaining?.[b]) remaining[b]--;
            else firstNew = id;
          }
        }
      }
      if (seen.ids.size < MAX_TRACKED) seen.ids.set(id, revision);
      else {
        seen.overflow ??= new Uint32Array(MAX_TRACKED);
        for (const b of buckets(id, revision)) seen.overflow[b]++;
      }
    }
    return { seen, firstNew };
  }

  function subscribe(ids) {
    for (const id of ids) {
      const s = subscriptions.get(id);
      if (s) s.count++;
      else subscriptions.set(id, { count: 1 });
    }
    return () => {
      for (const id of ids) {
        const s = subscriptions.get(id);
        if (s) s.count--;
      }
      // A widget unsubscribes and subscribes again each time it's drawn: forget an
      // integration only if nothing took it up again by then.
      queueMicrotask(() => {
        for (const id of ids) if (subscriptions.get(id)?.count === 0) subscriptions.delete(id);
        if (subscriptions.size || !audio) return;
        if (audio.state !== "closed") audio.close().catch(() => {});
        audio = undefined;
      });
    };
  }

  /** Compare each integration's list with what it listed last, and chime if anything is new. */
  function updateSound(results) {
    let play = false;
    for (const { integration, data, error } of results) {
      const s = subscriptions.get(integration.id);
      if (error || !data || !s?.count) continue;
      const previous = s.history;
      if (integration.kind === "gotify") {
        // Gotify numbers its messages in order; a lower top ID with newer messages means the
        // server started over.
        let highestId = 0, newestTime = 0;
        for (const n of data) {
          highestId = Math.max(highestId, Number(n.id) || 0);
          newestTime = Math.max(newestTime, n.time ? new Date(n.time).getTime() || 0 : 0);
        }
        if (previous?.kind === "gotify") {
          const restarted = highestId < previous.highestId && newestTime > previous.newestTime;
          if (highestId > previous.highestId || restarted) play = true;
        }
        s.history = { kind: "gotify", highestId, newestTime };
        continue;
      }
      const { seen, firstNew } = updateSeen(data, previous?.kind === "ids" ? previous.seen : undefined);
      if (firstNew !== undefined) play = true;
      s.history = { kind: "ids", seen };
    }
    if (play && audio?.state === "running") chime(audio);
  }

  async function enableSound() {
    if (typeof window.AudioContext === "undefined") return;
    if (!audio || audio.state === "closed") audio = new window.AudioContext();
    const context = audio;
    if (context.state === "suspended") await context.resume();
    if (context === audio && context.state === "running") chime(context);
  }

  function chime(context) {
    const start = context.currentTime;
    for (const [frequency, delay, length] of [[660, 0, 0.24], [990, 0.08, 0.3]]) {
      const oscillator = context.createOscillator();
      const gain = context.createGain();
      const at = start + delay;
      oscillator.type = "sine";
      oscillator.frequency.setValueAtTime(frequency, at);
      gain.gain.setValueAtTime(0.001, at);
      gain.gain.linearRampToValueAtTime(0.12, at + 0.01);
      gain.gain.exponentialRampToValueAtTime(0.001, at + length);
      oscillator.connect(gain);
      gain.connect(context.destination);
      oscillator.start(at);
      oscillator.stop(at + length);
    }
  }

  // Each loaded result is compared once, however often the widget is drawn.
  const compared = new WeakSet();
  // The volume icon (not among Hearth's icons).
  const volumeIcon = () => Hearth.h("span.i", { "aria-hidden": "true", html: '<svg viewBox="0 0 24 24"><path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z"/><path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11"/></svg>' });

  Hearth.widget("notifications", {
    render(ctx) {
      const { h, icon, toast, markdown, ago } = Hearth;
      const { pending, errors, note, needsIntegrations, iconImg } = Hearth.W;
      const o = ctx.options;
      const sound = !!o.playSound;
      // A hidden tab keeps checking while sound is on, as Homarr's refetchIntervalInBackground.
      ctx.pollInBackground?.(sound);
      if (sound && ctx.item.id) {
        ctx.onCleanup(subscribe([...new Set(ctx.item.integrationIds || [])].sort()));
        if (Array.isArray(ctx.data) && !ctx.error && !compared.has(ctx.data)) {
          compared.add(ctx.data);
          updateSound(ctx.data);
        }
      }
      if (needsIntegrations(ctx) || pending(ctx)) return;
      Hearth.W.sized(ctx);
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
      // Shown while the option is on: a click allows this tab to play the chime, and plays it.
      const soundButton = sound
        ? h("button.icon-button.tiny.nt-sound.no-drag", {
          type: "button", title: "Enable and test sound", "aria-label": "Enable and test sound",
          onclick: () => enableSound().catch((e) => { console.error(e); toast("Couldn't play the sound. Check that this browser tab may play audio."); }),
        }, volumeIcon())
        : null;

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
      Hearth.W.put(ctx.el, h("div.notifications", h("div.nt-toolbar", bulkButton, refreshButton, soundButton), rows.length ? h("ul.nt-list", rows) : note("No notifications to display.")), errors(results));
    },
  });
})();
