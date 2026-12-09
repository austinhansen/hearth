// The "weather" widget: current conditions and an optional forecast (Open-Meteo).
(() => {
  // Homarr's formatWeatherDate: a forecast day (YYYY-MM-DD) in one of the dateFormat patterns,
  // with names in the browser's language.
  function formatDate(value, pattern = "dddd, MMMM D") {
    const date = new Date(/^\d{4}-\d{2}-\d{2}$/.test(value || "") ? `${value}T00:00:00Z` : value);
    if (!value || Number.isNaN(date.getTime())) return "?";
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

  // Homarr's animated-icon: which motion a weather code gets. The moon stays still.
  function animation(code, isDay = true) {
    if (code === 0) return isDay ? "sun" : null;
    if ([1, 2, 3].includes(code)) return "cloud";
    if ([45, 48].includes(code)) return "fog";
    if ([51, 53, 55, 56, 57, 61, 63, 65, 66, 67, 80, 81, 82].includes(code)) return "rain";
    if ([71, 73, 75, 77, 85, 86].includes(code)) return "snow";
    if ([95, 96, 99].includes(code)) return "storm";
    return null;
  }

Hearth.widget("weather", {
  render(ctx) {
    const { h } = Hearth;
    const { pending, icon, WEATHER, WEATHER_TEXT, sized } = Hearth.W;
    if (pending(ctx)) return;
    sized(ctx);
    const o = ctx.options;
    const d = ctx.data;
    const wx = (code, isDay, cls) => {
      const svg = icon(WEATHER(code, isDay), cls);
      const anim = o.animateIcons ? animation(code, isDay) : null;
      return anim ? h("span.wx-anim.wx-anim-" + anim, svg) : svg;
    };
    const t = (v) => (o.disableTemperatureDecimals ? Math.round(v) : Number(v).toFixed(1)) + "°";
    const c = d.current;
    const today = d.forecast[0] || {};
    const extras = [
      o.showHumidity ? h("span", icon("drop"), `${c.humidity}%`) : null,
      o.showCurrentWindSpeed ? h("span", icon("wind"), `${Math.round(c.wind)} ${d.speedUnit}`) : null,
    ];
    const now = h("div.weather-now",
      wx(c.code, c.isDay, "wx"),
      h("div",
        h("span.weather-temp", t(c.temp)),
        h("span.weather-meta", `${WEATHER_TEXT(c.code)}, ${t(today.max)} / ${t(today.min)}`),
        h("span.weather-extra", extras),
        o.showCity && d.place ? h("span.weather-place", String(d.place).split(",")[0]) : null));
    const days = o.hasForecast
      ? h("div.forecast", d.forecast.slice(0, o.forecastDayCount).map((f) => h("div.fc-day",
          h("small.fc-date", formatDate(f.date, o.dateFormat)),
          wx(f.code, true, "wx-small"), h("b", t(f.max)), h("small", t(f.min)))))
      : null;
    Hearth.W.put(ctx.el, h("div.weather", now, days));
  },
});
})();
