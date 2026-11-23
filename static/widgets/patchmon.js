// The "patchmon" widget: patch compliance ring, severity-colored host stats and the OS
// spread. Ported from Homarr's patchmon widget (stat-colors.ts, layout-utils.ts, component).
{
  const STATS = [
    ["showTotalHosts", "totalHosts", "Total hosts"],
    ["showHostsNeedingUpdates", "hostsNeedingUpdates", "Needs updates"],
    ["showSecurityUpdates", "securityUpdates", "Security updates"],
    ["showUpToDateHosts", "upToDateHosts", "Up-to-date hosts"],
    ["showHostsWithSecurityUpdates", "hostsWithSecurityUpdates", "Hosts with security updates"],
    ["showRecentUpdates24h", "recentUpdates24h", "Updates (24h)"],
    ["showTotalOutdatedPackages", "totalOutdatedPackages", "Outdated packages"],
    ["showTotalRepos", "totalRepos", "Repositories"],
  ];

  const PRESETS = {
    hostsNeedingUpdates: { direction: "lower", mode: "absolute", warningAt: 1, criticalAt: 5 },
    securityUpdates: { direction: "lower", mode: "absolute", warningAt: 1, criticalAt: 10 },
    hostsWithSecurityUpdates: { direction: "lower", mode: "absolute", warningAt: 1, criticalAt: 1, skipYellow: true },
    upToDateHosts: { direction: "higher", mode: "percent", warningAt: 90, criticalAt: 90 },
    totalOutdatedPackages: { direction: "lower", mode: "absolute", warningAt: 1, criticalAt: 50 },
  };

  const COLORS = { green: "#6ff0b6", yellow: "#ffd166", red: "#ff7d8c", neutral: null };
  const OS_COLORS = ["#7aa2ff", "#6ff0b6", "#ffd166", "#c792ea", "#ff9f5a", "#5ad1e6", "#ff7d8c", "#a3be8c", "#f78fb3", "#b0b8c8"];

  const clamp = (v, mode) => (mode === "percent" ? Math.min(100, Math.max(0, Math.trunc(v))) : v);

  function rule(key, o) {
    const preset = PRESETS[key];
    if (!o.useCustomThresholds) return preset;
    const mode = o[key + "ThresholdMode"] || preset.mode;
    const warningAt = clamp(Number(o[key + "WarningAt"] ?? preset.warningAt), mode);
    const criticalAt = clamp(Number(o[key + "CriticalAt"] ?? preset.criticalAt), mode);
    return { direction: preset.direction, mode, warningAt, criticalAt, skipYellow: preset.skipYellow && warningAt === criticalAt };
  }

  /** Homarr's resolveStatColor: green, yellow, red or neutral. */
  function severity(key, value, total, o) {
    if (!o.enableThresholdColors || !PRESETS[key]) return "neutral";
    const r = rule(key, o);
    let cmp = value;
    if (r.mode === "percent") cmp = total <= 0 ? (r.direction === "higher" ? 100 : value > 0 ? 100 : 0) : (value / total) * 100;
    if (r.direction === "higher") {
      if (total > 0 && value >= total) return "green";
      if (cmp >= r.warningAt) return "green";
      if (r.skipYellow || cmp < r.criticalAt) return "red";
      return "yellow";
    }
    if (cmp < r.warningAt) return "green";
    if (r.skipYellow || cmp >= r.criticalAt) return "red";
    return "yellow";
  }

  const arc = (pct, color, size, label) => {
    const r = 15.9155, d = Math.max(0, Math.min(100, pct));
    return Hearth.h("div.pm-ring", { style: { width: size + "px", height: size + "px" } },
      Hearth.h("span", { html: `<svg viewBox="0 0 36 36"><circle cx="18" cy="18" r="${r}" fill="none" stroke="rgb(255 255 255 / 0.12)" stroke-width="3.2"/>` +
        `<circle cx="18" cy="18" r="${r}" fill="none" stroke="${color}" stroke-width="3.2" stroke-linecap="round" stroke-dasharray="${d} ${100 - d}" transform="rotate(-90 18 18)"/></svg>` }),
      label);
  };

  const donut = (entries, size) => {
    const total = entries.reduce((s, e) => s + e.count, 0) || 1;
    let at = 0;
    const r = 15.9155;
    const parts = entries.map((e, i) => {
      const d = (e.count / total) * 100;
      const c = `<circle cx="18" cy="18" r="${r}" fill="none" stroke="${OS_COLORS[i % OS_COLORS.length]}" stroke-width="5" stroke-dasharray="${d} ${100 - d}" stroke-dashoffset="${-at}" transform="rotate(-90 18 18)"/>`;
      at += d;
      return c;
    });
    return Hearth.h("span.pm-donut", { style: { width: size + "px", height: size + "px" }, html: `<svg viewBox="0 0 36 36">${parts.join("")}</svg>` });
  };

  Hearth.widget("patchmon", {
    render(ctx) {
      const { h, num } = Hearth;
      const { pending, note, needsIntegrations } = Hearth.W;
      if (needsIntegrations(ctx) || pending(ctx)) return;
      const r = (ctx.data || [])[0];
      if (!r) return;
      if (r.error) { Hearth.W.put(ctx.el, note(r.error, "error")); return; }
      const o = ctx.options;
      const s = r.data;
      const total = s.totalHosts;

      let hero = null;
      if (o.showComplianceHero) {
        const pct = total > 0 ? Math.round((s.upToDateHosts / total) * 100) : 100;
        const sev = severity("upToDateHosts", s.upToDateHosts, total, o);
        const color = COLORS[sev] || "var(--accent)";
        hero = h("div.pm-hero",
          arc(pct, color, ctx.item.h >= 2 ? 84 : 58, h("b", `${pct}%`)),
          ctx.item.w >= 2 ? h("div", h("span", "Patch compliance"), h("small", `${num(s.upToDateHosts)} / ${num(total)} hosts up to date`)) : null);
      }

      const cells = STATS.filter(([opt]) => o[opt]).map(([, key, label]) => {
        const sev = severity(key, s[key], total, o);
        return h("div.pm-stat." + sev, { style: COLORS[sev] ? { "--c": COLORS[sev] } : null }, h("b", num(s[key])), h("span", label));
      });

      let os = null;
      if (o.showOsDistribution && s.osDistribution.length) {
        const limit = Number(o.osDistributionLimit) || 0;
        const entries = limit > 0 ? s.osDistribution.slice(0, limit) : s.osDistribution;
        const label = (e) => (o.showOsVersion && e.osVersion ? `${e.name} ${e.osVersion}` : e.name);
        const max = Math.max(...entries.map((e) => e.count), 1);
        os = h("div.pm-os", h("small.pm-os-title", "OS distribution"),
          o.osDisplayMode === "donut"
            ? h("div.pm-os-donut", donut(entries, 72), h("ul.pm-legend", entries.map((e, i) => h("li", h("i", { style: { background: OS_COLORS[i % OS_COLORS.length] } }), h("span", { title: label(e) }, label(e)), h("b", num(e.count))))))
            : h("ul.pm-bars", entries.map((e, i) => h("li",
              h("span", { title: label(e) }, label(e)), h("b", num(e.count)),
              h("span.pm-bar", h("i", { style: { width: `${(e.count / max) * 100}%`, background: OS_COLORS[i % OS_COLORS.length] } }))))));
      }

      const updated = s.lastUpdated ? h("small.pm-updated", `Updated ${Hearth.ago(s.lastUpdated)}`) : null;
      Hearth.W.put(ctx.el, h("div.patchmon", hero, cells.length ? h("div.pm-stats", cells) : null, os, updated));
    },
  });
}
