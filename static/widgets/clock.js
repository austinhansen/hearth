// The "clock" widget: time and date, ticking in the browser, with the weather in a corner.
Hearth.widget("clock", {
  render(ctx) {
    const { h } = Hearth;
    const o = ctx.options;
    const tz = o.useCustomTimezone ? o.timezone : undefined;
    // Homarr's format.ts: a 12-hour format has "h", seconds show when it has "s". Items from
    // before the time format fall back to is24HourFormat.
    const format = o.customTimeFormat || (o.is24HourFormat === false ? "h:mm A" : "HH:mm");
    const hour12 = /h/.test(format);
    const seconds = /s/.test(format);
    const time = h("span.clock-time");
    const date = h("span.clock-date");
    const fmt = (d) => {
      const parts = new Intl.DateTimeFormat(undefined, { hour: hour12 ? "numeric" : "2-digit", minute: "2-digit", second: seconds ? "2-digit" : undefined, hour12, timeZone: tz }).formatToParts(d);
      time.replaceChildren(...parts.flatMap((p) => p.type === "dayPeriod" ? [h("small", p.value)] : Hearth.figures(p.value)));
      if (o.showDate) date.textContent = formatDate(d, o.dateFormat, tz);
    };
    const tick = () => fmt(new Date());
    tick();
    const t = setInterval(tick, seconds ? 1000 : 5000);
    ctx.onCleanup(() => clearInterval(t));
    Hearth.W.put(ctx.el, h("div.clock",
      o.showWeather ? weather() : null,
      o.customTitleToggle && o.customTitle ? h("span.clock-title", o.customTitle) : null,
      time, o.showDate ? date : null));

    function formatDate(d, pattern, timeZone) {
      const get = (opts) => new Intl.DateTimeFormat(undefined, { ...opts, timeZone }).format(d);
      const map = {
        dddd: get({ weekday: "long" }), MMMM: get({ month: "long" }), MMM: get({ month: "short" }),
        YYYY: get({ year: "numeric" }), MM: get({ month: "2-digit" }), DD: get({ day: "2-digit" }), D: get({ day: "numeric" }),
      };
      return pattern.replace(/dddd|MMMM|MMM|YYYY|MM|DD|D/g, (k) => map[k]);
    }

    // Homarr's weather-summary: the current icon and temperature in the top-left corner, left
    // out when the clock is very small. Coloured by day or night when that's on.
    function weather() {
      const d = ctx.data;
      const { w, h: hh } = ctx.item;
      if (!d || !d.current || (w <= 1 && hh <= 1)) return null;
      const { WEATHER, WEATHER_ANIMATION, icon } = Hearth.W;
      const c = d.current;
      const svg = icon(WEATHER(c.code, c.isDay), "wx-small");
      const anim = o.animateWeatherIcon ? WEATHER_ANIMATION(c.code, c.isDay) : null;
      // Homarr's colour names (Mantine's shade 5), light enough to read on the glass.
      const COLORS = {
        red: "#ff6b6b", pink: "#f06595", grape: "#cc5de8", violet: "#845ef7", indigo: "#5c7cfa",
        blue: "#339af0", cyan: "#22b8cf", teal: "#20c997", green: "#51cf66", lime: "#94d82d",
        yellow: "#fcc419", orange: "#ff922b", gray: "#adb5bd",
      };
      const color = o.colorWeatherByDayNight ? COLORS[c.isDay ? o.dayWeatherColor : o.nightWeatherColor] : null;
      return h("div.clock-weather", { style: color ? { color } : {}, title: d.place ? String(d.place).split(",")[0] : "" },
        anim ? h("span.wx-anim.wx-anim-" + anim, svg) : svg,
        h("span", `${Math.round(c.temp)}${d.unit}`));
    }
  },
});

