// The "smartHome-entityState" widget: one entity's state, optionally toggled by a click.
Hearth.widget("smartHome-entityState", {
  render(ctx) {
    const { h, toast } = Hearth;
    const { pending, needsIntegrations, note, sized } = Hearth.W;
    const S = Hearth.SmartHome;
    sized(ctx);
    if (needsIntegrations(ctx)) return;
    const o = ctx.options;
    const browse = S.browseButton(ctx, { label: "Entities", hint: "Click an entity to copy its ID, then paste it into Entity ID in this item's settings." });
    if (!o.entityId) return Hearth.W.put(ctx.el, h("div.sh-empty", note("Select an entity in the widget settings."), browse));
    if (pending(ctx)) return;
    const r = (ctx.data.results || [])[0];
    if (!r) return Hearth.W.put(ctx.el, h("div.skeleton"));
    if (r.error) return Hearth.W.put(ctx.el, h("div.sh-empty", note("Unable to load entity: " + r.error, "error"), browse));
    const e = (r.data.entities || []).find((x) => x.id === o.entityId);
    if (!e) return Hearth.W.put(ctx.el, h("div.sh-empty", note(`Entity ${o.entityId} was not found.`, "error"), browse));
    const labels = { on: "On", off: "Off", unavailable: "Unavailable", unknown: "Unknown" };
    const state = e.state ? labels[e.state] || e.state : "—";
    const unit = o.entityUnit || e.unit || "";
    const value = unit ? `${state} ${unit}` : state;
    const name = o.displayName || e.name || o.entityId;
    const actionable = o.clickable && r.integration.interact && !ctx.editing && !e.id.startsWith("lock.");
    let busy = false;
    const click = async () => {
      if (!actionable || busy) return;
      busy = true;
      btn.disabled = true;
      try { await ctx.action({ integrationId: r.integration.id }); } catch (x) { toast("Unable to update entity: " + x.message); btn.disabled = false; busy = false; }
    };
    const btn = h("button.sh-entity.no-drag.tone-" + S.tone(e) + (actionable ? ".actionable" : ""), {
      type: "button", disabled: !actionable, onclick: click, "aria-label": `${name}: ${value}`,
      data: { entityState: e.state, entityId: e.id },
    }, h("b.sh-entity-name", name), h("span.sh-entity-state", value));
    Hearth.W.put(ctx.el, h("div.sh-entity-wrap", btn, browse));
  },
});
