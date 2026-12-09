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

  /** Homarr's formatWeatherDate: a forecast day (YYYY-MM-DD) in one of the weather widget's
   *  dateFormat patterns, with names in the browser's language. "ddd" (the header's default)
   *  is the short weekday alone. */
  function WEATHER_DATE(value, pattern = "dddd, MMMM D") {
    const date = new Date(/^\d{4}-\d{2}-\d{2}$/.test(value || "") ? `${value}T00:00:00Z` : value);
    if (!value || Number.isNaN(date.getTime())) return "?";
    if (pattern === "ddd") return date.toLocaleDateString(undefined, { weekday: "short", timeZone: "UTC" });
    const p = {};
    for (const part of new Intl.DateTimeFormat(undefined, {
      weekday: "long",
      year: "numeric",
      month: pattern.includes("MMMM") ? "long" : pattern.includes("MMM") ? "short" : "2-digit",
      day: pattern.includes("DD") ? "2-digit" : "numeric",
      timeZone: "UTC",
    }).formatToParts(date)) if (part.type !== "literal") p[part.type] = part.value;
    switch (pattern) {
      case "dddd, D MMMM": return `${p.weekday}, ${p.day} ${p.month}`;
      case "MMM D": return `${p.month} ${p.day}`;
      case "D MMM": return `${p.day} ${p.month}`;
      case "DD/MM/YYYY": return `${p.day}/${p.month}/${p.year}`;
      case "MM/DD/YYYY": return `${p.month}/${p.day}/${p.year}`;
      case "DD/MM": return `${p.day}/${p.month}`;
      case "MM/DD": return `${p.month}/${p.day}`;
      default: return `${p.weekday}, ${p.month} ${p.day}`;
    }
  }
  /** Homarr's animated-icon: the motion a weather code gets (a .wx-anim-* class in
   *  weather.css), or null. The moon stays still. */
  function WEATHER_ANIMATION(code, isDay = true) {
    if (code === 0) return isDay ? "sun" : null;
    if ([1, 2, 3].includes(code)) return "cloud";
    if ([45, 48].includes(code)) return "fog";
    if ([51, 53, 55, 56, 57, 61, 63, 65, 66, 67, 80, 81, 82].includes(code)) return "rain";
    if ([71, 73, 75, 77, 85, 86].includes(code)) return "snow";
    if ([95, 96, 99].includes(code)) return "storm";
    return null;
  }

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

  return { put, note, pending, needsIntegrations, badge, errors, WEATHER, WEATHER_TEXT, WEATHER_DATE, WEATHER_ANIMATION, meter, sized, icon, iconImg };
})();
