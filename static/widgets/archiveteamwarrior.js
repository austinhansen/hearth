// The "archiveTeamWarrior" widget: project, status, counters, bandwidth and jobs.
Hearth.widget("archiveTeamWarrior", {
  render(ctx) {
    const { h, speed, bytes, iconImg } = Hearth;
    const { pending, needsIntegrations, note } = Hearth.W;
    if (needsIntegrations(ctx) || pending(ctx)) return;
    const r = (ctx.data || [])[0];
    if (!r) return Hearth.W.put(ctx.el, note("No Warrior chosen."));
    if (r.error) return Hearth.W.put(ctx.el, note(r.error, "error"));
    const s = r.data;
    const o = ctx.options;
    const key = (st) => {
      switch ((st || "").trim().toLowerCase()) {
        case "running": return "running";
        case "done": case "completed": return "completed";
        case "failed": return "failed";
        case "canceled": case "cancelled": return "canceled";
        case "stopped": return "stopped";
        case "idle": return "idle";
        default: return "unknown";
      }
    };
    const LABEL = { running: "Running", completed: "Completed", failed: "Failed", canceled: "Canceled", stopped: "Stopped", idle: "Idle", unknown: "Unknown" };
    const badge = (st) => h("span.atw-badge.s-" + key(st), LABEL[key(st)]);
    // Homarr's compact layout rules, by grid size instead of pixels.
    const { w, h: rows } = ctx.item;
    const large = w >= 3 && rows >= 3;
    const layout = {
      secondary: large || (w >= 2 && rows >= 1),
      bandwidth: large || rows >= 2,
      broadcast: large || rows >= 2,
    };
    const project = (s.project && s.project.title) || s.selectedProject || "No project selected";
    const def = (ctx.integrationDefs || {}).archiveTeamWarrior || {};
    const metric = (label, value) => h("div.atw-metric", h("b", { title: String(value) }, value), h("small", { title: label }, label));
    const counts = [
      metric("Running", s.counts.running),
      layout.secondary ? metric("Done", s.counts.completed) : null,
      metric("Failed", s.counts.failed),
      layout.secondary ? metric("Canceled", s.counts.canceled) : null,
    ];
    const items = large ? h("ul.atw-items", s.items.length ? s.items.map((i) => h("li.atw-item",
      h("div.atw-item-text",
        h("b", { title: i.name }, i.name),
        h("small", i.project || project),
        i.startTime !== undefined ? h("small", `Started ${new Date(i.startTime * 1000).toLocaleString()}`) : null),
      badge(i.status))) : h("li.widget-note", "No active or recent jobs in this snapshot.")) : null;
    Hearth.W.put(ctx.el, h("div.atw",
      h("div.atw-head", iconImg(def.icon, "ArchiveTeam Warrior", "tiny"), h("span.atw-project", { title: project }, project), badge(s.status)),
      (large || o.showBroadcastMessage) && s.broadcastMessage && layout.broadcast ? h("p.atw-broadcast", s.broadcastMessage) : null,
      h("div.atw-metrics", counts),
      s.bandwidth && layout.bandwidth ? h("div.atw-metrics.two",
        metric("Download", speed(Math.round(s.bandwidth.receiving || 0))),
        metric("Upload", speed(Math.round(s.bandwidth.sending || 0)))) : null,
      large ? h("div.atw-meta",
        h("small", `Runner: ${LABEL[key(s.runnerStatus || s.status)]}`),
        s.project && s.project.id ? h("small", `Project: ${s.project.id}`) : null,
        s.bandwidth && s.bandwidth.received !== undefined ? h("small", `Session received: ${bytes(Math.round(s.bandwidth.received))}`) : null,
        s.bandwidth && s.bandwidth.sent !== undefined ? h("small", `Session sent: ${bytes(Math.round(s.bandwidth.sent))}`) : null,
        h("small", `Updated ${new Date(s.updatedAt).toLocaleTimeString()}`)) : null,
      items));
  },
});
