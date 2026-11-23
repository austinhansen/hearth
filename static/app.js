// Hearth: the live parts of the board. Clock, search and filter, status lights,
// integration stats, weather and server meters. No framework; every piece is optional and
// only starts if its element is on the page.
"use strict";

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];

/** Run `fn` now and every `ms`, but only while the tab is visible. */
function every(ms, fn) {
  let timer = null;
  const tick = async () => {
    clearTimeout(timer);
    try { await fn(); } catch (e) { console.debug("hearth:", e); }
    timer = setTimeout(tick, ms);
  };
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) clearTimeout(timer);
    else tick();
  });
  tick();
}

async function getJSON(url) {
  const res = await fetch(url, { headers: { Accept: "application/json" }, cache: "no-store" });
  const body = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(body.error || `HTTP ${res.status}`);
  return body;
}

// --- icons: fall back from SVG to PNG to the monogram ------------------------------------

document.addEventListener("error", (e) => {
  const img = e.target;
  if (!(img instanceof HTMLImageElement) || !img.closest(".icon")) return;
  if (img.dataset.fallback) {
    const next = img.dataset.fallback;
    img.dataset.fallback = "";
    img.src = next;
  } else {
    img.classList.add("broken");
  }
}, true);

// --- clock and greeting ----------------------------------------------------------------

function startClock() {
  const time = $("[data-clock]");
  if (!time) return;
  const date = $("[data-date]");
  const greeting = $("[data-greeting]");
  const h24 = time.dataset["24h"] === "true";
  const dateFmt = new Intl.DateTimeFormat(undefined, { weekday: "long", day: "numeric", month: "long" });

  const render = () => {
    const now = new Date();
    const h = now.getHours();
    const m = String(now.getMinutes()).padStart(2, "0");
    if (h24) {
      time.textContent = `${String(h).padStart(2, "0")}:${m}`;
    } else {
      time.innerHTML = "";
      time.append(`${h % 12 || 12}:${m}`);
      const ampm = document.createElement("span");
      ampm.className = "ampm";
      ampm.textContent = h < 12 ? "am" : "pm";
      time.append(ampm);
    }
    time.dateTime = now.toISOString();
    date.textContent = dateFmt.format(now);
    if (greeting) {
      const part = h < 5 ? "Good night" : h < 12 ? "Good morning" : h < 18 ? "Good afternoon" : "Good evening";
      const name = greeting.dataset.name;
      greeting.textContent = name ? `${part}, ${name}` : part;
    }
  };
  render();
  // Tick on the minute boundary, then every minute.
  setTimeout(() => { render(); setInterval(render, 60_000); }, 60_000 - (Date.now() % 60_000) + 50);
}

// --- search and filter -----------------------------------------------------------------

function startSearch() {
  const form = $("[data-search]");
  if (!form) return;
  const input = $("[data-search-input]", form);
  const template = form.dataset.template;
  const noMatch = $("[data-no-match]");
  const board = $("[data-board]");

  const filter = () => {
    const q = input.value.trim().toLowerCase();
    const on = q.length > 0 && !document.body.classList.contains("editing");
    board.classList.toggle("filtering", on);
    let shown = 0;
    for (const section of $$("[data-section]", board)) {
      let any = false;
      for (const app of $$("[data-app]", section)) {
        const hit = !on || app.dataset.filter.includes(q) || section.dataset.name.toLowerCase().includes(q);
        app.classList.toggle("miss", !hit);
        if (hit) any = true;
      }
      section.classList.toggle("empty-match", !any);
      if (any) shown++;
    }
    noMatch.hidden = !on || shown > 0;
  };

  input.addEventListener("input", filter);
  input.addEventListener("keydown", (e) => {
    if (e.key === "Escape") { input.value = ""; filter(); input.blur(); }
  });
  form.addEventListener("submit", (e) => {
    e.preventDefault();
    const q = input.value.trim();
    if (!q) return;
    // A single visible match opens that app instead of searching the web.
    const hits = $$("[data-app]:not(.miss)", board);
    if (board.classList.contains("filtering") && hits.length === 1 && hits[0].getAttribute("href") !== "#") {
      hits[0].click();
      return;
    }
    const url = template.replace("%s", encodeURIComponent(q));
    if ($("[data-page]").dataset.newTab === "true") window.open(url, "_blank", "noopener");
    else location.href = url;
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "/" && !e.ctrlKey && !e.metaKey && !isTyping(e)) {
      e.preventDefault();
      input.focus();
    }
  });
}

function isTyping(e) {
  const t = e.target;
  return t.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(t.tagName) || !!t.closest("dialog[open]");
}

// --- status lights ---------------------------------------------------------------------

function startStatus() {
  if (!$("[data-dot]")) return;
  every(15_000, async () => {
    const results = await getJSON("/api/status");
    for (const dot of $$("[data-dot]")) {
      const id = dot.closest("[data-app]").dataset.app;
      const r = results[id];
      dot.classList.toggle("up", !!r && r.up);
      dot.classList.toggle("down", !!r && !r.up);
      const label = !r ? "Checking" : r.up ? `Up, answered in ${r.ms} ms` : `Down: ${r.error || `error ${r.code}`}`;
      dot.title = label;
      dot.firstElementChild.textContent = label;
    }
  });
}

// --- integration stats -----------------------------------------------------------------

function renderStats(box, reading) {
  box.replaceChildren();
  if (reading.state !== "ok") {
    const p = document.createElement("span");
    p.className = "problem";
    p.textContent = reading.message;
    box.append(p);
    return;
  }
  for (const s of reading.stats) {
    const el = document.createElement("span");
    el.className = "stat";
    if (s.value.length > 9) el.classList.add("text");
    const b = document.createElement("b");
    b.textContent = s.value;
    b.title = s.value;
    const label = document.createElement("span");
    label.textContent = s.label;
    el.append(b, label);
    box.append(el);
  }
}

function startStats() {
  const boxes = $$("[data-stats]");
  if (!boxes.length) return;
  every(30_000, () =>
    Promise.all(boxes.map(async (box) => {
      const id = box.closest("[data-app]").dataset.app;
      try {
        renderStats(box, await getJSON(`/api/integrations/${id}`));
      } catch (e) {
        renderStats(box, { state: "error", message: e.message });
      }
    })),
  );
}

// --- weather ---------------------------------------------------------------------------

const WX = {
  sun: '<circle cx="12" cy="12" r="4.2"/><path d="M12 2.5v2.2M12 19.3v2.2M2.5 12h2.2M19.3 12h2.2M5.3 5.3l1.6 1.6M17.1 17.1l1.6 1.6M5.3 18.7l1.6-1.6M17.1 6.9l1.6-1.6"/>',
  moon: '<path d="M19.5 14.6A7.8 7.8 0 0 1 9.4 4.5a7.8 7.8 0 1 0 10.1 10.1z"/>',
  cloud: '<path d="M7 18.5h10a4 4 0 0 0 .4-8 6 6 0 0 0-11.6 1.6A3.3 3.3 0 0 0 7 18.5z"/>',
  part: '<path d="M8.5 3.5v1.6M3.6 8.4h1.6M5.1 5l1.1 1.1M12.4 5l-1.1 1.1"/><path d="M5.4 11a3.6 3.6 0 0 1 6.4-3"/><path d="M9 20h8.5a3.5 3.5 0 0 0 .3-7 5 5 0 0 0-9.7 1.4A2.9 2.9 0 0 0 9 20z"/>',
  rain: '<path d="M7 15h10a4 4 0 0 0 .4-8 6 6 0 0 0-11.6 1.6A3.3 3.3 0 0 0 7 15z"/><path d="M8.5 18l-1 2.5M12.5 18l-1 2.5M16.5 18l-1 2.5"/>',
  snow: '<path d="M7 15h10a4 4 0 0 0 .4-8 6 6 0 0 0-11.6 1.6A3.3 3.3 0 0 0 7 15z"/><path d="M8 19h.01M12 21h.01M16 19h.01M10 18.5h.01M14 20.5h.01"/>',
  storm: '<path d="M7 15h10a4 4 0 0 0 .4-8 6 6 0 0 0-11.6 1.6A3.3 3.3 0 0 0 7 15z"/><path d="M12.5 15l-2 3.5h3l-2 3.5"/>',
  fog: '<path d="M4 9h16M6 13h12M4 17h16"/>',
};

function wxIcon(code, day) {
  if (code === 0 || code === 1) return day ? WX.sun : WX.moon;
  if (code === 2) return WX.part;
  if (code === 3) return WX.cloud;
  if (code === 45 || code === 48) return WX.fog;
  if ((code >= 71 && code <= 77) || code === 85 || code === 86) return WX.snow;
  if (code >= 95) return WX.storm;
  if (code >= 51) return WX.rain;
  return WX.cloud;
}

function startWeather() {
  const box = $("[data-weather]");
  if (!box) return;
  every(10 * 60_000, async () => {
    const w = await getJSON("/api/weather");
    $("[data-wx-icon]", box).innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true">${wxIcon(w.code, w.day)}</svg>`;
    $("[data-wx-temp]", box).textContent = `${Math.round(w.temp)}${w.unit}`;
    const where = w.place ? w.place.split(",")[0] : "";
    $("[data-wx-meta]", box).textContent = `${w.summary}, ${Math.round(w.high)}° / ${Math.round(w.low)}°`;
    box.title = `${where ? `${where}: ` : ""}feels like ${Math.round(w.feels)}${w.unit}`;
    box.hidden = false;
  });
}

// --- server meters ---------------------------------------------------------------------

function bytes(n) {
  const units = ["B", "KB", "MB", "GB", "TB", "PB"];
  let i = 0;
  while (n >= 1024 && i < units.length - 1) { n /= 1024; i++; }
  return `${n >= 100 || i === 0 ? Math.round(n) : n.toFixed(1)} ${units[i]}`;
}

function startSystem() {
  const box = $("[data-system]");
  if (!box) return;
  const set = (name, pct, title) => {
    const m = $(`[data-meter="${name}"]`, box);
    const p = Math.max(0, Math.min(100, pct || 0));
    $(".meter-value", m).textContent = `${Math.round(p)}%`;
    $(".meter-bar i", m).style.width = `${p}%`;
    m.classList.toggle("hot", p >= 90);
    m.title = title;
  };
  every(5_000, async () => {
    const r = await getJSON("/api/system");
    set("cpu", r.cpu, `Load ${r.load.toFixed(2)}, up ${Math.floor(r.uptime / 86400)} days`);
    set("mem", (r.mem_used / r.mem_total) * 100, `${bytes(r.mem_used)} of ${bytes(r.mem_total)}`);
    const disk = $('[data-meter="disk"]', box);
    disk.hidden = !r.disk_total;
    if (r.disk_total) set("disk", (r.disk_used / r.disk_total) * 100, `${bytes(r.disk_used)} of ${bytes(r.disk_total)} used`);
    box.hidden = false;
  });
}

startClock();
startSearch();
startStatus();
startStats();
startWeather();
startSystem();
