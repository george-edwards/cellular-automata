let wasm; // Only load the bindings for the selected renderer.

const $ = (id) => document.getElementById(id);

function showError(detail) {
  $("loading").classList.add("hidden");
  $("error").classList.remove("hidden");
  if (detail) $("error-detail").textContent = String(detail);
}

// Set by setupCamera: re-reads the camera after the 3D box is reshaped.
let refreshCamera = () => {};

function layoutOverlays() {
  refreshCamera();
  const h = window.innerHeight;
  const [b1, b2] = wasm.boundaries();
  $("handle1").style.top = `${b1 * h}px`;
  $("handle2").style.top = `${b2 * h}px`;
  // position as a percentage of the height, for assistive tech
  $("handle1").setAttribute("aria-valuenow", Math.round(b1 * 100));
  $("handle2").setAttribute("aria-valuenow", Math.round(b2 * 100));
  $("info1").style.top = `${b1 * h + 12}px`;
  $("info2").style.top = `${Math.min(b2 * h + 12, h - $("info2").offsetHeight - 4)}px`;
}

function setPlayIcon() {
  const paused = wasm.is_paused();
  const btn = $("btn-play");
  btn.querySelector("use").setAttribute("href", paused ? "#i-play" : "#i-pause");
  btn.setAttribute("aria-label", paused ? "Play" : "Pause");
  btn.title = paused ? "Play (Space)" : "Pause (Space)";
}

// ---------- colour themes ----------
// The tokens for each theme live in style.css under [data-theme="…"]; the
// inline script in index.html applies the saved choice before first paint.

const DEFAULT_THEME = "aurora"; // keep in step with the inline script in index.html
const THEMES = [
  { id: "aurora", label: "Aurora" },
  { id: "original", label: "Original" },
  { id: "system", label: "Match system" },
  { id: "graph", label: "Graph paper" },
  { id: "blackboard", label: "Blackboard" },
  { id: "go", label: "Go board" },
  { id: "cyanotype", label: "Cyanotype" },
];
const darkQuery = matchMedia("(prefers-color-scheme: dark)");
let themePref = DEFAULT_THEME;

function resolveTheme(pref) {
  if (pref !== "system") return pref;
  return darkQuery.matches ? "blackboard" : "graph";
}

// A 3×3 glider in a given theme's Life colours.
function gliderSwatch(themeId) {
  const s = el("span", "swatch");
  s.dataset.theme = themeId;
  s.setAttribute("aria-hidden", "true");
  for (const ch of ".#...####") s.append(el("i", ch === "#" ? "on" : ""));
  return s;
}

// Read the canvas tokens off <html> and hand them to the renderer.
function applyCanvasPalette() {
  if (!wasm) return;
  const css = getComputedStyle(document.documentElement);
  const rgb = (name) => {
    const hex = css.getPropertyValue(name).trim().replace("#", "");
    return [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  };
  const num = (name) => Number(css.getPropertyValue(name).trim());
  const depth = num("--depth-cue");
  wasm.set_palette(new Float32Array([
    ...rgb("--canvas-3d"),
    ...rgb("--r30-cell"), ...rgb("--r30-bg"), ...rgb("--r30-trail"), depth,
    ...rgb("--gol-cell"), ...rgb("--gol-bg"), ...rgb("--gol-trail"), depth,
    ...rgb("--ca3d-cell"), ...rgb("--ca3d-fade-a"), ...rgb("--ca3d-fade-b"),
    ...css.getPropertyValue("--ca3d-tint").trim().split(/\s+/).map(Number),
    num("--ca3d-ambient"),
  ]));
}

function applyTheme(pref) {
  themePref = THEMES.some((t) => t.id === pref) ? pref : DEFAULT_THEME;
  try { localStorage.setItem("theme", themePref); } catch { /* private mode */ }
  const id = resolveTheme(themePref);
  document.documentElement.dataset.theme = id;
  document.querySelector('meta[name="theme-color"]')
    .setAttribute("content", getComputedStyle(document.documentElement).getPropertyValue("--bg").trim());

  const label = THEMES.find((t) => t.id === themePref).label;
  const btn = $("theme-btn");
  btn.replaceChildren(gliderSwatch(id), el("span", "theme-label", "Theme"));
  btn.setAttribute("aria-label", `Colour theme: ${label}`);
  for (const b of $("theme-menu").children) {
    b.setAttribute("aria-pressed", String(b.dataset.pref === themePref));
  }
  applyCanvasPalette();
}

function setThemeMenu(open) {
  $("theme-menu").classList.toggle("hidden", !open);
  $("theme-btn").setAttribute("aria-expanded", String(open));
}

function setupThemes() {
  try { themePref = localStorage.getItem("theme") || DEFAULT_THEME; } catch { /* private mode */ }
  const menu = $("theme-menu");
  for (const t of THEMES) {
    const b = el("button", "", gliderSwatch(resolveTheme(t.id)), t.label);
    b.dataset.pref = t.id;
    b.addEventListener("click", () => { applyTheme(t.id); setThemeMenu(false); });
    menu.append(b);
  }
  $("theme-btn").addEventListener("click", () => setThemeMenu(menu.classList.contains("hidden")));
  document.addEventListener("pointerdown", (e) => {
    if (!$("theme-wrap").contains(e.target)) setThemeMenu(false);
  });
  darkQuery.addEventListener("change", () => {
    // keep the "Match system" swatch and, if chosen, the page in step with the OS
    menu.querySelector('[data-pref="system"] .swatch').dataset.theme = resolveTheme("system");
    if (themePref === "system") applyTheme("system");
  });
  applyTheme(themePref);
}

// ---------- info modal content ----------

function el(tag, cls, ...children) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  for (const c of children) e.append(c);
  return e;
}

// spec: 9 chars: '.' empty, '#' alive, 'o' empty+outlined, '@' alive+outlined,
// 'n' highlighted as a counted neighbour, 'x' faded/gone
function miniGrid(spec, accent) {
  const g = el("div", "mini");
  g.style.setProperty("--accent-cell", accent);
  for (const ch of spec) {
    const c = el("div", "cell");
    if (ch === "#" || ch === "@") c.classList.add("on");
    if (ch === "o" || ch === "@") c.classList.add("focus");
    if (ch === "n") c.classList.add("count");
    if (ch === "x") c.classList.add("gone");
    g.append(c);
  }
  return g;
}

function singleCell(on, accent, focus = false) {
  const c = el("div", "cell" + (on ? " on" : " gone") + (focus ? " focus" : ""));
  c.style.setProperty("--accent-cell", accent);
  return c;
}

function figureEl(content, caption, cls = "") {
  const f = el("figure", cls, content);
  f.append(el("figcaption", "", caption));
  return f;
}

// Live-cell colours for each region's diagrams, taken from the theme.
const AMBER = "var(--r30-cell)";
const MINT = "var(--gol-cell)";
const WARM = "var(--ca3d-cell)";

// Actually run Rule 30 from a centred single cell: returns `gens` rows.
function rule30Rows(width, gens) {
  let row = new Array(width).fill(0);
  row[Math.floor(width / 2)] = 1;
  const rows = [row];
  for (let t = 1; t < gens; t++) {
    row = row.map((_, x) => {
      const l = row[(x + width - 1) % width];
      const r = row[(x + 1) % width];
      return l ^ (row[x] | r);
    });
    rows.push(row);
  }
  return rows;
}

function pixGrid(rows, accent, px = 11) {
  const g = el("div", "pixgrid");
  g.style.gridTemplateColumns = `repeat(${rows[0].length}, ${px}px)`;
  g.style.setProperty("--accent-cell", accent);
  g.style.setProperty("--px", `${px}px`);
  for (const row of rows) {
    for (const v of row) g.append(el("div", "cell" + (v ? " on" : "")));
  }
  return g;
}

// rule_str format: survival/birth/states/neighbourhood, e.g. "4-7/6-8/10/Moore"
function prettySpec(spec) {
  const parts = spec.split(",").map((s) => s.replace("-", "–"));
  if (parts.length === 1) return parts[0];
  return parts.slice(0, -1).join(", ") + " or " + parts[parts.length - 1];
}

// ---------- diagram slots ----------
// Prose lives in web/content/*.md; these build the visuals that the markdown
// drops in at each <placeholder> line, in order. Each region returns the
// ordered slot nodes plus any {{token}} values its markdown references.

function rule30Cases() {
  const dia = el("div", "diagram");
  for (let p = 7; p >= 0; p--) {
    const kase = el("div", "r30case");
    const row = el("div", "r30row");
    for (const bit of [4, 2, 1]) {
      const c = el("div", "cell" + ((p & bit) ? " on" : ""));
      c.style.setProperty("--accent-cell", AMBER);
      row.append(c);
    }
    kase.append(row, el("span", "arrow", "↓"), singleCell(((30 >> p) & 1) === 1, AMBER));
    dia.append(kase);
  }
  return dia;
}

function photoFigure(src, alt, captionHtml) {
  const fig = el("figure", "photo");
  const img = el("img");
  img.src = src;
  img.alt = alt;
  img.loading = "lazy";
  img.decoding = "async";
  fig.append(img);
  if (captionHtml) {
    const cap = el("figcaption");
    cap.innerHTML = captionHtml;
    fig.append(cap);
  }
  return fig;
}

function rule30Content() {
  const rows = rule30Rows(27, 12);
  const big = rule30Rows(81, 41);
  return {
    slots: [
      el("div", "diagram", figureEl(pixGrid([rows[6]], AMBER), "one generation: a single row", "wide")),
      el("div", "diagram", figureEl(pixGrid([rows[6], rows[7]], AMBER), "new generation underneath", "wide")),
      rule30Cases(),
      el("div", "diagram", figureEl(pixGrid(big, AMBER, 5), "40 generations from a single cell", "wide")),
      // <laplace>: portrait with attribution caption
      photoFigure(
        "images/laplace.jpg",
        "Portrait of Pierre-Simon Laplace",
        'Pierre-Simon Laplace (1749-1827). Portrait via <a href="https://en.wikipedia.org/wiki/Pierre-Simon_Laplace" target="_blank" rel="noopener">Wikipedia</a>.'
      ),
      // <shell>: caption is the markdown paragraph that follows the placeholder
      photoFigure(
        "images/conus-textile.jpg",
        "A Conus textile shell, patterned strikingly like Rule 30"
      ),
    ],
  };
}

// ---------- animated Game of Life pattern demos ----------
// Each board runs its own interval; golStopBoards() tears them down when the
// modal closes or another popup opens (intervals would otherwise outlive the
// detached DOM nodes).
let golTimers = [];
function golStopBoards() {
  for (const t of golTimers) clearInterval(t);
  golTimers = [];
}

// live: array of [x, y] coordinates. Options:
//   wrap       toroidal neighbours (a lone glider then crawls forever)
//   sink       clear the 2-cell border each step so travellers exit cleanly
//   resetEvery reseed after N generations (belt-and-braces against drift)
function golBoard(w, h, live, { px = 11, ms = 160, wrap = false, sink = false, resetEvery = 0 } = {}) {
  const grid = el("div", "pixgrid");
  grid.style.gridTemplateColumns = `repeat(${w}, ${px}px)`;
  grid.style.setProperty("--accent-cell", MINT);
  grid.style.setProperty("--px", `${px}px`);
  const divs = [];
  for (let i = 0; i < w * h; i++) {
    const c = el("div", "cell");
    divs.push(c);
    grid.append(c);
  }

  let state = new Uint8Array(w * h);
  const seed = () => {
    state.fill(0);
    for (const [x, y] of live) if (x >= 0 && x < w && y >= 0 && y < h) state[y * w + x] = 1;
  };
  const draw = () => {
    for (let i = 0; i < w * h; i++) divs[i].classList.toggle("on", state[i] === 1);
  };

  let gen = 0;
  const tick = () => {
    if (resetEvery && gen >= resetEvery) { seed(); draw(); gen = 0; return; }
    const next = new Uint8Array(w * h);
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        let n = 0;
        for (let dy = -1; dy <= 1; dy++) {
          for (let dx = -1; dx <= 1; dx++) {
            if (dx === 0 && dy === 0) continue;
            let nx = x + dx, ny = y + dy;
            if (wrap) { nx = (nx + w) % w; ny = (ny + h) % h; }
            else if (nx < 0 || nx >= w || ny < 0 || ny >= h) continue;
            n += state[ny * w + nx];
          }
        }
        const alive = state[y * w + x] === 1;
        next[y * w + x] = (alive ? n === 2 || n === 3 : n === 3) ? 1 : 0;
      }
    }
    state = next;
    if (sink) {
      for (let y = 0; y < h; y++)
        for (let x = 0; x < w; x++)
          if (x < 2 || x >= w - 2 || y < 2 || y >= h - 2) state[y * w + x] = 0;
    }
    draw();
    gen++;
  };

  seed();
  draw();
  golTimers.push(setInterval(tick, ms));
  return grid;
}

function oscillatorBoard() {
  // blinker (period 2)
  return golBoard(7, 7, [[2, 3], [3, 3], [4, 3]], { px: 14, ms: 480 });
}

function gliderBoard() {
  return golBoard(13, 13, [[1, 0], [2, 1], [0, 2], [1, 2], [2, 2]], { px: 12, ms: 150, wrap: true });
}

function gunBoard() {
  // Gosper glider gun (period 30), shifted clear of the sink border.
  const base = [
    [0, 4], [0, 5], [1, 4], [1, 5],
    [10, 4], [10, 5], [10, 6],
    [11, 3], [11, 7],
    [12, 2], [12, 8],
    [13, 2], [13, 8],
    [14, 5],
    [15, 3], [15, 7],
    [16, 4], [16, 5], [16, 6],
    [17, 5],
    [20, 2], [20, 3], [20, 4],
    [21, 2], [21, 3], [21, 4],
    [22, 1], [22, 5],
    [24, 0], [24, 1], [24, 5], [24, 6],
    [34, 2], [34, 3], [35, 2], [35, 3],
  ];
  const cells = base.map(([x, y]) => [x + 3, y + 3]);
  return golBoard(52, 36, cells, { px: 7, ms: 90, sink: true, resetEvery: 320 });
}

// Schematic of an AND gate fed by two glider "signal" streams.
function logicGateDiagram() {
  const box = el("div", "gate");
  box.innerHTML = `
    <svg viewBox="0 0 260 120" role="img" aria-label="An AND logic gate fed by two glider signals">
      <line x1="20" y1="42" x2="92" y2="42" class="wire"/>
      <line x1="20" y1="78" x2="92" y2="78" class="wire"/>
      <line x1="164" y1="60" x2="242" y2="60" class="wire"/>
      <path d="M92,28 L132,28 A32,32 0 0 1 132,92 L92,92 Z" class="gate-body"/>
      <text x="106" y="65" class="gate-label">AND</text>
      <g class="glider">
        <rect x="44" y="34" width="3.4" height="3.4"/><rect x="48" y="38" width="3.4" height="3.4"/>
        <rect x="40" y="42" width="3.4" height="3.4"/><rect x="44" y="42" width="3.4" height="3.4"/><rect x="48" y="42" width="3.4" height="3.4"/>
        <rect x="60" y="70" width="3.4" height="3.4"/><rect x="64" y="74" width="3.4" height="3.4"/>
        <rect x="56" y="78" width="3.4" height="3.4"/><rect x="60" y="78" width="3.4" height="3.4"/><rect x="64" y="78" width="3.4" height="3.4"/>
      </g>
      <text x="14" y="46" class="io" text-anchor="end">A</text>
      <text x="14" y="82" class="io" text-anchor="end">B</text>
      <text x="246" y="64" class="io">out</text>
    </svg>`;
  return el("div", "diagram",
    figureEl(box, "gliders are signals; carefully timed collisions form logic gates like this AND", "wide"));
}

function golContent() {
  const dia = el("div", "diagram");
  const cases = [
    ["..#.o.#.#", true, "Born: a dead cell with exactly 3 live neighbours"],
    ["#...@...#", true, "Survives: 2 or 3 live neighbours"],
    [".#..@....", false, "Dies of loneliness: fewer than 2"],
    ["#.#.@.#.#", false, "Dies of overcrowding: more than 3"],
  ];
  for (const [spec, outcome, caption] of cases) {
    const flow = el("div", "flow",
      miniGrid(spec, MINT),
      el("span", "arrow", "→"),
      singleCell(outcome, MINT, true));
    dia.append(figureEl(flow, caption));
  }
  return {
    slots: [
      dia, // <rules>
      // <conway>
      photoFigure(
        "images/conway.webp",
        "Portrait of John Conway",
        'Mathematician <a href="https://en.wikipedia.org/wiki/John_Horton_Conway" target="_blank" rel="noopener">John Conway</a> (1937–2020), who devised the Game of Life.'
      ),
      el("div", "diagram", figureEl(oscillatorBoard(), "a blinker ")), // <oscillator>
      el("div", "diagram", figureEl(gliderBoard(), "a glider")), // <glider>
      el("div", "diagram", figureEl(gunBoard(), "a Gosper glider gun (fires a glider every 30 generations)", "wide")), // <gun>
      // <alan-turing>
      photoFigure(
        "images/alan-turing.jpg",
        "Portrait of Alan Turing",
        'Mathematician <a href="https://en.wikipedia.org/wiki/Alan_Turing" target="_blank" rel="noopener">Alan Turing</a> (1912–1954).'
      ),
      // <turing-machine>
      photoFigure("images/turing-machine.png", "Diagram of a Turing machine"),
      logicGateDiagram(), // <gol-logic-gate>
    ],
  };
}

function ca3dContent() {
  const i = wasm.current_preset();
  const [survival, birth, states, nbhd] = wasm.preset_rule_str(i).split("/");
  const moore = nbhd.toLowerCase().includes("moore");
  const nStates = Number(states);

  const chips = el("div", "chips");
  const chip = (html) => { const c = el("span", "chip"); c.innerHTML = html; return c; };
  chips.append(
    chip(`born with <b>${prettySpec(birth)}</b> live neighbours`),
    survival
      ? chip(`survives with <b>${prettySpec(survival)}</b>`)
      : chip(`lives for <b>one</b> tick only`),
  );
  if (nStates > 2) chips.append(chip(`fades out over <b>${nStates - 2}</b> ticks after dying`));
  chips.append(chip(moore ? `counts all <b>26</b> touching cells` : `counts only the <b>6</b> face-to-face cells`));

  const layers = el("div", "diagram");
  const mid = moore ? "nnnnonnnn" : ".n.non.n.";
  const outer = moore ? "nnnnnnnnn" : "....n....";
  for (const [spec, caption] of [
    [outer, "layer below"],
    [mid, "its own layer"],
    [outer, "layer above"],
  ]) {
    layers.append(figureEl(miniGrid(spec, WARM), caption));
  }

  const slots = [chips, layers];
  if (nStates > 2) {
    const strip = el("div", "fade-strip");
    strip.append(singleCell(true, WARM, false), el("span", "lbl", "alive"));
    for (let s = 0; s < Math.min(nStates - 2, 8); s++) {
      const t = s / Math.max(nStates - 3, 1);
      const c = el("div", "cell");
      c.style.background = `color-mix(in srgb, var(--ca3d-fade-a), var(--ca3d-fade-b) ${Math.round(t * 100)}%)`;
      strip.append(c);
    }
    strip.append(el("span", "lbl", "fading"), singleCell(false, WARM), el("span", "lbl", "gone"));
    slots.push(strip);
  }

  return {
    slots,
    vars: { name: wasm.preset_name(i), blurb: wasm.preset_blurb(i), moore, fades: nStates > 2 },
  };
}

// ---------- tiny markdown renderer ----------
// Supports: headings (first heading = modal title, rest = <h3> sections),
// paragraphs, **bold**, [links](url), <placeholder> slot lines, and
// {{token}} / {{#section}}…{{/section}} / {{^section}}…{{/section}} from vars.

function renderInline(text) {
  const h = text
    .replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
    .replace(/\*\*([^*]+)\*\*/g, "<b>$1</b>")
    .replace(/\[([^\]]+)\]\(([^)]+)\)/g, '<a href="$2" target="_blank" rel="noopener">$1</a>');
  return h;
}

// A line that is just a YouTube URL becomes a responsive embedded player.
const YOUTUBE_RE = /^https?:\/\/(?:www\.)?(?:youtube\.com\/watch\?v=|youtu\.be\/)([\w-]{6,})/;
function youtubeEmbed(id) {
  const wrap = el("div", "video");
  const iframe = document.createElement("iframe");
  iframe.src = `https://www.youtube-nocookie.com/embed/${id}`;
  iframe.title = "YouTube video player";
  iframe.allow = "accelerometer; clipboard-write; encrypted-media; gyroscope; picture-in-picture";
  iframe.allowFullscreen = true;
  iframe.loading = "lazy";
  wrap.append(iframe);
  return wrap;
}

function renderMarkdown(md, { slots = [], vars = {} } = {}) {
  md = md
    .replace(/\{\{#(\w+)\}\}([\s\S]*?)\{\{\/\1\}\}/g, (_, k, inner) => (vars[k] ? inner : ""))
    .replace(/\{\{\^(\w+)\}\}([\s\S]*?)\{\{\/\1\}\}/g, (_, k, inner) => (vars[k] ? "" : inner))
    .replace(/\{\{(\w+)\}\}/g, (_, k) => (k in vars ? String(vars[k]) : ""));

  const bodyEl = el("div");
  let title = null;
  let slotIdx = 0;
  let para = [];
  const flush = () => {
    if (para.length) {
      const p = el("p");
      p.innerHTML = renderInline(para.join(" "));
      bodyEl.append(p);
      para = [];
    }
  };
  for (const raw of md.split("\n")) {
    const line = raw.trim();
    if (!line) { flush(); continue; }
    if (/^#{1,6}\s/.test(line)) {
      flush();
      const text = line.replace(/^#{1,6}\s*/, "");
      if (title === null) title = text;
      else bodyEl.append(el("h3", "", text));
    } else if (/^<[^>]+>$/.test(line)) {
      flush();
      const node = slots[slotIdx++];
      if (node) bodyEl.append(node);
    } else if (YOUTUBE_RE.test(line)) {
      flush();
      bodyEl.append(youtubeEmbed(line.match(YOUTUBE_RE)[1]));
    } else {
      para.push(line);
    }
  }
  flush();
  return { title, body: bodyEl };
}

// ---------- info modal wiring ----------

const CONTENT_FILES = { 0: "ca3d", 1: "gol", 2: "rule30" };
const CONTENT_BUILDERS = { 0: ca3dContent, 1: golContent, 2: rule30Content };
const contentCache = {};

async function loadContent() {
  await Promise.all(Object.entries(CONTENT_FILES).map(async ([region, name]) => {
    try {
      // revalidate every load (a cheap 304 when unchanged) so edits to the
      // .md files still show on a normal reload
      const res = await fetch(`content/${name}.md`, { cache: "no-cache" });
      contentCache[region] = res.ok ? await res.text() : null;
    } catch {
      contentCache[region] = null;
    }
  }));
}

function openInfo(region) {
  golStopBoards(); // stop any Life animations from a previously opened popup
  const md = contentCache[region];
  if (md == null) {
    $("modal-title").textContent = "Info unavailable";
    $("modal-body").replaceChildren(
      el("p", "", "Could not load the explanation text. Make sure the page is served over HTTP (not opened as a file)."));
  } else {
    const { title, body } = renderMarkdown(md, CONTENT_BUILDERS[region]());
    $("modal-title").textContent = title || "";
    $("modal-body").replaceChildren(body);
  }
  // showModal traps focus inside, makes the page behind inert, closes on
  // Escape, and hands focus back to the opening button on close
  const modal = $("modal");
  if (!modal.open) modal.showModal();
  modal.scrollTop = 0;
}

function closeInfo() {
  if ($("modal").open) $("modal").close(); // the "close" handler stops the demos
}

function setupDrag(handleEl, which) {
  // ↑/↓ nudge the boundary by 2% of the height (Shift: 10%)
  handleEl.addEventListener("keydown", (e) => {
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    e.preventDefault();
    e.stopPropagation();
    const step = (e.shiftKey ? 0.1 : 0.02) * (e.key === "ArrowUp" ? -1 : 1);
    let [b1, b2] = wasm.boundaries();
    if (which === 1) b1 += step; else b2 += step;
    wasm.set_boundaries(b1, b2);
    layoutOverlays();
  });
  handleEl.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    handleEl.setPointerCapture(e.pointerId);
    handleEl.classList.add("dragging");
    const move = (ev) => {
      const h = window.innerHeight;
      let [b1, b2] = wasm.boundaries();
      const frac = ev.clientY / h;
      if (which === 1) b1 = frac; else b2 = frac;
      wasm.set_boundaries(b1, b2);
      layoutOverlays();
    };
    const up = (ev) => {
      handleEl.classList.remove("dragging");
      if (handleEl.hasPointerCapture?.(e.pointerId)) handleEl.releasePointerCapture(e.pointerId);
      handleEl.removeEventListener("pointermove", move);
      handleEl.removeEventListener("pointerup", up);
      handleEl.removeEventListener("pointercancel", up);
    };
    handleEl.addEventListener("pointermove", move);
    handleEl.addEventListener("pointerup", up);
    handleEl.addEventListener("pointercancel", up);
  });
}

// 3D camera panel. Azimuth/elevation/distance are driven by drag-to-orbit and
// wheel/pinch zoom on the canvas, so they appear as live read-outs only; only
// target height and field of view (awkward to set by gesture) keep sliders.
function setupCamera() {
  // camera_values() order: [az, el, dist, ty, fov]
  const out = Object.fromEntries(["az", "el", "dist", "ty", "fov"].map((k) => [k, $(`cam-${k}-v`)]));
  const inp = { ty: $("cam-ty"), fov: $("cam-fov") };
  const fmt = (x) => `${Math.round(x * 10) / 10}`; // tidy 1-dp display, drops trailing .0

  // Push a full [az, el, dist, ty, fov] to the renderer and reflect it in the
  // read-outs and the two slider positions.
  const setAll = (v) => {
    wasm.set_camera(...v);
    out.az.textContent = fmt(v[0]); out.el.textContent = fmt(v[1]); out.dist.textContent = fmt(v[2]);
    out.ty.textContent = fmt(v[3]); out.fov.textContent = fmt(v[4]);
    inp.ty.value = v[3]; inp.fov.value = v[4];
  };

  // Sliders only change ty/fov; az/el/dist stay as whatever the gestures set.
  const onSlider = () => {
    const v = wasm.camera_values();
    v[3] = Number(inp.ty.value);
    v[4] = Number(inp.fov.value);
    setAll(v);
  };
  inp.ty.addEventListener("input", onSlider);
  inp.fov.addEventListener("input", onSlider);
  const showCamera = (open) => {
    $("cam-panel").classList.toggle("collapsed", !open);
    $("cam-head").setAttribute("aria-expanded", String(open));
  };
  $("cam-head").addEventListener("click", () => showCamera($("cam-panel").classList.contains("collapsed")));
  document.addEventListener("pointerdown", (e) => {
    if (!$("cam-panel").contains(e.target) && e.target !== $("ca-canvas")) showCamera(false);
  });
  $("cam-panel").addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      showCamera(false);
      $("cam-head").focus();
    }
  });
  $("cam-reset").addEventListener("click", () => setAll(wasm.camera_defaults()));

  // The box is reshaped to fit its band on every resize, which moves the
  // camera's distance and target too; the height slider spans the box.
  refreshCamera = () => {
    inp.ty.max = wasm.grid_size_3d()[1];
    setAll(wasm.camera_values());
  };
  refreshCamera();

  // Expose setAll so the canvas gestures drive the same camera and keep the
  // read-outs (and ty/fov sliders) in sync.
  return { setAll };
}

// Drag on the 3D (top) region to orbit; wheel/trackpad and two-finger pinch to
// zoom. Reads the live camera via wasm.camera_values() and writes back through
// cam.setAll, which refreshes the az/el/dist read-outs.
function setupOrbit(cam) {
  const canvas = $("ca-canvas");
  const { setAll } = cam;
  const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));
  const wrap180 = (d) => ((d + 180) % 360 + 360) % 360 - 180;
  const elMin = -15, elMax = 89; // elevation clamp (degrees)
  // zoom limits, relative to the distance that frames the box in its band
  const distRange = () => {
    const d = wasm.camera_defaults()[2];
    return [d * 0.25, d * 3];
  };
  const ORBIT_SENS = 0.4;    // degrees rotated per CSS pixel dragged
  const WHEEL_SENS = 0.0015; // zoom factor exponent per wheel delta unit

  // The 3D region is the top slice of the canvas, above the first boundary.
  const inTop = (clientY) => clientY < wasm.boundaries()[0] * window.innerHeight;

  const pointers = new Map(); // active pointerId -> {x, y}, only those started in the top region
  let pinchDist = 0;          // last two-finger spacing; 0 when not pinching
  const spacing = () => {
    const [a, b] = [...pointers.values()];
    return Math.hypot(a.x - b.x, a.y - b.y);
  };

  canvas.addEventListener("pointerdown", (e) => {
    if (!inTop(e.clientY)) return;
    canvas.setPointerCapture(e.pointerId);
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (pointers.size === 2) pinchDist = spacing();
    canvas.classList.add("orbiting");
  });

  canvas.addEventListener("pointermove", (e) => {
    const p = pointers.get(e.pointerId);
    if (!p) return;
    const dx = e.clientX - p.x, dy = e.clientY - p.y;
    p.x = e.clientX; p.y = e.clientY;
    const v = wasm.camera_values();
    if (pointers.size >= 2) {
      // pinch to zoom: fingers apart -> camera moves closer
      const s = spacing();
      if (pinchDist > 0 && s > 0) {
        v[2] = clamp(v[2] * (pinchDist / s), ...distRange());
        setAll(v);
      }
      pinchDist = s;
    } else {
      // single pointer drag to orbit (drag up tilts the view up)
      v[0] = wrap180(v[0] + dx * ORBIT_SENS);
      v[1] = clamp(v[1] - dy * ORBIT_SENS, elMin, elMax);
      setAll(v);
    }
  });

  const release = (e) => {
    if (!pointers.delete(e.pointerId)) return;
    if (canvas.hasPointerCapture?.(e.pointerId)) canvas.releasePointerCapture(e.pointerId);
    if (pointers.size < 2) pinchDist = 0;
    if (pointers.size === 0) canvas.classList.remove("orbiting");
  };
  canvas.addEventListener("pointerup", release);
  canvas.addEventListener("pointercancel", release);

  canvas.addEventListener("wheel", (e) => {
    if (!inTop(e.clientY)) return;
    e.preventDefault();
    const v = wasm.camera_values();
    v[2] = clamp(v[2] * Math.exp(e.deltaY * WHEEL_SENS), ...distRange());
    setAll(v);
  }, { passive: false });
}

// Telltale substrings for CPU/software WebGPU backends (SwiftShader, WARP,
// Mesa llvmpipe/lavapipe, etc.).
const SOFTWARE_RE = /swiftshader|llvmpipe|lavapipe|software|microsoft basic|basic render|\bwarp\b/i;

// Probe the adapter the renderer will get, so we can warn before booting.
// Mirrors the options used by the Rust side (high-performance, no forced fallback).
// Returns { ok, software, info }.
async function inspectAdapter() {
  let adapter;
  try {
    if (!navigator.gpu) return { ok: false };
    adapter = await navigator.gpu.requestAdapter({ powerPreference: "high-performance" });
  } catch {
    return { ok: false };
  }
  if (!adapter) return { ok: false };

  // GPUAdapterInfo is a sync property in recent browsers; older ones expose
  // an async requestAdapterInfo().
  let info = adapter.info;
  if (!info && typeof adapter.requestAdapterInfo === "function") {
    try { info = await adapter.requestAdapterInfo(); } catch { /* ignore */ }
  }
  const blob = info
    ? [info.vendor, info.architecture, info.device, info.description].filter(Boolean).join(" ").trim()
    : "";

  const software = adapter.isFallbackAdapter === true || info?.isFallbackAdapter === true || SOFTWARE_RE.test(blob);
  return { ok: true, software, info: blob };
}

async function warnSoftware(info) {
  if (info) $("warn-info").textContent = `Renderer: ${info}`;
  $("loading").classList.add("hidden");
  const fallback = new URL(location.href);
  fallback.searchParams.set("renderer", "webgl2");
  $("warn-webgl").href = fallback.href;
  $("warn-software").classList.remove("hidden");
  $("warn-proceed").focus();
  await new Promise(resolve => $("warn-proceed").addEventListener("click", resolve, { once: true }));
  $("warn-software").classList.add("hidden");
  $("loading").classList.remove("hidden");
}

async function startRenderer(renderer) {
  const webgl = renderer === "webgl2";
  const canvas = $("ca-canvas");
  // Match wgpu's context options. Reuse this context and avoid downloading
  // the fallback module at all if the browser can't create one.
  if (webgl && !canvas.getContext("webgl2", { antialias: false })) {
    throw new Error("This browser could not create a WebGL 2 context.");
  }
  const api = webgl
    ? await import("./pkg/webgl2/cascade_ca.js")
    : await import("./pkg/cascade_ca.js");
  await api.default();
  await api.start(canvas.id, window.innerWidth, window.innerHeight, window.devicePixelRatio || 1);
  canvas.dataset.renderer = renderer;
  $("renderer-name").textContent = webgl ? "WebGL 2" : "WebGPU";
  return api;
}

async function selectRenderer() {
  if (new URLSearchParams(location.search).get("renderer") === "webgl2") {
    return startRenderer("webgl2");
  }
  const status = await inspectAdapter();
  if (!status.ok) return startRenderer("webgl2");
  if (status.software) await warnSoftware(status.info);
  try {
    return await startRenderer("webgpu");
  } catch (error) {
    console.warn("WebGPU startup failed. Trying WebGL 2.", error);
    // A WebGPU canvas cannot change context type. Replace it before
    // attaching any of the gesture handlers.
    const canvas = $("ca-canvas");
    canvas.replaceWith(canvas.cloneNode(false));
    return startRenderer("webgl2");
  }
}

async function main() {
  setupThemes();
  try {
    wasm = await selectRenderer();
  } catch (error) {
    showError(error);
    return;
  }
  $("ca-canvas").addEventListener("webglcontextlost", () => {
    if (!wasm.is_paused()) wasm.toggle_pause();
    if ($("modal").open) $("modal").close();
    showError("The WebGL 2 context was lost. Reload the page to restart the simulation.");
  });
  applyCanvasPalette();
  $("loading").classList.add("hidden");

  // presets
  const sel = $("preset");
  for (let i = 0; i < wasm.preset_count(); i++) {
    const opt = document.createElement("option");
    opt.value = i;
    opt.textContent = wasm.preset_name(i);
    sel.appendChild(opt);
  }
  sel.value = wasm.current_preset();
  $("rule-name").textContent = sel.selectedOptions[0].textContent;
  sel.addEventListener("change", () => {
    wasm.set_preset(Number(sel.value));
    $("rule-name").textContent = sel.selectedOptions[0].textContent;
    sel.blur(); // keep Space for pause, not the select
  });

  // transport controls
  $("btn-play").addEventListener("click", () => { wasm.toggle_pause(); setPlayIcon(); });
  $("btn-fwd").addEventListener("click", () => { wasm.step_forward(); setPlayIcon(); });
  $("btn-back").addEventListener("click", () => { wasm.step_backward(); setPlayIcon(); });
  $("btn-reset").addEventListener("click", () => wasm.reset());
  // The speed slider is logarithmic: every step along it multiplies the
  // speed by the same amount, so slow speeds stay as easy to pick as fast.
  const MIN_TPS = 1, MAX_TPS = 180;
  const speed = $("speed");
  const applySpeed = () => {
    const tps = Math.round(MIN_TPS * (MAX_TPS / MIN_TPS) ** (speed.value / 100));
    wasm.set_speed(tps);
    const label = `${tps} tick${tps === 1 ? "" : "s"} per second`;
    speed.setAttribute("aria-valuetext", label);
    speed.title = label;
    $("speed-value").textContent = `${tps} t/s`;
  };
  speed.addEventListener("input", applySpeed);
  applySpeed();

  // keyboard
  window.addEventListener("keydown", (e) => {
    // leave keys alone in form fields and while the explainer is open, and
    // let Space press whichever button has focus
    if (e.target.closest("input, select, textarea, dialog")) return;
    if (e.code === "Space" && e.target.closest("button, [role=separator]")) return;
    switch (e.code) {
      case "Space":
        e.preventDefault();
        wasm.toggle_pause();
        setPlayIcon();
        break;
      case "ArrowRight":
      case "Period":
        e.preventDefault();
        wasm.step_forward();
        setPlayIcon();
        break;
      case "ArrowLeft":
      case "Comma":
        e.preventDefault();
        wasm.step_backward();
        setPlayIcon();
        break;
      case "Escape":
        if (!$("theme-menu").classList.contains("hidden")) {
          setThemeMenu(false);
          $("theme-btn").focus();
        }
        break;
    }
  });

  // info popups (prose loaded from web/content/*.md)
  await loadContent();
  for (const region of [0, 1, 2]) {
    $(`info${region}`).addEventListener("click", () => openInfo(region));
  }
  const modal = $("modal");
  $("modal-close").addEventListener("click", closeInfo);
  modal.addEventListener("close", golStopBoards);
  // a click on the dimmed backdrop lands on the <dialog> itself, outside its box
  modal.addEventListener("click", (e) => {
    if (e.target !== modal) return;
    const r = modal.getBoundingClientRect();
    const inside = e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
    if (!inside) closeInfo();
  });

  // draggable region boundaries
  setupDrag($("handle1"), 1);
  setupDrag($("handle2"), 2);

  // 3D camera tuning panel, plus drag-to-orbit / pinch-&-wheel-zoom on the canvas
  const cam = setupCamera();
  setupOrbit(cam);

  // window resizes
  let resizeTimer = null;
  window.addEventListener("resize", () => {
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => {
      wasm.resize(window.innerWidth, window.innerHeight, window.devicePixelRatio || 1);
      layoutOverlays();
    }, 120);
  });

  layoutOverlays();
  setPlayIcon();

  // deep link: ?info=0|1|2 opens that region's explainer
  const info = new URLSearchParams(location.search).get("info");
  if (info !== null) openInfo(Math.min(2, Math.max(0, Number(info) || 0)));
}

main();
