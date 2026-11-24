---
name: Hearth
description: Frosted glass over painted scenes; every colour comes from the scene behind it.
colors:
  accent: "#ffb48c"
  ink: "#fcf2ee"
  ink-2: "color-mix(in srgb, #fcf2ee 78%, transparent)"
  ink-3: "color-mix(in srgb, #fcf2ee 62%, transparent)"
  base: "#1b1434"
  glass-tint: "#28163c"
  shade: "#160822"
  edge: "rgb(255 255 255 / 0.13)"
  well: "rgb(0 0 0 / 0.2)"
  field: "rgb(0 0 0 / 0.24)"
  up: "#6ff0b6"
  down: "#ff7d8c"
  down-text: "#ffc2ca"
  warn-text: "#ffd59c"
  series-blue: "#7fb4ff"
  series-red: "#ff8f9c"
  series-green: "#77e0a8"
  series-yellow: "#ffd76e"
  series-violet: "#b99bff"
  series-orange: "#ffad72"
typography:
  display:
    fontFamily: "Bricolage Grotesque, ui-sans-serif, system-ui, sans-serif"
    fontSize: "clamp(34px, 5vw, 50px)"
    fontWeight: 300
    lineHeight: 1.05
    letterSpacing: "-0.02em"
    fontVariation: "\"opsz\" 144"
  figure:
    fontFamily: "Bricolage Grotesque, ui-sans-serif, system-ui, sans-serif"
    fontSize: "clamp(30px, 4.6vw, 64px)"
    fontWeight: 300
    lineHeight: 1
    letterSpacing: "-0.03em"
    fontFeature: "\"lnum\", \"tnum\""
    fontVariation: "\"opsz\" 144"
  headline:
    fontFamily: "Bricolage Grotesque, ui-sans-serif, system-ui, sans-serif"
    fontSize: "clamp(26px, 3.2vw, 38px)"
    fontWeight: 400
    lineHeight: 1.1
    letterSpacing: "-0.015em"
    fontVariation: "\"opsz\" 96"
  title:
    fontFamily: "Bricolage Grotesque, ui-sans-serif, system-ui, sans-serif"
    fontSize: "25px"
    fontWeight: 400
    lineHeight: 1.2
    fontVariation: "\"opsz\" 72"
  body:
    fontFamily: "Inter, ui-sans-serif, system-ui, -apple-system, Segoe UI, sans-serif"
    fontSize: "15px"
    fontWeight: 400
    lineHeight: 1.5
    fontFeature: "\"cv11\", \"ss01\""
  control:
    fontFamily: "Inter, ui-sans-serif, system-ui, sans-serif"
    fontSize: "14.5px"
    fontWeight: 550
    lineHeight: 1.5
  label:
    fontFamily: "Inter, ui-sans-serif, system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 600
    lineHeight: 1.4
  caption:
    fontFamily: "Inter, ui-sans-serif, system-ui, sans-serif"
    fontSize: "12.5px"
    fontWeight: 400
    lineHeight: 1.4
  mono:
    fontFamily: "ui-monospace, SFMono-Regular, Menlo, monospace"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: 1.5
rounded:
  pill: "8px"
  inner: "10px"
  control: "11px"
  tile: "14px"
  item: "15px"
  card: "16px"
  panel: "22px"
  full: "999px"
spacing:
  xxs: "4px"
  xs: "6px"
  sm: "8px"
  md: "12px"
  lg: "16px"
  xl: "24px"
components:
  button:
    backgroundColor: "rgb(255 255 255 / 0.08)"
    textColor: "{colors.ink}"
    typography: "{typography.control}"
    rounded: "{rounded.control}"
    padding: "8px 16px"
    height: "40px"
  button-hover:
    backgroundColor: "rgb(255 255 255 / 0.15)"
  button-primary:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.base}"
    typography: "{typography.control}"
    rounded: "{rounded.control}"
    padding: "8px 16px"
    height: "40px"
  button-primary-hover:
    backgroundColor: "color-mix(in srgb, #ffb48c 86%, white)"
  button-danger:
    backgroundColor: "color-mix(in srgb, #ff7d8c 12%, transparent)"
    textColor: "{colors.down-text}"
    rounded: "{rounded.control}"
    padding: "8px 16px"
  button-danger-confirm:
    backgroundColor: "{colors.down}"
    textColor: "#2a0610"
  button-small:
    typography: "{typography.control}"
    padding: "5px 12px"
    height: "32px"
  icon-button:
    backgroundColor: "rgb(255 255 255 / 0.06)"
    textColor: "{colors.ink}"
    rounded: "{rounded.full}"
    size: "40px"
  icon-button-pressed:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.base}"
  input:
    backgroundColor: "{colors.field}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "9px 12px"
    height: "42px"
  item:
    backgroundColor: "{colors.glass-tint}"
    textColor: "{colors.ink}"
    rounded: "{rounded.item}"
    padding: "12px 14px"
  sheet:
    backgroundColor: "{colors.glass-tint}"
    textColor: "{colors.ink}"
    rounded: "{rounded.panel}"
    width: "580px"
  nav-item:
    textColor: "{colors.ink}"
    typography: "{typography.control}"
    rounded: "{rounded.control}"
    padding: "9px 12px"
  nav-item-active:
    backgroundColor: "rgb(255 255 255 / 0.14)"
  tab:
    textColor: "{colors.ink-2}"
    rounded: "{rounded.inner}"
    padding: "8px 14px"
  tab-active:
    backgroundColor: "rgb(255 255 255 / 0.14)"
    textColor: "{colors.ink}"
  stat-cell:
    backgroundColor: "{colors.well}"
    rounded: "{rounded.pill}"
    padding: "8px 6px 7px"
  toast:
    backgroundColor: "{colors.glass-tint}"
    rounded: "{rounded.full}"
    padding: "11px 18px"
---

# Design System: Hearth

## Overview

**Creative North Star: "Glass by the Fire"**

A Hearth board is a window. Behind it is a living scene: a painted landscape, a photograph or a painting. In front of it are warm, frosted panes that hold the apps and widgets. The scene sets the mood, and the interface takes its colour from whatever is behind it. Change the scene and the whole board changes with it: the glass tint, the shadows, the accent and the text colour all come from the scene. Nothing in the interface has a fixed brand colour.

The board is something people open many times a day, so it stays calm. The density is that of a start page, not a monitoring tool: generous tiles, one material, and a few large figures in the board's display font (the time, the temperature, a countdown) set against quiet Inter detail. Motion lives in the scene, which drifts slowly. The interface itself barely moves, and when it does it is brief and soft.

The design is always dark, because the scene is always behind it. Contrast comes from light ink on tinted glass, not from fixed greys. Hearth must never drift towards gamer-style RGB neon: saturated glows, gradients on everything, or glowing outlines.

**Key Characteristics:**
- One material: frosted glass, tinted by the scene, with a 1px light edge and a top highlight.
- The scene owns the palette and the glass. Each scene's colours (tint, shade, accent, ink, base) drive every colour, and its glass defaults (frost, tint, dim, backdrop brightness) are measured so text stays readable on it.
- A display font for names and big numbers, chosen per board (Bricolage Grotesque by default), and Inter for everything read at small size.
- Soft, rounded geometry: 11px controls, 15px items, 22px panels, round icon buttons.
- Fixed colours exist only for meaning: up, down, warnings and data series.
- Slow ambient motion in the scene, short quiet motion in the interface, and none at all with reduced motion.

## Colors

The palette is borrowed, not owned: each scene supplies its own five colours, and the values in the frontmatter are those of **Dusk**, the default scene.

### Primary
- **Ember Peach** (`accent`, Dusk value): the one voice of colour in the interface. Used for primary buttons, pressed icon buttons, focus rings, today's date on the calendar, meters, weather and widget icons, links in notes, and the selected-scene ring. Every scene brings its own accent (Aurora's is mint `#62f0b4`, Ember's is orange `#ff9d5e`), and a board may override it.

### Neutral
- **Firelit Paper** (`ink`): main text. A warm, near-white tint of each scene's light.
- **Softened Ink** (`ink-2`, 78%): secondary text such as labels, item titles, meta lines and descriptions. It measures 5:1 or better on every built-in scene's default glass.
- **Faint Ink** (`ink-3`, 62%): tertiary text such as captions, timestamps, placeholders and keyboard hints. It is about 4:1 on the brightest photo scenes, so keep it for text that can afford to recede.
- **Night Base** (`base`): the scene's darkest colour. It is painted before the scene loads, used as text on accent fills, and set as the browser's theme colour.
- **Pane Tint** (`glass-tint`): the colour of the glass, laid over the blurred scene at the scene's glass opacity (22% on painted scenes, 30% on photos) unless the board sets its own.
- **Deep Shade** (`shade`): the scene's shadow colour, used for drop shadows, dialog backdrops and text shadows over the scene.
- **Edge Light** (`edge`): the 1px white border on all glass and controls.
- **Well** (`well`) and **Field** (`field`): dark wells for nested surfaces (forecast days, stat cells, download rows, code) and for text inputs.

### Status and data
- **Up Mint** (`up`) and **Down Rose** (`down`): the only fixed meaning colours. They mark status lights, meters and test results, and they never change with the scene.
- **Down text** (`down-text`) and **Warn text** (`warn-text`): light tints for error and warning copy, readable on glass.
- **Series colours** (`series-*`): six soft pastels used for calendar event dots and other categorical data. UV levels and DNS tiles have their own scales in the CSS.

### Named Rules
**The Scene Owns the Palette Rule.** Never hard-code a scene-dependent colour. Use `var(--accent)`, `var(--ink)`, `rgb(var(--tint) / …)` and `rgb(var(--shade) / …)`, so every built-in scene, custom wallpapers and any custom accent still work. A fixed hex is allowed only for status, warnings and data series.

**The Readable Everywhere Rule.** Glass defaults belong to the scene, not the board. Each built-in scene ships with a frost, tint, dim and backdrop brightness that keep secondary text at 4.5:1 or better on it. A new wallpaper gets its values from `dev/scene-glass.py`, never from copying another scene's.

**The One Voice Rule.** The accent is the only scene colour that appears as a fill, and it is kept for one action or one active state per view. Everything else is ink on glass.

## Typography

**Display Font:** chosen per board from eight bundled faces (`src/fonts.rs`): Bricolage Grotesque (the default), Outfit, Manrope, Geist, Fraunces, Newsreader, Literata and Instrument Serif. It reaches the CSS as `--display`.
**Body Font:** Inter (with ui-sans-serif, system-ui), on every board.
**Label/Mono Font:** ui-monospace for tokens, custom CSS and note editing

**Character:** the default, Bricolage Grotesque, is a warm, slightly quirky grotesk whose optical sizes tighten it at clock size and calm it in headings. Set light, it gives the figures their own voice against Inter without feeling cold. Inter, with its alternate 1 and simplified a (`cv11`, `ss01`), does the reading work quietly. Every font is bundled, so nothing loads from outside, and a page downloads only the display font its board uses. The type scale below is the same whichever font a board picks; the `opsz` values apply to the fonts that have optical sizes and are ignored by the rest.

### Hierarchy
- **Display** (display font 300, clamp(34px, 5vw, 50px), 1.05, opsz 144): page headings on the Manage pages, and the login and first-run headings (42px).
- **Figure** (display font 300, up to 64px, 1, opsz 144, tabular lining numerals): the clock, countdowns and timers (up to 46px), overview counts (36px), and the current temperature (display font 400, 32px).
- **Headline** (display font 400, clamp(26px, 3.2vw, 38px), 1.1, opsz 96): the board title in the header. In compact headers it is 21px.
- **Title** (display font 400, 25px, 1.2, opsz 72): headings for dialogs (25px), panels (23px), events (20px) and empty states (28px).
- **Body** (Inter 400, 15px, 1.5): base text. Notes are 14.5px with a line height of 1.6, and hints are capped at 64ch.
- **Control** (Inter 550, 14.5px): buttons, menu items, nav items and app names (600).
- **Label** (Inter 600, 13px, ink-2): item titles, category headings (16px), field labels (500) and stat values.
- **Caption** (Inter 400, 12–12.5px, ink-3): meta lines, timestamps, descriptions and kind-card notes.

### Named Rules
**The Display Speaks Big Rule.** The display font is for names and big numbers, at 20px and above. The one exception is the app monogram fallback. Anything read at small size is in Inter.

**The Still Clock Rule.** A number that ticks (the clock, a countdown, a timer) never changes width as it changes. Set it with `Hearth.figures()`, which puts each digit in a `.fig` slot. Fonts with true tabular figures leave the slot at `auto`. Fraunces and Instrument Serif have none, so `src/fonts.rs` gives them a fixed slot width (their widest digit). A new display font gets its digits measured before it's added.

**The Steady Numbers Rule.** Changing numbers (times, temperatures, stats, meters, calendar days) use `font-variant-numeric: tabular-nums`, so they don't shift as they tick.

## Layout

A board is a page of sections stacked vertically. Each section is a gridstack grid with 10 columns by default (set per board), and items snap to cells. The page padding scales with the viewport (`clamp(14px, 2.6vw, 32px)` vertically, `clamp(12px, 2.6vw, 32px)` horizontally). In edit mode the page gains 120px of bottom padding, so the floating edit bar never covers the last row.

The header is one row: title on the left, an optional search bar (up to 380px), optional weather, and round icon buttons on the right. There are variants for a centred title (a three-column grid with equal sides), a slim header (32px controls) and a compact title. As space runs out, the title is the last thing to give way: the search bar shrinks first and the weather drops details.

The Manage pages use a 240px sticky navigation beside a content column, with a maximum width of 1240px. Spacing within components follows a 4px base, with 6, 8, 12, 14, 16 and 24px steps in common use.

**Responsive:** at 860px and below, the Manage nav turns into a grid of tiles above the content. At 640px and below, the header wraps, search moves to its own full-width row, keyboard hints and weather details hide, list rows wrap their actions below, and grant rows stack. `scrollbar-gutter: stable` keeps short and long pages aligned.

## Elevation & Depth

Depth comes from the glass, not from stacked shadows. Painted scenes are dark and smooth, so their glass is light (18px blur, 22% tint, full brightness). Photos and paintings have detail and bright patches, so their glass is frostier (28px blur, 30% tint) and darkens what's behind it (40–100% brightness, measured per image). A board's own Frost, Glass tint and Dim sliders replace the first three. Every pane is the same material: the blurred scene behind it, lightly saturated and darkened to the scene's frost (`backdrop-filter: blur(var(--blur)) saturate(1.2) brightness(var(--frost))`), a scene-tinted fill, a faint white top-to-bottom sheen, a 1px light edge, and a 1px inset highlight along the top. A single long, soft shadow in the scene's shade colour lifts it off the wallpaper. Nested surfaces inside a pane go **down**, into dark wells, never up into another layer of glass. Hover raises a pane by brightening its sheen (`--lift`), not by moving it.

### Shadow Vocabulary
- **Pane** (`box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.17), 0 22px 44px -26px rgb(var(--shade) / 0.95)`): every `.glass` surface, including items, header controls, menus and toasts.
- **Sheet** (`box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.16), 0 40px 90px -30px rgb(var(--shade))`): dialogs, with a stronger blur (34px, saturate 1.2) and an 80% tint, over a backdrop of shade at 45% with a 4px blur.
- **Icon drop** (`filter: drop-shadow(0 2px 6px rgb(var(--shade) / 0.55))`): app icon images.
- **Text over scene** (`text-shadow: 0 2px 20px rgb(var(--shade) / 0.6)`): the board title, category headings, the clock and Manage headings, where text sits directly on the wallpaper.

### Named Rules
**The One Pane Rule.** There is one material. Don't invent new panel treatments, and don't put a blurred pane inside another. Inside glass, use the well (`rgb(0 0 0 / 0.2)`) or a white overlay (`rgb(255 255 255 / 0.05–0.16)`).

**The Only Glow Rule.** The only glow in the interface is the halo on a live "up" status dot. Hearth never uses neon outlines, coloured glows or gradient borders.

## Shapes

Every corner is soft. The radius grows with the size of the surface: 8px pills and stat cells, 10px inner rows, 11px controls and inputs, 14px tiles and thumbnails, 15px board items (adjustable per board: 4, 9, 15, 20 or 28px), 16px cards and menus, 20px for the spotlight and edit bar, and 22px for panels and dialogs. Icon buttons and status dots are full circles, and toasts are full pills. App monograms use a squircle-like 28% radius. Borders are always 1px, either light (`edge`) or dashed while editing. Icons are 1.7px strokes with rounded caps and joins, drawn at 1.15em.

## Components

### Buttons
Quiet glass slabs. Only the primary action is coloured.
- **Shape:** gently rounded (11px), at least 40px high, with an 8px gap between icon and text.
- **Default:** a white overlay at 8% with a 1px edge, in Inter 550 at 14.5px. On hover the overlay goes to 15% over 0.15s.
- **Primary:** an accent fill with base-coloured text and no border. On hover it mixes in 14% white.
- **Danger:** a rose tint at 12% with a rose border and light-rose text. The confirm step is a solid rose fill.
- **Small:** 32px high, padded 5px 12px, at 13.5px.
- **Ghost:** a pill with no fill, in ink-2. On hover it gains an edge border.
- **Focus:** a 2px accent outline at a 3px offset, used for every focusable element.

### Icon Buttons
- **Shape:** a full circle at 40px (30px small, 24px tiny with no border), with a 19px icon.
- **States:** 6% white at rest and 14% on hover. Pressed (`aria-pressed`) is a solid accent fill with base-coloured icon. Disabled is 35% opacity.

### Cards / Containers (board items)
- **Corner style:** 15px by default (`--item-radius`).
- **Background:** the glass material (see Elevation).
- **Title:** an optional label at 13px, weight 600, ink-2, padded 10px 14px 0.
- **Internal padding:** 12px 14px. App tiles use 8px, and embeds and video have none.
- **Editing:** the border turns dashed at 32% white, the cursor becomes a grab hand, and the content stops taking clicks.

### Inputs / Fields
- **Style:** a dark field (24% black) with a 12% white border, 11px radius, at least 42px high, padded 9px 12px.
- **Focus:** the border becomes 70% accent, with a 3px accent ring at 22%.
- **Labels:** 13px, weight 500, ink-2, above the field. Help text is 12px in ink-3.
- **Selects** use a custom chevron. Checkboxes, radios and sliders use the accent colour.
- **Errors:** a rose wash at 18% with light-rose text, inside an 11px rounded block.

### Navigation
- **Manage nav:** a glass panel holding rows padded 9px 12px with 11px corners. Rows gain 8% white on hover. The active row has 14% white and weight 600.
- **Tabs:** a glass track holding 10px-radius tabs in ink-2. The active tab has 14% white, ink text and weight 600. Each tab is sized to its bold label, so choosing one never shifts the others.
- **Segmented:** a dark well track (20% black) whose active segment has 16% white.

### Dialogs (Sheets)
- A centred glass sheet 580px wide (460px small, 820px wide variant) with 22px corners, a 34px blur and an 80% tint. It opens over 0.2s, rising 10px and scaling up from 0.98.
- The header has a title in the display font and a round close button, the body scrolls, and the footer is separated by an 8% white rule.

### Spotlight Search
- A glass dialog 640px wide with 20px corners, set 12vh from the top. It has a borderless 58px input at 18px. Results are 12px-radius rows, and the active row has 10% white.

### Status Light (signature)
- A 9px dot. Up is mint with a 3px halo at 20% and a 10px glow. Down is rose with a 3px halo and no glow. Unknown is 25% white. It sits in the top right of app tiles and in list rows.

### Meters
- A 4px track (12% white) with an accent fill that animates its width over 0.5s. Hot, paused or stalled meters fill rose, and seeding meters fill mint.

### Scene Thumbnails
- 16:10 thumbnails with 14px corners and a 1px inset edge. On hover they lift 2px. When selected they get a double ring: 2px of base colour, then 4px of accent.

## Do's and Don'ts

### Do:
- **Do** derive every scene-dependent colour from `--tint`, `--shade`, `--accent`, `--ink` and `--base`, and check new UI on a dark scene (Dusk or Catppuccin) and a bright photo (Museum or Water Lilies).
- **Do** build every new surface from `.glass` and put nested regions in a well (`rgb(0 0 0 / 0.2)`).
- **Do** use `var(--display)` only for names and big figures at 20px and above, and Inter for everything else. Never name a display font directly in CSS; the board chooses it.
- **Do** use tabular numerals for any value that changes while you watch.
- **Do** give text that sits directly on the scene a shade text-shadow (`0 2px 20px rgb(var(--shade) / 0.6)`).
- **Do** keep interface transitions short (0.15–0.25s) and leave long, slow motion to the scene. Stop all scene motion under `prefers-reduced-motion`.
- **Do** keep the Manage pages' scene still, so moving between settings pages is calm.

### Don't:
- **Don't** hard-code a scene colour or introduce a fixed brand colour. The scene owns the palette.
- **Don't** add neon: no coloured glows, glowing outlines, saturated gradient fills or gradient borders. The up-status dot is the only glow, and the glass saturates the scene by 1.2 at most.
- **Don't** fix a bright wallpaper by raising the tint until the glass turns opaque. Darken what's behind it with the scene's frost instead, so the pane keeps the scene's colour.
- **Don't** stack blurred glass inside blurred glass, or invent a second panel material.
- **Don't** add a light theme or opaque flat panels. A board always shows its scene.
- **Don't** use the accent as a fill for more than one action or active state in a view.
- **Don't** crossfade between pages. Every page sits on the same scene, so navigation swaps instantly.
