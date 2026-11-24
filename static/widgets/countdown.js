// The "countdown" widget: time left until a date.
Hearth.widget("countdown", {
  render(ctx) {
    const { h } = Hearth;
    const o = ctx.options;
    if (!o.target) return Hearth.W.put(ctx.el, Hearth.W.note(ctx.canModify ? "Choose a date in this item's settings." : "No date set."));
    const target = new Date(o.target).getTime();
    const out = h("span.countdown-value");
    const sub = h("span.countdown-sub");
    const bar = Hearth.W.meter(0);
    const tick = () => {
      const left = target - Date.now();
      if (left <= 0) { out.textContent = "Now"; sub.textContent = new Date(target).toLocaleString(); return; }
      let s = Math.floor(left / 1000);
      const d = Math.floor(s / 86400); s %= 86400;
      const hh = Math.floor(s / 3600); s %= 3600;
      const m = Math.floor(s / 60); s %= 60;
      out.replaceChildren(...Hearth.figures([d && `${d}d`, (d || hh) && `${hh}h`, `${m}m`, o.showSeconds && `${s}s`].filter(Boolean).join(" ")));
      sub.textContent = new Date(target).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
      const span = target - new Date(ctx.item.id ? (ctx.item.options.createdAt || target - 30 * 86400000) : 0).getTime();
      bar.firstChild.style.width = `${Math.max(0, Math.min(100, 100 - (left / span) * 100))}%`;
    };
    tick();
    const t = setInterval(tick, 1000);
    ctx.onCleanup(() => clearInterval(t));
    Hearth.W.put(ctx.el, h("div.countdown", o.title ? h("span.countdown-title", o.title) : null, out, sub, o.showProgress ? bar : null));
  },
});
