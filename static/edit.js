// Hearth: changing things. Edit mode on the board (dialogs, drag and drop) and the
// Settings page. Only loaded for visitors who may make changes.
"use strict";

const q = (sel, root = document) => root.querySelector(sel);
const qa = (sel, root = document) => [...root.querySelectorAll(sel)];

/** Send a change. The X-Hearth header is what the server checks against cross-site requests. */
async function send(method, url, body) {
  const init = { method, headers: { "X-Hearth": "1", Accept: "application/json" } };
  if (body instanceof FormData) init.body = body;
  else if (body !== undefined) {
    init.headers["Content-Type"] = "application/json";
    init.body = JSON.stringify(body);
  }
  const res = await fetch(url, init);
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `Hearth answered with an error (${res.status}).`);
  return data;
}

function toast(message) {
  const el = q("[data-toast]");
  if (!el) return;
  el.textContent = message;
  el.hidden = false;
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => (el.hidden = true), 2600);
}

function showError(form, message) {
  const el = q("[data-error]", form);
  el.textContent = message;
  el.hidden = !message;
}

/** A delete button that needs a second click within a few seconds. */
function confirmButton(button, label, action) {
  const original = button.textContent;
  button.onclick = async () => {
    if (!button.classList.contains("confirm")) {
      button.classList.add("confirm");
      button.textContent = label;
      clearTimeout(button.timer);
      button.timer = setTimeout(() => { button.classList.remove("confirm"); button.textContent = original; }, 4000);
      return;
    }
    clearTimeout(button.timer);
    button.disabled = true;
    try { await action(); } finally { button.disabled = false; }
  };
  button.reset = () => { button.classList.remove("confirm"); button.textContent = original; };
}

const reloadEditing = () => {
  try { sessionStorage.setItem("hearth-editing", "1"); } catch {}
  location.reload();
};

// --- dashboard icons -------------------------------------------------------------------

const ICON_CDN = "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons";
let iconNames = null;
async function loadIconNames() {
  if (iconNames) return iconNames;
  try {
    const tree = await (await fetch(`${ICON_CDN}/tree.json`)).json();
    iconNames = [...new Set([...(tree.svg || []), ...(tree.png || [])].map((f) => f.replace(/\.(svg|png|webp)$/, "")))];
  } catch {
    iconNames = [];
  }
  return iconNames;
}

const slugOf = (name) => name.toLowerCase().trim().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
const isSlug = (s) => /^[a-z0-9._-]+$/.test(s);

function iconPreview(box, icon, name) {
  box.replaceChildren();
  const mono = document.createElement("span");
  mono.className = "mono";
  mono.textContent = (name || "?").trim().charAt(0).toUpperCase() || "?";
  box.append(mono);
  if (!icon) return;
  const img = document.createElement("img");
  img.alt = "";
  img.referrerPolicy = "no-referrer";
  if (isSlug(icon)) {
    const slug = icon.replace(/\.(svg|png|webp)$/, "");
    img.dataset.fallback = `${ICON_CDN}/png/${slug}.png`;
    img.src = `${ICON_CDN}/svg/${slug}.svg`;
  } else {
    img.src = icon;
  }
  box.append(img);
}

// --- board: edit mode ------------------------------------------------------------------

function startBoardEditing() {
  const board = q("[data-board]");
  if (!board || !q("#app-dialog")) return;

  const setEditing = (on) => {
    document.body.classList.toggle("editing", on);
    qa("[data-edit-toggle]").forEach((b) => b.hasAttribute("aria-pressed") && b.setAttribute("aria-pressed", String(on)));
    qa("[data-app]", board).forEach((a) => (a.draggable = on));
    const search = q("[data-search-input]");
    if (on && search?.value) { search.value = ""; search.dispatchEvent(new Event("input")); }
  };
  qa("[data-edit-toggle]").forEach((b) =>
    b.addEventListener("click", () => setEditing(!document.body.classList.contains("editing"))),
  );
  document.addEventListener("keydown", (e) => {
    const t = e.target;
    const typing = ["INPUT", "TEXTAREA", "SELECT"].includes(t.tagName) || t.closest("dialog[open]");
    if (e.key === "e" && !e.metaKey && !e.ctrlKey && !e.altKey && !typing) {
      setEditing(!document.body.classList.contains("editing"));
    } else if (e.key === "Escape" && !typing && document.body.classList.contains("editing")) {
      setEditing(false);
    }
  });
  try {
    if (sessionStorage.getItem("hearth-editing")) {
      sessionStorage.removeItem("hearth-editing");
      setEditing(true);
    }
  } catch {}

  const appDialog = new AppDialog(q("#app-dialog"));
  const sectionDialog = new SectionDialog(q("#section-dialog"));

  document.addEventListener("click", (e) => {
    const t = e.target;
    const editing = document.body.classList.contains("editing");
    const app = t.closest("[data-app]");
    if (app && editing) {
      e.preventDefault();
      appDialog.open({ id: Number(app.dataset.app) });
    } else if (t.closest("[data-add-app]")) {
      appDialog.open({ sectionId: Number(t.closest("[data-section]").dataset.section) });
    } else if (t.closest("[data-edit-section]")) {
      sectionDialog.open(t.closest("[data-section]"));
    } else if (t.closest("[data-add-section]")) {
      sectionDialog.open(null);
    } else if (t.closest("[data-example]")) {
      send("POST", "/api/example").then(reloadEditing, (err) => toast(err.message));
    }
  });

  startDragAndDrop(board);
}

class AppDialog {
  constructor(dialog) {
    this.dialog = dialog;
    this.form = q("form", dialog);
    this.f = this.form.elements;
    this.preview = q("[data-icon-preview]", dialog);
    this.iconTouched = false;

    q("[data-cancel]", dialog).onclick = () => dialog.close();
    this.form.addEventListener("submit", (e) => { e.preventDefault(); this.save(); });
    this.f.integration.addEventListener("change", () => this.syncFields());
    this.f.ping.addEventListener("change", () => this.syncFields());
    this.f.icon.addEventListener("input", () => { this.iconTouched = true; this.suggest(); this.showIcon(); });
    this.f.icon.addEventListener("focus", () => this.suggest());
    this.f.name.addEventListener("input", () => this.guessIcon());
    this.deleteButton = q("[data-delete]", dialog);
    confirmButton(this.deleteButton, "Click again to delete", async () => {
      try {
        await send("DELETE", `/api/apps/${this.id}`);
        reloadEditing();
      } catch (err) { showError(this.form, err.message); }
    });
  }

  async open({ id = null, sectionId = null }) {
    this.id = id;
    this.form.reset();
    this.deleteButton.reset();
    showError(this.form, "");
    this.f.section_id.replaceChildren(
      ...qa("[data-section]").map((s) => new Option(s.dataset.name, s.dataset.section)),
    );
    let app = { ping: true, section_id: sectionId, has_secret: false };
    if (id) {
      try { app = await send("GET", `/api/apps/${id}`); } catch (err) { toast(err.message); return; }
    }
    for (const key of ["name", "url", "icon", "description", "ping_url", "integration", "integration_url", "username"]) {
      this.f[key].value = app[key] || "";
    }
    this.f.section_id.value = String(app.section_id);
    this.f.ping.checked = !!app.ping;
    this.hasSecret = !!app.has_secret;
    this.iconTouched = !!app.icon;
    q("[data-title]", this.dialog).textContent = id ? `Edit ${app.name}` : "Add app";
    q("[data-submit]", this.dialog).textContent = id ? "Save app" : "Add app";
    this.deleteButton.hidden = !id;
    this.syncFields();
    this.showIcon();
    this.dialog.showModal();
    if (!id) this.f.name.focus();
    loadIconNames();
  }

  syncFields() {
    const opt = this.f.integration.selectedOptions[0];
    const on = !!this.f.integration.value;
    q("[data-integration-only]", this.dialog).hidden = !on;
    const userLabel = on ? opt.dataset.username : "";
    const secretLabel = on ? opt.dataset.secret : "";
    q("[data-username-field]", this.dialog).hidden = !userLabel;
    q("[data-username-label]", this.dialog).textContent = userLabel;
    q("[data-secret-field]", this.dialog).hidden = !secretLabel;
    q("[data-secret-label]", this.dialog).textContent =
      secretLabel + (opt?.dataset.optional === "true" ? " (if it has one)" : "");
    this.f.secret.placeholder = this.hasSecret ? "Saved. Leave empty to keep it" : "";
    q("[data-ping-only]", this.dialog).hidden = !this.f.ping.checked;
  }

  showIcon() {
    iconPreview(this.preview, this.f.icon.value.trim(), this.f.name.value);
  }

  async suggest() {
    const names = await loadIconNames();
    const term = this.f.icon.value.trim().toLowerCase();
    if (!term || !isSlug(term)) { q("#icon-names").replaceChildren(); return; }
    const starts = names.filter((n) => n.startsWith(term));
    const has = names.filter((n) => !n.startsWith(term) && n.includes(term));
    q("#icon-names").replaceChildren(...[...starts, ...has].slice(0, 40).map((n) => new Option(n)));
  }

  /** While the icon field hasn't been touched, pick the dashboard icon matching the name. */
  async guessIcon() {
    if (!this.iconTouched) {
      const names = await loadIconNames();
      const slug = slugOf(this.f.name.value);
      this.f.icon.value = names.includes(slug) ? slug : "";
      // Offer the matching integration too, when there is one.
      if (!this.id && !this.f.integration.value && [...this.f.integration.options].some((o) => o.value === slug)) {
        this.f.integration.value = slug;
        this.syncFields();
      }
    }
    this.showIcon();
  }

  async save() {
    const f = this.f;
    const body = {
      section_id: Number(f.section_id.value),
      name: f.name.value,
      url: f.url.value,
      icon: f.icon.value,
      description: f.description.value,
      ping: f.ping.checked,
      ping_url: f.ping_url.value,
      integration: f.integration.value,
      integration_url: f.integration_url.value,
      username: f.username.value,
      secret: f.secret.value,
    };
    const submit = q("[data-submit]", this.dialog);
    submit.disabled = true;
    try {
      await send(this.id ? "PUT" : "POST", this.id ? `/api/apps/${this.id}` : "/api/apps", body);
      reloadEditing();
    } catch (err) {
      showError(this.form, err.message);
      submit.disabled = false;
    }
  }
}

class SectionDialog {
  constructor(dialog) {
    this.dialog = dialog;
    this.form = q("form", dialog);
    q("[data-cancel]", dialog).onclick = () => dialog.close();
    this.form.addEventListener("submit", (e) => { e.preventDefault(); this.save(); });
    this.deleteButton = q("[data-delete]", dialog);
    confirmButton(this.deleteButton, "Delete it and its apps", async () => {
      try {
        await send("DELETE", `/api/sections/${this.id}`);
        reloadEditing();
      } catch (err) { showError(this.form, err.message); }
    });
  }

  open(section) {
    this.id = section ? Number(section.dataset.section) : null;
    this.form.reset();
    this.deleteButton.reset();
    showError(this.form, "");
    const f = this.form.elements;
    if (section) {
      f.name.value = section.dataset.name;
      f.kind.value = section.dataset.kind;
      f.wide.checked = section.dataset.wide === "true";
    }
    q("[data-title]", this.dialog).textContent = section ? `Edit ${section.dataset.name}` : "Add section";
    q("[data-submit]", this.dialog).textContent = section ? "Save section" : "Add section";
    this.deleteButton.hidden = !section;
    this.dialog.showModal();
    f.name.focus();
  }

  async save() {
    const f = this.form.elements;
    const body = { name: f.name.value, kind: f.kind.value, wide: f.wide.checked };
    try {
      await send(this.id ? "PUT" : "POST", this.id ? `/api/sections/${this.id}` : "/api/sections", body);
      reloadEditing();
    } catch (err) {
      showError(this.form, err.message);
    }
  }
}

// --- drag and drop ---------------------------------------------------------------------

function startDragAndDrop(board) {
  let dragging = null; // the app or section being moved
  let kind = null;

  // Sections can only be picked up by their handle.
  board.addEventListener("pointerdown", (e) => {
    if (!document.body.classList.contains("editing")) return;
    const handle = e.target.closest("[data-section-handle]");
    qa("[data-section]", board).forEach((s) => (s.draggable = false));
    if (handle) handle.closest("[data-section]").draggable = true;
  });

  board.addEventListener("dragstart", (e) => {
    if (!document.body.classList.contains("editing")) return;
    const app = e.target.closest?.("[data-app]");
    const section = e.target.matches?.("[data-section]") ? e.target : null;
    dragging = app || section;
    kind = app ? "app" : section ? "section" : null;
    if (!dragging) return;
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData("text/plain", "");
    requestAnimationFrame(() => dragging?.classList.add("dragging"));
  });

  /** The sibling to insert before, given the pointer: items are laid out in reading order. */
  const beforeWhich = (items, x, y) => {
    for (const el of items) {
      const r = el.getBoundingClientRect();
      if (y < r.top) return el;
      if (y <= r.bottom && x < r.left + r.width / 2) return el;
    }
    return null;
  };

  board.addEventListener("dragover", (e) => {
    if (!dragging) return;
    e.preventDefault();
    if (kind === "app") {
      const section = e.target.closest("[data-section]");
      if (!section) return;
      const list = q("[data-apps]", section);
      const items = qa("[data-app]", list).filter((a) => a !== dragging);
      const before = beforeWhich(items, e.clientX, e.clientY) || q("[data-add-app]", list);
      if (dragging.nextElementSibling !== before || dragging.parentElement !== list) list.insertBefore(dragging, before);
      qa(".drop-into", board).forEach((s) => s !== section && s.classList.remove("drop-into"));
      section.classList.add("drop-into");
    } else {
      const items = qa("[data-section]", board).filter((s) => s !== dragging);
      const before = beforeWhich(items, e.clientX, e.clientY) || q("[data-add-section]", board);
      if (dragging.nextElementSibling !== before) board.insertBefore(dragging, before);
    }
  });

  board.addEventListener("drop", (e) => e.preventDefault());

  board.addEventListener("dragend", async () => {
    if (!dragging) return;
    dragging.classList.remove("dragging");
    qa(".drop-into", board).forEach((s) => s.classList.remove("drop-into"));
    qa("[data-section]", board).forEach((s) => (s.draggable = false));
    dragging = null;
    const layout = qa("[data-section]", board).map((s) => ({
      id: Number(s.dataset.section),
      apps: qa("[data-app]", s).map((a) => Number(a.dataset.app)),
    }));
    try {
      await send("POST", "/api/layout", { sections: layout });
    } catch (err) {
      toast(`${err.message} Reloading to show the saved order.`);
      setTimeout(reloadEditing, 1500);
    }
  });
}

// --- settings page ---------------------------------------------------------------------

function startSettings() {
  const form = q("[data-settings-form]");
  if (!form) return;
  const f = form.elements;
  const body = document.body;
  const art = q("[data-scene-art]");

  // Live preview: the page itself is the preview.
  const applyScene = (pick) => {
    for (const prop of ["--tint", "--shade", "--accent", "--ink", "--base"]) {
      body.style.setProperty(prop, pick.style.getPropertyValue(prop));
    }
    const thumb = q("[data-thumb]", pick);
    art.replaceChildren(...[...thumb.children].filter((c) => !c.classList.contains("thumb-empty")).map((c) => c.cloneNode(true)));
  };
  qa("input[name=scene]", form).forEach((r) => r.addEventListener("change", () => applyScene(r.closest(".scene-pick"))));

  qa("input[type=range]", form).forEach((input) => {
    const out = input.nextElementSibling;
    input.addEventListener("input", () => {
      out.textContent = input.value;
      const v = Number(input.value) * Number(input.dataset.scale || 1);
      body.style.setProperty(input.dataset.var, `${v}${input.dataset.unit || ""}`);
    });
  });

  const customPick = q("[data-custom-pick]");
  const customRadio = q("input", customPick);
  const setCustom = (url, select) => {
    const thumb = q("[data-thumb]", customPick);
    qa(".photo", thumb).forEach((p) => p.remove());
    customRadio.disabled = !url;
    if (!url) return;
    const photo = document.createElement("span");
    photo.className = "layer photo";
    photo.style.backgroundImage = `url(${JSON.stringify(url)})`;
    thumb.prepend(photo);
    if (select) { customRadio.checked = true; applyScene(customPick); }
  };
  q("[data-custom-url]").addEventListener("change", (e) => {
    const url = e.target.value.trim();
    setCustom(/^https?:\/\/.+/i.test(url) ? url : "", true);
  });

  q("[data-upload]").addEventListener("change", async (e) => {
    const file = e.target.files[0];
    if (!file) return;
    const data = new FormData();
    data.append("image", file);
    try {
      const saved = await send("POST", "/api/background", data);
      f.custom_background.value = saved.custom_background;
      setCustom(saved.custom_background, true);
      toast("Background uploaded");
    } catch (err) {
      toast(err.message);
    }
    e.target.value = "";
  });

  const engine = q("[data-engine]");
  const syncEngine = () => (q("[data-custom-engine]").hidden = engine.value !== "custom");
  engine.addEventListener("change", syncEngine);
  syncEngine();

  // Place search for the weather
  const place = q("[data-place]");
  const results = q("[data-place-results]");
  let searchTimer;
  place.addEventListener("input", () => {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(async () => {
      const term = place.value.trim();
      if (term.length < 2) { results.hidden = true; return; }
      try {
        const places = await send("GET", `/api/geocode?q=${encodeURIComponent(term)}`);
        results.replaceChildren(...places.map((p) => {
          const b = document.createElement("button");
          b.type = "button";
          b.textContent = p.name;
          b.onclick = () => {
            place.value = p.name;
            f.weather_lat.value = p.lat;
            f.weather_lon.value = p.lon;
            f.weather.checked = true;
            results.hidden = true;
          };
          return b;
        }));
        results.hidden = places.length === 0;
      } catch (err) {
        toast(err.message);
      }
    }, 300);
  });
  document.addEventListener("click", (e) => { if (!e.target.closest(".place")) results.hidden = true; });

  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const s = {};
    for (const el of form.elements) {
      if (!el.name || el.type === "file") continue;
      if (el.type === "radio") { if (el.checked) s[el.name] = el.value; }
      else if (el.type === "checkbox") s[el.name] = el.checked;
      else if (el.type === "range" || el.type === "number" || el.name === "weather_lat" || el.name === "weather_lon") s[el.name] = Number(el.value);
      else s[el.name] = el.value;
    }
    try {
      const saved = await send("PUT", "/api/settings", s);
      showError(form, "");
      document.title = `Settings · ${saved.title}`;
      if (saved.search_engine !== s.search_engine) {
        engine.value = saved.search_engine;
        syncEngine();
        toast("Saved. The custom search address needs %s where the search goes, so DuckDuckGo is used instead.");
      } else {
        toast("Settings saved");
      }
    } catch (err) {
      showError(form, err.message);
    }
  });

  q("[data-export]").addEventListener("click", async () => {
    try {
      const res = await fetch("/api/export", { headers: { "X-Hearth": "1" } });
      if (!res.ok) throw new Error("Hearth couldn't build the backup.");
      const a = document.createElement("a");
      a.href = URL.createObjectURL(await res.blob());
      a.download = `hearth-board-${new Date().toISOString().slice(0, 10)}.json`;
      a.click();
      URL.revokeObjectURL(a.href);
    } catch (err) {
      toast(err.message);
    }
  });

  q("[data-import]").addEventListener("change", async (e) => {
    const file = e.target.files[0];
    if (!file) return;
    try {
      let backup;
      try { backup = JSON.parse(await file.text()); } catch { throw new Error("That file isn't a Hearth backup."); }
      await send("POST", "/api/import", backup);
      toast("Board restored");
      setTimeout(() => (location.href = "/"), 900);
    } catch (err) {
      toast(err.message);
    }
    e.target.value = "";
  });
}

startBoardEditing();
startSettings();
