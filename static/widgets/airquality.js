// The "airQuality" widget: AQI, UV, pollutants and pollen (Open-Meteo), like Homarr's.
Hearth.widget("airQuality", {
  render(ctx) {
    const { h, icon } = Hearth;
    const { pending, note, sized } = Hearth.W;
    if (pending(ctx)) return;
    sized(ctx);
    const o = ctx.options;
    const d = ctx.data;
    if (!d || !d.current) return Hearth.W.put(ctx.el, note("No air quality reading for this place."));

    const standard = o.aqiStandard !== "auto" ? o.aqiStandard : (() => {
      try { return new Intl.Locale(navigator.language).maximize().region === "US" ? "us" : "european"; } catch { return "european"; }
    })();
    const aqiOf = (p) => (standard === "us" ? p.usAqi : p.europeanAqi);
    const category = (v) => {
      if (v === null || v === undefined) return "unknown";
      if (standard === "us") return v <= 50 ? "good" : v <= 100 ? "moderate" : v <= 150 ? "unhealthySensitive" : v <= 200 ? "unhealthy" : v <= 300 ? "veryUnhealthy" : "hazardous";
      return v <= 20 ? "good" : v <= 40 ? "fair" : v <= 60 ? "moderate" : v <= 80 ? "poor" : v <= 100 ? "veryPoor" : "extremelyPoor";
    };
    const CAT = { good: "Good", fair: "Fair", moderate: "Moderate", unhealthySensitive: "Unhealthy for sensitive groups", unhealthy: "Unhealthy", poor: "Poor", veryPoor: "Very poor", veryUnhealthy: "Very unhealthy", extremelyPoor: "Extremely poor", hazardous: "Hazardous", unknown: "No AQI reading" };
    const uvCat = (v) => (v === null ? "No reading" : v < 3 ? "Low" : v < 6 ? "Moderate" : v < 8 ? "High" : v < 11 ? "Very high" : "Extreme");
    const POLLUTANT = { pm2_5: "PM2.5", pm10: "PM10", ozone: "Ozone", nitrogenDioxide: "Nitrogen dioxide", sulphurDioxide: "Sulphur dioxide", carbonMonoxide: "Carbon monoxide" };
    const POLLEN = { alder: "Alder", birch: "Birch", grass: "Grass", mugwort: "Mugwort", olive: "Olive", ragweed: "Ragweed" };
    const fmt0 = (v) => (v === null || v === undefined ? "—" : Math.round(v).toLocaleString());
    const fmt1 = (v) => (v === null || v === undefined ? "—" : (Math.round(v * 10) / 10).toLocaleString());
    const conc = (v) => `${fmt1(v)} µg/m³`;
    const grains = (v) => `${fmt1(v)} grains/m³`;
    const highest = (obj) => Object.entries(obj).filter(([, v]) => v !== null).reduce((a, [k, v]) => (!a || v > a.value ? { key: k, value: v } : a), null);

    const cur = d.current;
    const value = aqiOf(cur);
    const cat = category(value);
    const dominant = highest(standard === "us" ? cur.usSubIndices : cur.europeanSubIndices);
    const pollen = highest(cur.pollen);
    const metric = (label, val) => h("div.aq-metric", h("small", label), h("b", val));
    const { w, h: rows } = ctx.item;
    const tiny = w <= 1 && rows <= 1;
    const nowMs = Date.parse(cur.observedAt);
    const upcoming = (n) => d.hourly.filter((p) => Date.parse(p.observedAt) >= nowMs).slice(0, n);

    const spark = (values, cls) => {
      if (values.length < 2) return null;
      const min = Math.min(...values), max = Math.max(...values), span = max - min || 1;
      const path = values.map((v, i) => `${i ? "L" : "M"}${((i / (values.length - 1)) * 100).toFixed(2)},${(30 - ((v - min) / span) * 26).toFixed(2)}`).join(" ");
      return h("div.aq-spark." + cls, { html: `<svg viewBox="0 0 100 32" preserveAspectRatio="none" aria-hidden="true"><path d="${path}"/></svg>` });
    };

    const head = h("div.aq-head",
      h("span.aq-value.cat-" + cat, fmt0(value)),
      h("div.aq-label", h("b", CAT[cat]), !tiny && w >= 3 && d.place ? h("small", icon("globe"), String(d.place).split(",")[0]) : null));

    // Large tiles get Homarr's advanced view: pollutants, pollen and the 7-day maximums.
    if (w >= 4 && rows >= 3) {
      const days = d.daily.map((day) => {
        const v = standard === "us" ? day.usAqiMax : day.europeanAqiMax;
        return h("div.aq-day",
          h("small", new Date(day.date + "T12:00").toLocaleDateString(undefined, { weekday: "short" })),
          h("b.cat-" + category(v), fmt0(v)),
          o.showUv ? h("small", `UV ${fmt1(day.uvIndexMax)}`) : null);
      });
      Hearth.W.put(ctx.el, h("div.aq.aq-advanced",
        h("div.aq-top", head, h("small.aq-time", `Updated at ${new Date(cur.observedAt).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}`)),
        h("div.aq-grid",
          metric("AQI", fmt0(value)),
          o.showUv ? metric("UV index", `${fmt1(cur.uvIndex)} · ${uvCat(cur.uvIndex)}`) : null,
          o.showPollutants ? [metric(POLLUTANT.pm2_5, conc(cur.pollutants.pm2_5)), metric(POLLUTANT.pm10, conc(cur.pollutants.pm10))] : null),
        h("section.aq-section", h("h4", "Next 24 hours"), spark(upcoming(24).map(aqiOf).filter((v) => v !== null), "cat-" + cat) || note("No forecast data available.")),
        o.showPollutants ? h("section.aq-section", h("h4", "Pollutant concentrations"),
          h("div.aq-grid", Object.keys(POLLUTANT).map((k) => metric(POLLUTANT[k], conc(cur.pollutants[k]))))) : null,
        o.showPollen && Object.values(cur.pollen).some((v) => v !== null) ? h("section.aq-section", h("h4", "Pollen concentrations"),
          h("div.aq-grid", Object.keys(POLLEN).filter((k) => cur.pollen[k] !== null).map((k) => metric(POLLEN[k], grains(cur.pollen[k]))))) : null,
        h("section.aq-section", h("h4", "7-day maximum forecast"), h("div.aq-days", days))));
      return;
    }

    const lines = [];
    if (!tiny) {
      lines.push(h("div.aq-row",
        o.showUv ? metric("UV index", `${fmt1(cur.uvIndex)} · ${uvCat(cur.uvIndex)}`) : null,
        o.showPollutants && dominant ? metric("Dominant pollutant", POLLUTANT[dominant.key]) : null));
      if (w >= 3 && rows >= 2) {
        lines.push(h("div.aq-row",
          o.showPollutants ? [metric(POLLUTANT.pm2_5, conc(cur.pollutants.pm2_5)), metric(POLLUTANT.pm10, conc(cur.pollutants.pm10))] : null,
          o.showPollen && pollen ? metric("Highest pollen", `${POLLEN[pollen.key]} · ${grains(pollen.value)}`) : null));
        lines.push(spark(upcoming(6).map(aqiOf).filter((v) => v !== null), "cat-" + cat));
      }
    }
    Hearth.W.put(ctx.el, h("div.aq.aq-compact" + (tiny ? ".tiny" : ""), head, lines));
  },
});
