// The "smartHome-executeAutomation" widget: run an automation with one click.
Hearth.widget("smartHome-executeAutomation", {
  render(ctx) {
    const { h, icon } = Hearth;
    const { needsIntegrations, pending, note, sized } = Hearth.W;
    const S = Hearth.SmartHome;
    sized(ctx);
    if (needsIntegrations(ctx)) return;
    const o = ctx.options;
    const browse = S.browseButton(ctx, {
      label: "Automations", filter: (e) => e.domain === "automation",
      hint: "Click an automation to copy its ID, then paste it into Automation ID in this item's settings.",
    });
    if (!o.automationId) return Hearth.W.put(ctx.el, h("div.sh-empty", note("Choose an automation in the widget settings."), browse));
    if (pending(ctx)) return;
    const integration = (ctx.data.integrations || [])[0];
    const canInteract = !!(integration && integration.interact) && !ctx.editing;
    const name = o.displayName || o.automationId;
    // The board re-renders after an action, so remember the last run on the element.
    const last = ctx.el._shLastRun;
    const status = h("small.sh-run-status", { role: "status" },
      integration && !integration.interact ? "No permission to run this automation" : last ? `Last run at ${new Date(last).toLocaleTimeString()}` : "");
    const btn = h("button.sh-run.no-drag", {
      type: "button", disabled: !canInteract, title: `Run ${name}`, "aria-label": `Run ${name}`,
      onclick: async () => {
        btn.disabled = true;
        btn.classList.remove("done", "failed");
        btn.classList.add("running");
        status.textContent = "Running automation";
        try {
          ctx.el._shLastRun = Date.now();
          await ctx.action({ integrationId: integration.id });
          btn.classList.add("done");
          status.textContent = `Last run at ${new Date().toLocaleTimeString()}`;
          setTimeout(() => btn.classList.remove("done"), 1000);
        } catch (x) {
          ctx.el._shLastRun = null;
          btn.classList.add("failed");
          status.textContent = "Unable to run automation: " + x.message;
        } finally {
          btn.classList.remove("running");
          btn.disabled = false;
        }
      },
    }, h("span.sh-run-icon", icon("play")), h("b", name), h("span.sh-run-check", icon("check")));
    if (last && Date.now() - last < 1000) {
      btn.classList.add("done");
      setTimeout(() => btn.classList.remove("done"), 1000 - (Date.now() - last));
    }
    Hearth.W.put(ctx.el, h("div.sh-run-wrap", btn, status, browse));
  },
});
