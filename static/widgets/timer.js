// The "timer" widget: a countdown timer or focus sessions with breaks. State lives in the
// browser, so it survives redraws but not reloads.
Hearth.widget("timer", {
  render(ctx) {
    const { h, icon } = Hearth;
    const o = ctx.options;
    const key = `hearth-timer-${ctx.item.id}`;
    const phases = o.mode === "pomodoro" ? ["focus", "short", "long"] : ["timer"];
    const minutes = { timer: o.timerMinutes, focus: o.focusMinutes, short: o.shortBreakMinutes, long: o.longBreakMinutes };
    const names = { timer: "Timer", focus: "Focus", short: "Short break", long: "Long break" };
    let s;
    try { s = JSON.parse(sessionStorage.getItem(key)); } catch {}
    if (!s || !phases.includes(s.phase)) s = { phase: phases[0], left: minutes[phases[0]] * 60000, endsAt: null, done: 0 };
    const persist = () => { try { sessionStorage.setItem(key, JSON.stringify(s)); } catch {} };
    const out = h("span.timer-value");
    const label = h("span.timer-label");
    const toggle = h("button.icon-button", { type: "button" });
    const left = () => (s.endsAt ? Math.max(0, s.endsAt - Date.now()) : s.left);
    const next = () => {
      if (o.mode !== "pomodoro") { s = { ...s, left: minutes.timer * 60000, endsAt: null }; return; }
      if (s.phase === "focus") { s.done++; s.phase = s.done % o.sessionsBeforeLongBreak === 0 ? "long" : "short"; }
      else s.phase = "focus";
      s.left = minutes[s.phase] * 60000;
      const auto = s.phase === "focus" ? o.autoStartFocus : o.autoStartBreaks;
      s.endsAt = auto ? Date.now() + s.left : null;
    };
    const paint = () => {
      const ms = left();
      if (s.endsAt && ms <= 0) {
        try { navigator.vibrate && navigator.vibrate(200); } catch {}
        Hearth.toast(`${names[s.phase]} finished`);
        next();
      }
      const t = Math.ceil(left() / 1000);
      out.replaceChildren(...Hearth.figures(`${Math.floor(t / 60)}:${String(t % 60).padStart(2, "0")}`));
      label.textContent = names[s.phase] + (o.mode === "pomodoro" ? ` · ${s.done} done` : "");
      toggle.replaceChildren(icon(s.endsAt ? "pause" : "play"));
      toggle.title = s.endsAt ? "Pause" : "Start";
      persist();
    };
    toggle.addEventListener("click", () => {
      if (s.endsAt) { s.left = left(); s.endsAt = null; } else s.endsAt = Date.now() + s.left;
      paint();
    });
    const reset = h("button.icon-button", { type: "button", title: "Reset", onclick: () => { s = { phase: phases[0], left: minutes[phases[0]] * 60000, endsAt: null, done: 0 }; paint(); } }, icon("refresh"));
    const t = setInterval(paint, 500);
    ctx.onCleanup(() => clearInterval(t));
    paint();
    Hearth.W.put(ctx.el, h("div.timer", label, out, h("div.inline.no-drag", toggle, reset)));
  },
});
