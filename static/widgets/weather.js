// The "weather" widget: current conditions and an optional forecast (Open-Meteo).
Hearth.widget("weather", {
  render(ctx) {
    const { h } = Hearth;
    const { pending, icon, WEATHER, WEATHER_TEXT, WEATHER_DATE, WEATHER_ANIMATION, sized } = Hearth.W;
    if (pending(ctx)) return;
    sized(ctx);
    const o = ctx.options;
    const d = ctx.data;
    const wx = (code, isDay, cls) => {
      const svg = icon(WEATHER(code, isDay), cls);
      const anim = o.animateIcons ? WEATHER_ANIMATION(code, isDay) : null;
      return anim ? h("span.wx-anim.wx-anim-" + anim, svg) : svg;
    };
    // Homarr's formatTemperatureValue: the saved precision, a reading that rounds to zero
    // without a minus sign, and "?" for a missing one.
    const t = (v) => {
      if (typeof v !== "number" || !Number.isFinite(v)) return "?";
      const digits = o.disableTemperatureDecimals ? 0 : 1;
      const s = v.toFixed(digits);
      return (Number(s) === 0 ? (0).toFixed(digits) : s) + "°";
    };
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
          h("small.fc-date", WEATHER_DATE(f.date, o.dateFormat)),
          wx(f.code, true, "wx-small"), h("b", t(f.max)), h("small", t(f.min)))))
      : null;
    Hearth.W.put(ctx.el, h("div.weather", now, days));
  },
});
