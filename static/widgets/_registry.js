// Widget renderers register here: Hearth.widget(kind, { render(ctx) }). Each file in this
// folder is bundled into /assets/widgets.js by build.rs, in name order (this one first).
//
// ctx: { el, item, options, data, error, loading, integrations, integrationDefs, apps,
//        status, board, viewer, editing, canModify, refresh(), action(payload),
//        saveOptions(changes), onCleanup(fn) }
"use strict";

Hearth.widgets = {};
Hearth.widget = (kind, spec) => { Hearth.widgets[kind] = spec; };

/** Shared bits for widget renderers. */
Hearth.W = (() => {
  const { h, icon, iconImg } = Hearth;

  /** A short message in place of a widget's content. */
  const note = (text, cls = "") => h("p.widget-note" + (cls ? "." + cls : ""), text);

  /** Handle the loading and error states every server-backed widget shares. Returns true when
   *  the widget should stop (and has drawn a note). */
  function pending(ctx) {
    if (ctx.error) { put(ctx.el, note(ctx.error, "error")); return true; }
    if (ctx.loading || ctx.data === undefined) { put(ctx.el, h("div.skeleton")); return true; }
    return false;
  }

  /** For widgets that need integrations: say so when none are chosen. */
  function needsIntegrations(ctx) {
    if (ctx.item.integrationIds.length) return false;
    put(ctx.el, note(ctx.canModify ? "Choose an integration in this item's settings." : "No integration chosen yet."));
    return true;
  }

  /** A small label naming an integration, with its icon. */
  function badge(integration, defs) {
    const d = (defs || {})[integration.kind] || {};
    return h("span.integration-badge", iconImg(d.icon, integration.name, "tiny"), h("span", integration.name));
  }

  /** Errors from some integrations, shown under the data from the others. */
  function errors(results) {
    const bad = (results || []).filter((r) => r.error);
    if (!bad.length) return null;
    return h("div.widget-errors", bad.map((r) => h("p", h("b", r.integration.name + ": "), r.error)));
  }

  const WEATHER = (code, day = true) => {
    if (code === 0 || code === 1) return day ? "sun" : "moon";
    if (code === 2) return "cloud-sun";
    if (code === 3) return "cloud";
    if (code === 45 || code === 48) return "fog";
    if ((code >= 71 && code <= 77) || code === 85 || code === 86) return "snow";
    if (code >= 95) return "storm";
    if (code >= 51) return "rain";
    return "cloud";
  };
  const WEATHER_TEXT = (code) => ({ 0: "Clear", 1: "Mostly clear", 2: "Partly cloudy", 3: "Overcast", 45: "Fog", 48: "Fog" })[code]
    || (code >= 95 ? "Thunderstorm" : code >= 85 ? "Snow showers" : code >= 80 ? "Showers" : code >= 71 ? "Snow" : code >= 61 ? "Rain" : code >= 51 ? "Drizzle" : "–");

  /** A horizontal meter. */
  const meter = (pct, cls = "") => h("span.meter-bar" + (cls ? "." + cls : ""), h("i", { style: { width: `${Math.max(0, Math.min(100, pct || 0))}%` } }));

  /** Size class from the item's grid size, so widgets can adapt. */
  function sized(ctx) {
    const { w, h: hh } = ctx.item;
    ctx.el.dataset.w = w;
    ctx.el.dataset.h = hh;
    ctx.el.classList.toggle("tiny", w <= 1 && hh <= 1);
    ctx.el.classList.toggle("narrow", w <= 2);
    ctx.el.classList.toggle("short", hh <= 1);
  }

  /** replaceChildren that skips null/false and flattens arrays. */
  const put = (el, ...nodes) => el.replaceChildren(...nodes.flat(Infinity).filter((n) => n !== null && n !== undefined && n !== false));

  return { put, note, pending, needsIntegrations, badge, errors, WEATHER, WEATHER_TEXT, meter, sized, icon, iconImg };
})();
