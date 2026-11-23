// The "iframe" widget: another page embedded in the board.
Hearth.widget("iframe", {
  render(ctx) {
    const { h } = Hearth;
    const o = ctx.options;
    if (!/^https?:\/\//i.test(o.embedUrl || "")) {
      Hearth.W.put(ctx.el, Hearth.W.note(ctx.canModify ? "Add the page's address in this item's settings." : "Nothing to show."));
      return;
    }
    const allow = [
      o.allowFullScreen && "fullscreen", o.allowPayment && "payment", o.allowAutoPlay && "autoplay",
      o.allowMicrophone && "microphone", o.allowCamera && "camera", o.allowGeolocation && "geolocation",
    ].filter(Boolean).join("; ");
    const sandbox = ["allow-scripts", "allow-same-origin", "allow-forms", "allow-popups", o.allowModals && "allow-modals"].filter(Boolean).join(" ");
    const existing = ctx.el.querySelector("iframe");
    if (existing && existing.dataset.src === o.embedUrl) return; // don't reload on every redraw
    Hearth.W.put(ctx.el, h("iframe.embed", {
      src: o.embedUrl, title: "Embedded page", allow, sandbox, loading: "lazy", referrerPolicy: "no-referrer",
      scrolling: o.allowScrolling ? "auto" : "no", allowFullscreen: o.allowFullScreen, data: { src: o.embedUrl },
    }));
  },
});
