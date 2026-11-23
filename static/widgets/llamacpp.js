// The "llamacpp" widget: generation speed in a ring filled by context usage, health, model
// and the server's counters. Ported from Homarr's llama-cpp widget.
{
  // The in-flight request per widget item, so the speed since it started can be derived
  // between polls: /slots reports its task id and the tokens it has generated so far.
  const requests = new Map();

  function perRequestSpeed(itemId, m) {
    const taskId = m.taskId ?? null, decoded = m.requestDecodedTokens ?? null;
    if (taskId === null || decoded === null) { requests.delete(itemId); return null; }
    const now = Date.now();
    const cur = requests.get(itemId);
    if (!cur || cur.taskId !== taskId) { requests.set(itemId, { taskId, baseTokens: decoded, baseTimeMs: now }); return null; }
    const secs = (now - cur.baseTimeMs) / 1000, delta = decoded - cur.baseTokens;
    if (secs <= 0 || delta < 0) return null;
    const speed = delta / secs;
    return Number.isFinite(speed) && speed > 0 ? speed : null;
  }

  const contextColor = (pct) => (pct > 90 ? "#ff7d8c" : pct > 75 ? "#ffd166" : "var(--accent)");
  const fmt = (n, digits = 0) => (n === null || n === undefined ? "—" : Number(n).toLocaleString(undefined, { maximumFractionDigits: digits, minimumFractionDigits: digits }));
  const tps = (n) => (n !== null && n !== undefined && n > 0 ? `${fmt(n, 1)} t/s` : "—");

  Hearth.widget("llamacpp", {
    render(ctx) {
      const { h, icon, bytes } = Hearth;
      const { pending, note, needsIntegrations, iconImg } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      const r = (ctx.data || [])[0];
      if (!r) return;
      if (r.error) {
        Hearth.W.put(ctx.el, h("div.llama-down", h("i.llama-dot.down"), h("span", "llama-server isn't reachable."), h("small", r.error)));
        return;
      }
      const o = ctx.options;
      const s = r.data, m = s.metrics, model = s.model, cu = s.contextUsage, slots = s.slots;
      const healthy = s.health === "ok";
      const busy = m.requestsProcessing !== null && m.requestsProcessing > 0;
      const reqSpeed = perRequestSpeed(ctx.item.id, m);
      let speed, tip;
      if (busy && reqSpeed !== null) { speed = reqSpeed; tip = "Average speed since this request started"; }
      else if (busy && (m.generationSpeedTps ?? 0) > 0) { speed = m.generationSpeedTps; tip = "Current generation speed"; }
      else { speed = m.avgGenerationSpeedTps; tip = "Average generation speed since startup"; }

      const pct = o.showContextUsage && cu ? cu.percent : null;
      const size = Math.min(ctx.item.w, ctx.item.h) >= 2 ? 104 : 72;
      const rr = 15.9155, d = pct ?? 0;
      const ring = h("div.llama-ring", { title: tip, style: { width: size + "px", height: size + "px" } },
        h("span", { html: `<svg viewBox="0 0 36 36"><circle cx="18" cy="18" r="${rr}" fill="none" stroke="rgb(255 255 255 / 0.12)" stroke-width="3"/>` +
          (pct !== null ? `<circle cx="18" cy="18" r="${rr}" fill="none" stroke="${contextColor(pct)}" stroke-width="3" stroke-linecap="round" stroke-dasharray="${d} ${100 - d}" transform="rotate(-90 18 18)"/>` : "") + "</svg>" }),
        h("div.llama-speed", h("b", speed !== null && speed > 0 ? fmt(speed, 1) : "—"), h("small", "t/s")));

      const busyLabel = m.requestsProcessing !== null ? (busy ? `${m.requestsProcessing} request${m.requestsProcessing === 1 ? "" : "s"} running` : "Idle") : null;
      const head = h("div.llama-head",
        h("i.llama-dot." + (healthy ? "up" : "down"), { title: healthy ? "Healthy" : `Unhealthy (${s.health})` }),
        iconImg(ctx.integrationDefs.llamacpp?.icon, "llama.cpp", "tiny"),
        h("b", "llama.cpp"),
        o.showRequests && busyLabel ? h("small.llama-busy" + (busy ? ".on" : ""), busyLabel) : null);

      const modelLine = o.showModelInfo && model
        ? h("div.llama-model", { title: model.id }, icon("cpu"), h("span", model.name), model.quantization ? h("small", model.quantization) : null)
        : null;

      const rows = [];
      const row = (label, value) => rows.push(h("div.llama-row", h("span", label), h("b", value)));
      if (o.showSpeedStats) {
        row("Prompt speed", tps(m.promptSpeedTps));
        row("Avg prompt", tps(m.avgPromptSpeedTps));
        if (m.avgGenerationSpeedTps !== null) row("Avg generation", tps(m.avgGenerationSpeedTps));
      }
      if (o.showContextUsage && cu) row("Context / KV usage", `${fmt(cu.usedTokens)} / ${fmt(cu.contextSize)} (${cu.percent}%)`);
      if (o.showRequests && m.requestsProcessing !== null) row("Requests", fmt(m.requestsProcessing));
      if (o.showRequests && m.requestsDeferred !== null) row("Deferred", fmt(m.requestsDeferred));
      if (o.showRequests && slots) row("Slots", `${slots.processing}/${slots.total} busy`);
      if (o.showSpeculative && slots && slots.speculative) row("Speculative decoding", "On");
      if (o.showModelInfo && model) {
        if (model.contextSize !== null) row("Context", fmt(model.contextSize));
        if (model.fileSizeBytes !== null) row("File size", bytes(model.fileSizeBytes));
        if (model.parameterCount !== null) row("Parameters", `${fmt(model.parameterCount / 1e9, 2)}B`);
      }
      if (o.showTokenStats) {
        if (m.tokensProcessed !== null) row("Tokens processed", fmt(m.tokensProcessed));
        if (m.tokensGenerated !== null) row("Tokens generated", fmt(m.tokensGenerated));
      }
      if (o.showSpeculative && (m.specDrafts !== null || m.specDraftTokens !== null || m.specAcceptedTokens !== null)) {
        if (m.specDrafts !== null) row("Spec. drafts", fmt(m.specDrafts));
        if (m.specDraftTokens !== null) row("Spec. draft tokens", fmt(m.specDraftTokens));
        if (m.specAcceptedTokens !== null) row("Spec. accepted tokens", fmt(m.specAcceptedTokens));
      }
      if (o.showCacheHitRate && m.promptCacheHitRate !== null) row("Prompt cache hit rate", `${m.promptCacheHitRate}%`);

      // One cell: the ring and the essentials. Larger: the details beside or below.
      const small = ctx.item.w <= 1 && ctx.item.h <= 1;
      Hearth.W.put(ctx.el, h("div.llamacpp" + (small ? ".small" : ""),
        small ? null : head,
        h("div.llama-main", ring, small ? null : h("div.llama-rows", rows)),
        small ? h("div.llama-foot", h("i.llama-dot." + (healthy ? "up" : "down")), modelLine || (busyLabel ? h("small", busyLabel) : null)) : modelLine));
    },
  });
}
