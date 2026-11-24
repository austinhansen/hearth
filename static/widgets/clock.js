// The "clock" widget: time and date, ticking in the browser.
Hearth.widget("clock", {
  render(ctx) {
    const { h } = Hearth;
    const o = ctx.options;
    const tz = o.useCustomTimezone ? o.timezone : undefined;
    const time = h("span.clock-time");
    const date = h("span.clock-date");
    const fmt = (d) => {
      const parts = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit", second: o.showSeconds ? "2-digit" : undefined, hour12: !o.is24HourFormat, timeZone: tz }).formatToParts(d);
      time.replaceChildren(...parts.flatMap((p) => p.type === "dayPeriod" ? [h("small", p.value)] : Hearth.figures(p.value)));
      if (o.showDate) date.textContent = formatDate(d, o.dateFormat, tz);
    };
    const tick = () => fmt(new Date());
    tick();
    const t = setInterval(tick, o.showSeconds ? 1000 : 5000);
    ctx.onCleanup(() => clearInterval(t));
    Hearth.W.put(ctx.el, h("div.clock",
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
  },
});
