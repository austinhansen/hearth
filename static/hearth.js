// Hearth: shared browser helpers for the board and the Manage area. No framework: a tiny
// element builder, an API client, icons, formatting, dialogs and form fields.
"use strict";

/* exported Hearth */
const Hearth = (() => {
  // --- DOM -------------------------------------------------------------------------------

  /** h("div.card#id", { onclick, data: {x: 1}, style: {...} }, child, "text", [more]) */
  function h(spec, props, ...children) {
    const [, tag = "div", rest = ""] = /^([a-z0-9-]*)(.*)$/i.exec(spec);
    const el = document.createElement(tag || "div");
    for (const m of rest.matchAll(/([.#])([^.#]+)/g)) {
      if (m[1] === ".") el.classList.add(m[2]);
      else el.id = m[2];
    }
    if (props && (typeof props !== "object" || props instanceof Node || Array.isArray(props))) {
      children.unshift(props);
      props = null;
    }
    for (const [k, v] of Object.entries(props || {})) {
      if (v === undefined || v === null || v === false) continue;
      if (k === "class") el.className += (el.className ? " " : "") + v;
      else if (k === "style" && typeof v === "object") Object.assign(el.style, v);
      else if (k === "data") for (const [dk, dv] of Object.entries(v)) el.dataset[dk] = dv;
      else if (k.startsWith("on") && typeof v === "function") el.addEventListener(k.slice(2), v);
      else if (k === "html") el.innerHTML = v;
      else if (v === true) el.setAttribute(k, "");
      else if (k in el && typeof el[k] !== "object" && !k.includes("-") && k !== "list" && k !== "form") el[k] = v;
      else el.setAttribute(k, v);
    }
    append(el, children);
    return el;
  }

  function append(el, children) {
    for (const c of children.flat(Infinity)) {
      if (c === null || c === undefined || c === false) continue;
      el.append(c instanceof Node ? c : String(c));
    }
    return el;
  }

  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];

  function data() {
    const el = document.getElementById("hearth-data");
    return el ? JSON.parse(el.textContent) : {};
  }

  // --- API -------------------------------------------------------------------------------

  /** Call the API. Changes carry X-Hearth, which a cross-site form can't send. */
  async function api(method, url, body) {
    const init = { method, headers: { Accept: "application/json" } };
    if (method !== "GET") init.headers["X-Hearth"] = "1";
    if (body instanceof FormData) init.body = body;
    else if (body !== undefined) {
      init.headers["Content-Type"] = "application/json";
      init.body = JSON.stringify(body);
    }
    let res;
    try {
      res = await fetch(url, init);
    } catch {
      throw new Error("Hearth can't be reached. Check your connection.");
    }
    const text = await res.text();
    let json = null;
    try { json = text ? JSON.parse(text) : null; } catch {}
    if (!res.ok) throw new Error((json && json.error) || text || `Hearth answered with an error (${res.status}).`);
    return json;
  }

  // --- feedback --------------------------------------------------------------------------

  function toast(message, ms = 2800) {
    const el = $("[data-toast]");
    if (!el) return;
    el.textContent = message;
    el.hidden = false;
    clearTimeout(toast.t);
    toast.t = setTimeout(() => (el.hidden = true), ms);
  }

  /** A button that needs a second click within a few seconds (instead of confirm()). */
  function confirmButton(label, confirmLabel, action, cls = "button danger") {
    const b = h("button", { type: "button", class: cls }, label);
    let armed = false;
    let timer;
    b.addEventListener("click", async () => {
      if (!armed) {
        armed = true;
        b.classList.add("confirm");
        b.textContent = confirmLabel;
        timer = setTimeout(() => { armed = false; b.classList.remove("confirm"); b.textContent = label; }, 4000);
        return;
      }
      clearTimeout(timer);
      b.disabled = true;
      try { await action(); } finally { b.disabled = false; armed = false; b.classList.remove("confirm"); b.textContent = label; }
    });
    return b;
  }

  /**
   * A modal sheet. `build(close)` returns the body; `actions` is [{label, primary, danger,
   * onClick(close) -> Promise}]. Errors thrown by an action show inside the sheet.
   */
  function sheet({ title, icon, body, actions = [], wide = false, onClose }) {
    const err = h("p.form-error", { role: "alert", hidden: true });
    const dialog = h("dialog.sheet" + (wide ? ".wide" : ""));
    const close = () => { dialog.close(); };
    dialog.addEventListener("close", () => { dialog.remove(); onClose && onClose(); });
    const foot = h("footer.sheet-foot");
    const form = h("form.sheet-body", { method: "dialog" },
      h("header.sheet-head", icon || null, h("h2", title),
        h("button.icon-button", { type: "button", title: "Close", onclick: close }, icon_("x"))),
      h("div.fields", typeof body === "function" ? body(close) : body),
      err,
      foot,
    );
    const showError = (m) => { err.textContent = m || ""; err.hidden = !m; };
    for (const a of actions) {
      if (a.node) { foot.append(a.node); continue; }
      if (a.spacer) { foot.append(h("span.spacer")); continue; }
      const b = h("button.button" + (a.primary ? ".primary" : "") + (a.danger ? ".danger" : ""),
        { type: a.primary ? "submit" : "button" }, a.label);
      if (!a.primary) b.addEventListener("click", () => run(a, b));
      foot.append(b);
    }
    async function run(a, b) {
      if (!a.onClick) return close();
      showError("");
      b.disabled = true;
      try { await a.onClick(close, showError); } catch (x) { showError(x.message); } finally { b.disabled = false; }
    }
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      const a = actions.find((x) => x.primary);
      if (a) run(a, $("button[type=submit]", foot));
    });
    dialog.append(form);
    document.body.append(dialog);
    dialog.showModal();
    const first = $("input:not([type=hidden]):not([type=checkbox]), textarea, select", dialog);
    if (first) first.focus();
    return { dialog, close, showError };
  }

  // --- form fields -----------------------------------------------------------------------

  function field(label, input, help) {
    return h("label.field", h("span", label), input, help ? h("small", help) : null);
  }

  function check(label, input, help) {
    return h("label.check", input, h("span", label, help ? h("small", help) : null));
  }

  /** An icon field with a live preview and Dashboard Icons suggestions. */
  function iconInput(name, value, onInput) {
    const list = "icons-" + Math.random().toString(36).slice(2);
    const preview = h("span.icon-preview");
    const input = h("input", { name, value: value || "", list, placeholder: "jellyfin, or an image address", autocomplete: "off", spellcheck: false });
    const dl = h("datalist", { id: list });
    const show = () => {
      preview.replaceChildren(iconImg(resolveIcon(input.value.trim()), "?"));
      onInput && onInput(input.value);
    };
    input.addEventListener("input", async () => {
      show();
      const term = input.value.trim().toLowerCase();
      if (!term || /[/:]/.test(term)) return dl.replaceChildren();
      const names = await iconNames();
      const starts = names.filter((n) => n.startsWith(term));
      const has = names.filter((n) => !n.startsWith(term) && n.includes(term));
      dl.replaceChildren(...[...starts, ...has].slice(0, 40).map((n) => h("option", { value: n })));
    });
    show();
    return { node: h("div.icon-input", preview, input, dl), input };
  }

  const ICON_CDN = "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons";
  let iconList = null;
  async function iconNames() {
    if (iconList) return iconList;
    try {
      const tree = await (await fetch(`${ICON_CDN}/tree.json`)).json();
      iconList = [...new Set([...(tree.svg || []), ...(tree.png || [])].map((f) => f.replace(/\.(svg|png|webp)$/, "")))];
    } catch { iconList = []; }
    return iconList;
  }

  function resolveIcon(v) {
    if (!v) return "";
    if (/^(https?:)?\/\//i.test(v) || v.startsWith("/")) return v;
    return `${ICON_CDN}/svg/${v.replace(/\.(svg|png|webp)$/, "")}.svg`;
  }

  /** An <img> that falls back from SVG to PNG to a monogram. */
  function iconImg(src, name, cls = "") {
    const letter = (name || "?").trim().charAt(0).toUpperCase() || "?";
    const hue = [...(name || "")].reduce((a, c) => (a * 31 + c.charCodeAt(0)) % 360, 7);
    const mono = h("span.mono", { style: { "--h": hue } }, letter);
    const wrap = h("span.app-icon" + (cls ? "." + cls : ""), mono);
    if (!src) return wrap;
    const img = h("img", { src, alt: "", loading: "lazy", decoding: "async", referrerPolicy: "no-referrer" });
    img.addEventListener("error", () => {
      if (src.startsWith(ICON_CDN + "/svg/") && !img.dataset.tried) {
        img.dataset.tried = "1";
        img.src = src.replace("/svg/", "/png/").replace(/\.svg$/, ".png");
      } else img.remove();
    });
    wrap.append(img);
    return wrap;
  }

  // --- icons -----------------------------------------------------------------------------
  // Line icons on a 24px grid, drawn for Hearth.

  const P = {
    app: '<rect x="4" y="4" width="16" height="16" rx="4"/><path d="M9 12h6M12 9v6"/>',
    bookmark: '<path d="M7 4h10a1 1 0 0 1 1 1v15l-6-4-6 4V5a1 1 0 0 1 1-1z"/>',
    clock: '<circle cx="12" cy="12" r="8"/><path d="M12 8v4l2.5 2.5"/>',
    weather: '<path d="M7 18h10a4 4 0 0 0 .4-8 6 6 0 0 0-11.6 1.6A3.3 3.3 0 0 0 7 18z"/>',
    frame: '<rect x="3.5" y="5" width="17" height="14" rx="2"/><path d="M3.5 9h17M7 7h.01M9.5 7h.01"/>',
    video: '<rect x="3.5" y="6" width="12" height="12" rx="2"/><path d="M15.5 10.5l5-3v9l-5-3"/>',
    hourglass: '<path d="M7 4h10M7 20h10M8 4c0 5 8 5 8 8s-8 3-8 8M16 4c0 5-8 5-8 8s8 3 8 8"/>',
    timer: '<circle cx="12" cy="13" r="7"/><path d="M12 13V9.5M10 3h4M18 6l1.5-1.5"/>',
    notes: '<path d="M6 3.5h9l3.5 3.5v13.5H6z"/><path d="M14.5 3.5V7H18M9 11h6M9 14.5h6M9 18h3"/>',
    rss: '<path d="M5 19a1 1 0 1 0 0-.01M5 12a7 7 0 0 1 7 7M5 5a14 14 0 0 1 14 14"/>',
    cpu: '<rect x="6" y="6" width="12" height="12" rx="2"/><path d="M10 10h4v4h-4zM9 2.5v3M15 2.5v3M9 18.5v3M15 18.5v3M2.5 9h3M2.5 15h3M18.5 9h3M18.5 15h3"/>',
    disk: '<ellipse cx="12" cy="6.5" rx="7.5" ry="3"/><path d="M4.5 6.5v11c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3v-11M4.5 12c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3"/>',
    stats: '<path d="M4 20V10M10 20V4M16 20v-7M21 20H3"/>',
    calendar: '<rect x="3.5" y="5" width="17" height="15.5" rx="2"/><path d="M3.5 10h17M8 3v4M16 3v4"/>',
    download: '<path d="M12 4v11M7.5 10.5L12 15l4.5-4.5M5 19.5h14"/>',
    upload: '<path d="M12 15V4M7.5 8.5L12 4l4.5 4.5M5 19.5h14"/>',
    shield: '<path d="M12 3.5l7 2.5v5.5c0 4.5-3 7.8-7 9-4-1.2-7-4.5-7-9V6z"/>',
    "shield-off": '<path d="M12 3.5l7 2.5v5.5c0 4.5-3 7.8-7 9-4-1.2-7-4.5-7-9V6z"/><path d="M4 4l16 16"/>',
    film: '<rect x="3.5" y="4" width="17" height="16" rx="2"/><path d="M7.5 4v16M16.5 4v16M3.5 9h4M3.5 15h4M16.5 9h4M16.5 15h4"/>',
    edit: '<path d="M4 20h4L19 9l-4-4L4 16v4z"/><path d="M13.5 6.5l4 4"/>',
    settings: '<circle cx="12" cy="12" r="3"/><path d="M12 2.8v2.4M12 18.8v2.4M2.8 12h2.4M18.8 12h2.4M5.5 5.5l1.7 1.7M16.8 16.8l1.7 1.7M5.5 18.5l1.7-1.7M16.8 7.2l1.7-1.7"/>',
    plus: '<path d="M12 5v14M5 12h14"/>',
    minus: '<path d="M5 12h14"/>',
    trash: '<path d="M4.5 7h15M9.5 7V4.5h5V7M6.5 7l1 13h9l1-13"/>',
    x: '<path d="M6 6l12 12M18 6L6 18"/>',
    check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
    search: '<circle cx="11" cy="11" r="6.5"/><path d="M16 16l4.5 4.5"/>',
    user: '<circle cx="12" cy="8.5" r="3.5"/><path d="M5 20c.8-3.5 3.7-5.5 7-5.5s6.2 2 7 5.5"/>',
    users: '<circle cx="9" cy="9" r="3.2"/><path d="M3 19.5c.6-3 3-5 6-5s5.4 2 6 5M16 5.8a3.2 3.2 0 0 1 0 6.4M17.5 14.6c1.8.6 3.1 2.4 3.5 4.9"/>',
    logout: '<path d="M14 4h4a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-4"/><path d="M10 8l-4 4 4 4M6 12h10"/>',
    login: '<rect x="5" y="10.5" width="14" height="10" rx="2.5"/><path d="M8.5 10.5V7.5a3.5 3.5 0 0 1 7 0v3"/>',
    grip: '<circle cx="9" cy="6" r="1.2"/><circle cx="15" cy="6" r="1.2"/><circle cx="9" cy="12" r="1.2"/><circle cx="15" cy="12" r="1.2"/><circle cx="9" cy="18" r="1.2"/><circle cx="15" cy="18" r="1.2"/>',
    chevron: '<path d="M9 6l6 6-6 6"/>',
    "chevron-down": '<path d="M6 9l6 6 6-6"/>',
    "chevron-up": '<path d="M6 15l6-6 6 6"/>',
    "chevron-left": '<path d="M15 6l-6 6 6 6"/>',
    play: '<path d="M8 5.5v13l10.5-6.5z"/>',
    pause: '<path d="M8.5 5.5v13M15.5 5.5v13"/>',
    stop: '<rect x="7" y="7" width="10" height="10" rx="1.5"/>',
    external: '<path d="M14 4.5h5.5V10M19.5 4.5L11 13M17 14v4.5a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1v-10a1 1 0 0 1 1-1h4.5"/>',
    refresh: '<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4v4.5H15"/>',
    shuffle: '<path d="M3.5 7h3.2c1.6 0 3 .8 3.9 2.1l2.8 4.3c.9 1.3 2.3 2.1 3.9 2.1h3.2M3.5 17h3.2c1.6 0 3-.8 3.9-2.1M13.4 9.1c.9-1.3 2.3-2.1 3.9-2.1h3.2M18 4.5L20.5 7 18 9.5M18 14.5l2.5 2.5-2.5 2.5"/>',
    home: '<path d="M4 11l8-7 8 7M6.5 9v11h11V9"/>',
    board: '<rect x="3.5" y="4" width="7.5" height="9" rx="1.5"/><rect x="13" y="4" width="7.5" height="5.5" rx="1.5"/><rect x="3.5" y="15" width="7.5" height="5" rx="1.5"/><rect x="13" y="11.5" width="7.5" height="8.5" rx="1.5"/>',
    plug: '<path d="M9 3.5V8M15 3.5V8M6.5 8h11v3a5.5 5.5 0 0 1-11 0zM12 16.5v4"/>',
    key: '<circle cx="8" cy="15" r="4"/><path d="M11 12l8-8M16 7l2.5 2.5M14 9l1.8 1.8"/>',
    globe: '<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.3 2.3 3.5 5.2 3.5 8.5s-1.2 6.2-3.5 8.5c-2.3-2.3-3.5-5.2-3.5-8.5s1.2-6.2 3.5-8.5z"/>',
    menu: '<path d="M4 7h16M4 12h16M4 17h16"/>',
    copy: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V5.5a1.5 1.5 0 0 0-1.5-1.5h-9A1.5 1.5 0 0 0 4 5.5v9A1.5 1.5 0 0 0 5.5 16H8"/>',
    eye: '<path d="M2.5 12s3.5-6.5 9.5-6.5 9.5 6.5 9.5 6.5-3.5 6.5-9.5 6.5S2.5 12 2.5 12z"/><circle cx="12" cy="12" r="2.8"/>',
    lock: '<rect x="5" y="10.5" width="14" height="10" rx="2.5"/><path d="M8.5 10.5V7.5a3.5 3.5 0 0 1 7 0v3"/>',
    section: '<path d="M4 6h16M4 12h10M4 18h16"/>',
    image: '<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><circle cx="9" cy="10" r="1.8"/><path d="M20.5 16l-5-5-8.5 8.5"/>',
    info: '<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5.5M12 7.8v.01"/>',
    server: '<rect x="4" y="4" width="16" height="7" rx="1.5"/><rect x="4" y="13" width="16" height="7" rx="1.5"/><path d="M8 7.5h.01M8 16.5h.01"/>',
    music: '<path d="M9 18V5.5l10-2V16"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="16.5" cy="16" r="2.5"/>',
    tv: '<rect x="3.5" y="5.5" width="17" height="12" rx="2"/><path d="M8.5 20.5h7M9 2.5l3 3 3-3"/>',
    book: '<path d="M12 6.5C10.5 5 8 4.5 4 4.5v14c4 0 6.5.5 8 2 1.5-1.5 4-2 8-2v-14c-4 0-6.5.5-8 2zM12 6.5v14"/>',
    headphones: '<path d="M4 17v-4a8 8 0 0 1 16 0v4"/><rect x="3.5" y="14" width="4" height="6" rx="1.5"/><rect x="16.5" y="14" width="4" height="6" rx="1.5"/>',
    inbox: '<path d="M3.5 13.5l2.5-8h12l2.5 8v6h-17z"/><path d="M3.5 13.5h5l1 2h5l1-2h5"/>',
    bell: '<path d="M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15z"/><path d="M10 20.5a2 2 0 0 0 4 0"/>',
    home2: '<path d="M4 11l8-7 8 7v9h-5.5v-6h-5v6H4z"/>',
    sun: '<circle cx="12" cy="12" r="4.2"/><path d="M12 2.5v2.2M12 19.3v2.2M2.5 12h2.2M19.3 12h2.2M5.3 5.3l1.6 1.6M17.1 17.1l1.6 1.6M5.3 18.7l1.6-1.6M17.1 6.9l1.6-1.6"/>',
    moon: '<path d="M19.5 14.6A7.8 7.8 0 0 1 9.4 4.5a7.8 7.8 0 1 0 10.1 10.1z"/>',
    cloud: '<path d="M7 18.5h10a4 4 0 0 0 .4-8 6 6 0 0 0-11.6 1.6A3.3 3.3 0 0 0 7 18.5z"/>',
    "cloud-sun": '<path d="M8.5 3.5v1.6M3.6 8.4h1.6M5.1 5l1.1 1.1M12.4 5l-1.1 1.1"/><path d="M5.4 11a3.6 3.6 0 0 1 6.4-3"/><path d="M9 20h8.5a3.5 3.5 0 0 0 .3-7 5 5 0 0 0-9.7 1.4A2.9 2.9 0 0 0 9 20z"/>',
    rain: '<path d="M7 15h10a4 4 0 0 0 .4-8 6 6 0 0 0-11.6 1.6A3.3 3.3 0 0 0 7 15z"/><path d="M8.5 18l-1 2.5M12.5 18l-1 2.5M16.5 18l-1 2.5"/>',
    snow: '<path d="M7 15h10a4 4 0 0 0 .4-8 6 6 0 0 0-11.6 1.6A3.3 3.3 0 0 0 7 15z"/><path d="M8 19h.01M12 21h.01M16 19h.01M10 18.5h.01M14 20.5h.01"/>',
    storm: '<path d="M7 15h10a4 4 0 0 0 .4-8 6 6 0 0 0-11.6 1.6A3.3 3.3 0 0 0 7 15z"/><path d="M12.5 15l-2 3.5h3l-2 3.5"/>',
    fog: '<path d="M4 9h16M6 13h12M4 17h16"/>',
    wind: '<path d="M3 9h11a2.5 2.5 0 1 0-2.5-2.5M3 15h15a2.5 2.5 0 1 1-2.5 2.5M3 12h8"/>',
    drop: '<path d="M12 3.5s6 6.5 6 10.5a6 6 0 0 1-12 0c0-4 6-10.5 6-10.5z"/>',
    arrowDown: '<path d="M12 5v14M6.5 13.5L12 19l5.5-5.5"/>',
    arrowUp: '<path d="M12 19V5M6.5 10.5L12 5l5.5 5.5"/>',
  };

  function icon_(name, cls = "") {
    const span = document.createElement("span");
    span.className = "i" + (cls ? " " + cls : "");
    span.setAttribute("aria-hidden", "true");
    span.innerHTML = `<svg viewBox="0 0 24 24">${P[name] || P.app}</svg>`;
    return span;
  }

  // --- formatting --------------------------------------------------------------------------

  function bytes(n, digits = 1) {
    if (n === null || n === undefined || isNaN(n)) return "–";
    const units = ["B", "KB", "MB", "GB", "TB", "PB"];
    let i = 0;
    let v = Math.abs(n);
    while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
    return `${n < 0 ? "-" : ""}${i === 0 || v >= 100 ? Math.round(v) : v.toFixed(digits)} ${units[i]}`;
  }
  const speed = (n) => `${bytes(n)}/s`;
  const num = (n) => (n === null || n === undefined || isNaN(n) ? "–" : Number(n).toLocaleString());

  function duration(ms) {
    if (!ms || ms <= 0) return "–";
    let s = Math.round(ms / 1000);
    const d = Math.floor(s / 86400); s %= 86400;
    const hh = Math.floor(s / 3600); s %= 3600;
    const m = Math.floor(s / 60); s %= 60;
    if (d) return `${d}d ${hh}h`;
    if (hh) return `${hh}h ${m}m`;
    if (m) return `${m}m ${s}s`;
    return `${s}s`;
  }

  const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
  function ago(date) {
    if (!date) return "";
    const diff = (new Date(date).getTime() - Date.now()) / 1000;
    const abs = Math.abs(diff);
    if (abs < 60) return rtf.format(Math.round(diff), "second");
    if (abs < 3600) return rtf.format(Math.round(diff / 60), "minute");
    if (abs < 86400) return rtf.format(Math.round(diff / 3600), "hour");
    if (abs < 86400 * 30) return rtf.format(Math.round(diff / 86400), "day");
    if (abs < 86400 * 365) return rtf.format(Math.round(diff / 86400 / 30), "month");
    return rtf.format(Math.round(diff / 86400 / 365), "year");
  }

  // --- Markdown (notebook) -------------------------------------------------------------------
  // A small, safe subset: headings, bold/italic/code, links, lists, checklists, quotes,
  // rules, code blocks. Text is escaped first, so stored notes can't inject HTML.

  const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

  function inline(s) {
    return esc(s)
      .replace(/`([^`]+)`/g, "<code>$1</code>")
      .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
      .replace(/(^|[^*])\*([^*]+)\*/g, "$1<em>$2</em>")
      .replace(/~~([^~]+)~~/g, "<del>$1</del>")
      .replace(/\[([^\]]+)\]\((https?:\/\/[^)\s]+|\/[^)\s]*)\)/g, '<a href="$2" target="_blank" rel="noopener">$1</a>');
  }

  function markdown(src) {
    const lines = String(src || "").replace(/\r/g, "").split("\n");
    const out = [];
    let list = null;
    let code = null;
    let checkIndex = 0;
    const closeList = () => { if (list) { out.push(`</${list}>`); list = null; } };
    for (const line of lines) {
      if (code !== null) {
        if (/^```/.test(line)) { out.push(`<pre><code>${esc(code)}</code></pre>`); code = null; }
        else code += (code ? "\n" : "") + line;
        continue;
      }
      if (/^```/.test(line)) { closeList(); code = ""; continue; }
      let m;
      if ((m = /^(#{1,4})\s+(.*)$/.exec(line))) { closeList(); out.push(`<h${m[1].length + 2}>${inline(m[2])}</h${m[1].length + 2}>`); continue; }
      if (/^(-{3,}|\*{3,})\s*$/.test(line)) { closeList(); out.push("<hr>"); continue; }
      if ((m = /^>\s?(.*)$/.exec(line))) { closeList(); out.push(`<blockquote>${inline(m[1])}</blockquote>`); continue; }
      if ((m = /^\s*[-*+]\s+\[( |x|X)\]\s+(.*)$/.exec(line))) {
        if (list !== "ul") { closeList(); out.push('<ul class="checklist">'); list = "ul"; }
        const on = m[1] !== " ";
        out.push(`<li><label><input type="checkbox" data-check="${checkIndex++}"${on ? " checked" : ""}> <span>${inline(m[2])}</span></label></li>`);
        continue;
      }
      if ((m = /^\s*[-*+]\s+(.*)$/.exec(line))) {
        if (list !== "ul") { closeList(); out.push("<ul>"); list = "ul"; }
        out.push(`<li>${inline(m[1])}</li>`);
        continue;
      }
      if ((m = /^\s*\d+[.)]\s+(.*)$/.exec(line))) {
        if (list !== "ol") { closeList(); out.push("<ol>"); list = "ol"; }
        out.push(`<li>${inline(m[1])}</li>`);
        continue;
      }
      closeList();
      if (line.trim()) out.push(`<p>${inline(line)}</p>`);
    }
    if (code !== null) out.push(`<pre><code>${esc(code)}</code></pre>`);
    closeList();
    return out.join("");
  }

  /** Flip the n-th checkbox in Markdown source. */
  function toggleCheck(src, n, on) {
    let i = 0;
    return String(src).replace(/^(\s*[-*+]\s+)\[( |x|X)\]/gm, (all, pre) => (i++ === n ? `${pre}[${on ? "x" : " "}]` : all));
  }

  /** A ticking number as nodes, each digit in its own slot (see .fig), so it holds still as it changes. */
  function figures(text) {
    return String(text).split(/(\d)/).filter(Boolean).map((part) => (/^\d$/.test(part) ? h("span.fig", part) : part));
  }

  /** The CSS variables a scene sets, with the board's own accent and glass where it has them. */
  function sceneVars(s, a = {}) {
    const g = s.glass;
    return [["--tint", s.tint], ["--shade", s.shadow], ["--accent", a.accent || s.accent], ["--ink", s.ink], ["--base", s.base],
      ["--blur", `${a.blur ?? g.blur}px`], ["--glass", (a.glass ?? g.glass) / 100], ["--dim", (a.dim ?? g.dim) / 100], ["--frost", g.frost / 100]];
  }

  /** Put a scene behind the page, fading it in over the one before once its images are ready. */
  async function showScene(s, a) {
    const scene = $(".scene");
    const old = $("[data-scene-art]");
    if (!scene || !old) return;
    const art = document.createElement("div");
    art.className = "scene-art";
    art.setAttribute("data-scene-art", "");
    art.innerHTML = s.markup || "";
    await Promise.all([...art.querySelectorAll("img")].map((img) => { img.loading = "eager"; return img.decode().catch(() => {}); }));
    for (const [k, v] of sceneVars(s, a)) document.body.style.setProperty(k, v);
    scene.dataset.scene = s.id;
    $$("[data-scene-art]").forEach((el) => el !== old && el.remove());
    old.removeAttribute("data-scene-art");
    old.after(art);
    setTimeout(() => old.remove(), 1700);
  }

  return {
    showScene, sceneVars, figures,
    h, append, $, $$, data, api, toast, confirmButton, sheet, field, check, iconInput, iconImg, iconNames,
    resolveIcon, icon: icon_, bytes, speed, num, duration, ago, esc, markdown, toggleCheck,
  };
})();
