// The "immich-albumCarousel" widget: a slideshow of an Immich album or random library photos.
// Immich needs its API key for images, so each photo comes through this widget's action
// handler as a data: URL. They're fetched one at a time (plus the next one) and kept here.
(() => {
  const photos = new Map(); // assetId -> data: URL (or a pending promise)
  const MAX_PHOTOS = 40;
  const state = new Map(); // item id -> { key, order, index, paused }

  function shuffle(items) {
    const out = [...items];
    for (let i = out.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [out[i], out[j]] = [out[j], out[i]];
    }
    return out;
  }

  function photo(itemId, integrationId, assetId) {
    if (photos.has(assetId)) return Promise.resolve(photos.get(assetId));
    const p = Hearth.api("POST", `/api/items/${itemId}/action`, { op: "thumbnail", integrationId, assetId })
      .then((r) => {
        photos.set(assetId, r.src);
        while (photos.size > MAX_PHOTOS) photos.delete(photos.keys().next().value);
        return r.src;
      });
    return p;
  }

  Hearth.widget("immich-albumCarousel", {
    render(ctx) {
      const { h, icon } = Hearth;
      const { pending, needsIntegrations, note, put } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      const r = (ctx.data || [])[0];
      if (!r) return put(ctx.el, note("Nothing to show yet."));
      if (r.error) return put(ctx.el, note(r.error, "error"));
      if (!ctx.item.id) return put(ctx.el, note("Photos show once this item is saved."));
      const o = ctx.options;
      const album = r.data;
      const images = (album.assets || []).filter((a) => a.type === "IMAGE");
      if (!images.length) return put(ctx.el, h("div.immich-carousel.empty", icon("image"), h("span", "No photos found")));

      // Keep the order and position across refreshes while the album is unchanged.
      const key = images.map((a) => a.id).join(",") + (o.randomizePhotos ? ":r" : "");
      let s = state.get(ctx.item.id);
      if (!s || s.key !== key) {
        s = { key, order: o.randomizePhotos ? shuffle(images) : images, index: 0, paused: s ? s.paused : false };
        state.set(ctx.item.id, s);
      }
      s.index = Math.min(s.index, s.order.length - 1);

      const img = h("img.immich-photo", { alt: "Album photo", decoding: "async" });
      const date = h("span");
      const pos = h("small");
      const info = (o.showPhotoInfo)
        ? h("div.immich-photo-info", album.albumName ? h("b", album.albumName) : null, h("span.immich-photo-date", icon("calendar"), date), pos)
        : null;
      const err = h("p.widget-note.error.immich-photo-error");
      err.hidden = true;
      let alive = true;
      ctx.onCleanup(() => { alive = false; });

      const show = async () => {
        const a = s.order[s.index];
        date.textContent = new Date(a.fileModifiedAt).toLocaleDateString();
        pos.textContent = `${s.index + 1} / ${s.order.length}`;
        try {
          const src = await photo(ctx.item.id, r.integration.id, a.id);
          if (!alive || s.order[s.index] !== a) return;
          img.src = src;
          err.hidden = true;
          const next = s.order[(s.index + 1) % s.order.length];
          if (next && next !== a) photo(ctx.item.id, r.integration.id, next.id).catch(() => {});
        } catch (e) {
          if (!alive) return;
          err.textContent = e.message;
          err.hidden = false;
        }
      };
      const move = (n) => { s.index = (s.index + n + s.order.length) % s.order.length; show(); };

      const many = s.order.length > 1;
      const pauseBtn = h("button.icon-button.tiny", { type: "button" });
      const drawPause = () => {
        pauseBtn.title = s.paused ? "Resume slideshow" : "Pause slideshow";
        pauseBtn.setAttribute("aria-label", pauseBtn.title);
        pauseBtn.replaceChildren(icon(s.paused ? "play" : "pause"));
        controls.dataset.visible = s.paused ? "true" : "";
      };
      const controls = many
        ? h("div.immich-controls.no-drag",
            h("button.icon-button.tiny", { type: "button", title: "Previous photo", "aria-label": "Previous photo", onclick: () => move(-1) }, icon("chevron-left")),
            pauseBtn,
            h("button.icon-button.tiny", { type: "button", title: "Next photo", "aria-label": "Next photo", onclick: () => move(1) }, icon("chevron")))
        : null;
      if (many) {
        pauseBtn.onclick = () => { s.paused = !s.paused; drawPause(); };
        drawPause();
        const reduce = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
        const secs = Math.min(3600, Math.max(1, Number(o.rotationIntervalSeconds) || 5));
        if (!reduce) {
          const t = setInterval(() => { if (!s.paused && !document.hidden) move(1); }, secs * 1000);
          ctx.onCleanup(() => clearInterval(t));
        }
      }

      put(ctx.el, h("div.immich-carousel", img, controls, info, err));
      show();
    },
  });
})();
