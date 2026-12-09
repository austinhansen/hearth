// The "countdown" widget: time left until one or more events, each in its own time zone and
// optionally repeating every year (Homarr's countdown/recurrence.ts and display.ts).
(() => {
  const SEC = 1000, MIN = 60 * SEC, HOUR = 60 * MIN, DAY = 24 * HOUR;
  const leap = (y) => y % 4 === 0 && (y % 100 !== 0 || y % 400 === 0);

  /** Where an event stands at `now`: next and previous occurrence (ms or null), completed, invalid. */
  function state(event, now) {
    const Z = Hearth.zoned;
    const target = new Date(event.targetUtc).getTime();
    const bad = { event, next: null, prev: null, completed: false, invalid: true };
    if (Number.isNaN(target) || !Z.supported(event.timeZone)) return bad;
    if (event.recurrence !== "yearly") {
      const completed = target <= now;
      return { event, next: completed ? null : target, prev: completed ? target : null, completed, invalid: false };
    }
    const w = Z.wall(target, event.timeZone);
    const inYear = (year) => (w.month === 2 && w.day === 29 && !leap(year) ? null : Z.resolve({ ...w, year }, event.timeZone));
    const find = (dir, ok) => {
      const from = Z.wall(now, event.timeZone).year;
      for (let i = 0; i < 12; i += 1) {
        const at = inYear(from + i * dir);
        if (at !== null && ok(at)) return at;
      }
      return null;
    };
    const next = find(1, (at) => at > now);
    const prev = find(-1, (at) => at <= now);
    return { event, next, prev, completed: false, invalid: next === null };
  }

  /** Percent from the previous to the next occurrence (yearly) or from startUtc, else null. */
  function progress(s, now) {
    let start = null, end = null;
    if (s.event.recurrence === "yearly") { start = s.prev; end = s.next; }
    else if (s.event.startUtc) { start = new Date(s.event.startUtc).getTime(); end = new Date(s.event.targetUtc).getTime(); }
    if (start === null || end === null || Number.isNaN(start) || Number.isNaN(end) || end <= start) return null;
    return Math.min(100, Math.max(0, ((now - start) / (end - start)) * 100));
  }

  /** "3 days 4 hr", or every unit down to seconds when showSeconds is on. */
  function duration(s, now, showSeconds, unitDisplay) {
    const left = Math.max(0, s.next - now);
    const d = Math.floor(left / DAY), hh = Math.floor((left % DAY) / HOUR), m = Math.floor((left % HOUR) / MIN), sec = Math.floor((left % MIN) / SEC);
    let parts;
    if (showSeconds) {
      parts = [];
      if (d > 0) parts.push(["day", d]);
      if (d > 0 || hh > 0) parts.push(["hour", hh]);
      if (d > 0 || hh > 0 || m > 0) parts.push(["minute", m]);
      parts.push(["second", sec]);
    } else {
      const compact = (p) => { const nz = p.filter(([, v]) => v > 0); return nz.length ? nz : p.slice(0, 1); };
      if (d > 0) parts = compact([["day", d], ["hour", hh]]);
      else if (hh > 0) parts = compact([["hour", hh], ["minute", m]]);
      else parts = [["minute", m]];
    }
    return parts.map(([unit, v]) => new Intl.NumberFormat(undefined, { style: "unit", unit, unitDisplay }).format(v)).join(" ");
  }

  const when = (s) => {
    const at = s.next ?? s.prev;
    if (at === null) return s.event.timeZone;
    return new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short", timeZone: s.event.timeZone }).format(at);
  };
  const value = (s, now, o, unitDisplay) => (s.invalid ? "Invalid" : s.completed ? "Reached" : duration(s, now, o.showSeconds, unitDisplay));

  Hearth.widget("countdown", {
    render(ctx) {
      const { h } = Hearth;
      const o = ctx.options;
      const events = Array.isArray(o.events) ? o.events : [];
      if (!events.length) return Hearth.W.put(ctx.el, Hearth.W.note(ctx.canModify ? "Add an event in this item's settings." : "No events yet."));
      Hearth.W.sized(ctx);
      const root = h("div.countdown");
      const draw = () => {
        const now = Date.now();
        const states = events.map((e) => state(e, now));
        const hero = states[0];
        const bar = (s) => {
          const p = o.showProgress ? progress(s, now) : null;
          return p === null ? null : Hearth.W.meter(p);
        };
        const status = hero.invalid ? "Invalid" : hero.completed ? "Reached" : null;
        const nodes = [
          h("span.countdown-title", status ? h("span.countdown-badge", status) : null, hero.event.label),
          h("span.countdown-value", ...Hearth.figures(value(hero, now, o, "short"))),
          h("span.countdown-sub", when(hero)),
          bar(hero),
        ];
        // The rest, when there's room: upcoming, then reached, then a note about invalid ones.
        const rest = states.slice(1);
        if (rest.length && ctx.item.h > 2) {
          const row = (s) => h("li",
            h("span.countdown-name", s.event.label, s.event.recurrence === "yearly" ? h("span.countdown-badge", "Yearly") : null),
            h("b", ...Hearth.figures(value(s, now, o, "narrow"))),
            h("small", when(s)),
            bar(s));
          const upcoming = rest.filter((s) => s.next !== null && !s.invalid);
          const done = rest.filter((s) => s.completed && s.prev !== null && !s.invalid);
          const invalid = rest.filter((s) => s.invalid).length;
          nodes.push(h("div.countdown-list",
            upcoming.length ? [h("h4", "Upcoming"), h("ul", upcoming.map(row))] : null,
            done.length ? [h("h4", "Reached"), h("ul", done.map(row))] : null,
            invalid ? h("p.widget-note.error", `${invalid} event${invalid === 1 ? " has" : "s have"} a date or time zone this browser can't use.`) : null));
        }
        Hearth.W.put(root, nodes);
      };
      draw();
      const t = setInterval(draw, o.showSeconds ? 1000 : 15000);
      ctx.onCleanup(() => clearInterval(t));
      Hearth.W.put(ctx.el, root);
    },
  });
})();
