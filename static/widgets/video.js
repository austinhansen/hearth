// The "video" widget: a video file or stream, or a YouTube video.
Hearth.widget("video", {
  render(ctx) {
    const { h } = Hearth;
    const o = ctx.options;
    const url = (o.feedUrl || "").trim();
    if (!/^https?:\/\//i.test(url)) {
      Hearth.W.put(ctx.el, Hearth.W.note(ctx.canModify ? "Add the video's address in this item's settings." : "Nothing to show."));
      return;
    }
    const existing = ctx.el.firstElementChild;
    if (existing && existing.dataset.src === url) return;
    const yt = /(?:youtube\.com\/watch\?v=|youtu\.be\/)([\w-]{6,})/.exec(url);
    if (yt) {
      const params = new URLSearchParams({ autoplay: o.hasAutoPlay ? 1 : 0, mute: o.isMuted ? 1 : 0, controls: o.hasControls ? 1 : 0 });
      Hearth.W.put(ctx.el, h("iframe.embed", { src: `https://www.youtube-nocookie.com/embed/${yt[1]}?${params}`, allow: "autoplay; fullscreen", data: { src: url } }));
      return;
    }
    const v = h("video.video", { src: url, autoplay: o.hasAutoPlay, muted: o.isMuted, controls: o.hasControls, playsInline: true, loop: true, data: { src: url } });
    v.muted = !!o.isMuted;
    Hearth.W.put(ctx.el, v);
  },
});
