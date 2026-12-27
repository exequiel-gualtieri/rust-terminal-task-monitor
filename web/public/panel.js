// A minimal terminal: reads the program's ANSI text and draws it on a canvas.
const FONT = '"JetBrains Mono", Consolas, monospace';
const DOTS = [[0, 0], [0, 1], [0, 2], [1, 0], [1, 1], [1, 2], [0, 3], [1, 3]];
const decoder = new TextDecoder();
const spanish = document.documentElement.lang === "es";
const t = (en, es) => (spanish ? es : en);
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
let wasm;

class Screen {
  /** `crop`: visible area in cells, for the magnifiers. */
  constructor(canvas, crop) { this.canvas = canvas; this.ctx = canvas.getContext("2d", { alpha: false }); this.crop = crop; }
  resize(columns, rows, width) {
    const view = this.crop ?? { x: 0, y: 0, w: columns, h: rows };
    this.columns = columns; this.rows = rows; this.view = view;
    // Whole-pixel cells: no gaps between blocks.
    this.cw = Math.max(1, Math.round(width * Math.min(devicePixelRatio, 3) / view.w));
    this.ch = this.crop ? this.cw * 2 : Math.round(this.cw * 2);
    this.canvas.width = this.cw * view.w; this.canvas.height = this.ch * view.h;
    this.canvas.style.aspectRatio = `${this.canvas.width} / ${this.canvas.height}`;
    this.ctx.font = `${Math.round(this.cw * 1.62)}px ${FONT}`;
    this.ctx.textBaseline = "alphabetic";
    this.cells = new Array(columns * rows);
    this.x = 0; this.y = 0; this.fg = "#fff"; this.bg = "#000";
  }
  write(text) {
    for (let i = 0; i < text.length; i++) {
      if (text[i] !== "\x1b") { this.put(text[i]); this.x++; continue; }
      const start = (i += 2);
      while (!/[A-Za-z]/.test(text[i])) i++;
      const args = text.slice(start, i);
      if (text[i] === "H") { const [y, x] = args.split(";"); this.y = y - 1; this.x = x - 1; }
      else if (text[i] === "m") { const n = args.split(";"); this.fg = `rgb(${n[2]},${n[3]},${n[4]})`; this.bg = `rgb(${n[7]},${n[8]},${n[9]})`; }
    }
  }
  put(ch) {
    this.cells[this.y * this.columns + this.x] = [ch, this.fg, this.bg];
    this.draw(this.x, this.y, ch, this.fg, this.bg);
  }
  redraw() { this.cells.forEach((c, i) => c && this.draw(i % this.columns, Math.floor(i / this.columns), ...c)); }
  draw(col, row, ch, fg, bg) {
    const { ctx, cw, ch: h, view } = this;
    if (col < view.x || row < view.y || col >= view.x + view.w || row >= view.y + view.h) return;
    const x = (col - view.x) * cw, y = (row - view.y) * h, code = ch.charCodeAt(0);
    ctx.fillStyle = bg; ctx.fillRect(x, y, cw, h);
    ctx.fillStyle = fg;
    if (ch === "▀") ctx.fillRect(x, y, cw, Math.round(h / 2));
    else if (code >= 0x2800 && code < 0x2900) {
      const size = Math.max(1, Math.round(cw * 0.32));
      DOTS.forEach(([i, j], bit) => {
        if ((code - 0x2800) >> bit & 1) ctx.fillRect(Math.round(x + (i + 0.5) * cw / 2 - size / 2), Math.round(y + (j + 0.5) * h / 4 - size / 2), size, size);
      });
    } else if ("┌┐└┘─│".includes(ch)) {
      const t = Math.max(1, Math.round(cw / 9)), mx = x + (cw - t >> 1), my = y + (h - t >> 1);
      if ("─┐┘".includes(ch)) ctx.fillRect(x, my, mx - x + t, t);
      if ("─┌└".includes(ch)) ctx.fillRect(mx, my, x + cw - mx, t);
      if ("│└┘".includes(ch)) ctx.fillRect(mx, y, t, my - y + t);
      if ("│┌┐".includes(ch)) ctx.fillRect(mx, my, t, y + h - my);
    } else if (ch === "▲" || ch === "▼") {
      const tip = ch === "▲" ? 0.32 : 0.7, base = ch === "▲" ? 0.7 : 0.32;
      ctx.beginPath(); ctx.moveTo(x + cw * 0.1, y + h * base); ctx.lineTo(x + cw * 0.9, y + h * base); ctx.lineTo(x + cw / 2, y + h * tip); ctx.fill();
    } else if (ch === "●") { ctx.beginPath(); ctx.arc(x + cw / 2, y + h / 2, cw * 0.35, 0, 7); ctx.fill(); }
    else if (ch !== " ") ctx.fillText(ch, x, y + Math.round(h * 0.74), cw);
    if (this.crop) { // magnifier grid
      ctx.fillStyle = "rgba(207,216,255,.2)";
      ctx.fillRect(x, y, cw, Math.max(1, devicePixelRatio)); ctx.fillRect(x, y, Math.max(1, devicePixelRatio), h);
    }
  }
}

class Panel {
  constructor(canvas, style, crop) { this.screen = new Screen(canvas, crop); this.style = style; this.time = 0; this.visible = true; this.paused = false; }
  fit(columns, rows, width) {
    if (!this.demo) this.demo = wasm.demo_new(columns, rows, this.style, spanish ? 1 : 0); else wasm.demo_resize(this.demo, columns, rows);
    this.screen.resize(columns, rows, width);
    this.render();
  }
  render() {
    const length = wasm.demo_frame(this.demo, this.time);
    if (length) this.screen.write(decoder.decode(new Uint8Array(wasm.memory.buffer, wasm.demo_text(this.demo), length)));
  }
  tick(seconds) { if (this.visible && !this.paused) { this.time += seconds; this.render(); } }
}

const say = text => { document.getElementById("aviso").textContent = text; };

function setUp(main, lenses) {
  const box = document.getElementById("panel"), pauseButton = document.getElementById("pausa");
  const canvas = main.screen.canvas;
  const fit = () => {
    const style = getComputedStyle(box), width = box.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
    const columns = Math.max(56, Math.min(120, Math.floor(width / 9)));
    main.fit(columns, width < 640 ? 34 : 31, width);
  };
  fit();
  // Reuse the live canvas and the same WASM instance. No extra screenshots or requests.
  const presets = ["windows", "simple", "light"];
  let presetIndex = 0, nextPreset = 8, auto = !reduced.matches;
  const preset = index => { wasm.demo_preset(main.demo, index); canvas.dataset.preset = presets[index]; main.render(); };
  const manual = () => { auto = false; canvas.dataset.preset = "manual"; };
  preset(0);
  box.addEventListener("focusin", manual);
  let last = box.clientWidth;
  new ResizeObserver(() => { if (box.clientWidth !== last) { last = box.clientWidth; fit(); } }).observe(box);
  for (const lens of lenses) { lens.fit(56, 18, lens.screen.canvas.clientWidth); wasm.demo_preset(lens.demo, 1); lens.render(); }

  const all = [main, ...lenses];
  const seen = new IntersectionObserver(entries => { for (const e of entries) all.find(p => p.screen.canvas === e.target).visible = e.isIntersecting; });
  all.forEach(p => seen.observe(p.screen.canvas));

  const pause = value => {
    all.forEach(p => { p.paused = value; });
    pauseButton.setAttribute("aria-pressed", value);
    pauseButton.querySelector("span").textContent = value ? t("Resume", "Reanudar") : t("Pause", "Pausar");
  };
  const names = {
    c: t("Sorted by CPU", "Orden por CPU"), m: t("Sorted by RAM", "Orden por RAM"), n: t("Sorted by name", "Orden por nombre"), p: t("Sorted by PID", "Orden por PID"),
    g: t("Sorted by GPU", "Orden por GPU"), d: t("Graph detail changed", "Cambia el detalle de las gráficas"), a: t("ASCII mode switched", "Cambia el modo ASCII"),
    f: t("Type a name or a PID", "Escribe un nombre o un PID"),
    v: t("Simple or full view", "Vista simple o completa"), s: t("Settings opened or closed", "Ajustes abiertos o cerrados"),
    "+": t("Less time, more detail", "Menos tiempo, más detalle"), "-": t("More time visible", "Más tiempo visible"),
  };
  const press = key => { manual(); wasm.demo_key(main.demo, typeof key === "number" ? key : key.charCodeAt(0)); if (names[key]) say(names[key]); main.render(); };
  const MOVES = { ArrowUp: 1, ArrowDown: 2, PageUp: 3, PageDown: 4, Home: 5, End: 6, ArrowLeft: 7, ArrowRight: 8, Enter: 13 };
  box.addEventListener("keydown", e => {
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    const key = e.key.toLowerCase();
    if (wasm.demo_typing(main.demo)) { // letters are text, not shortcuts
      const code = e.key === "Escape" ? 27 : e.key === "Backspace" ? 9 : MOVES[e.key] ?? ([...e.key].length === 1 ? e.key.codePointAt(0) : 0);
      if (code) { manual(); wasm.demo_key(main.demo, code); main.render(); e.preventDefault(); }
      return;
    }
    if (e.key === "Escape" || key === "q") { if (e.key === "Escape") press(27); box.blur(); return; }
    if (e.key === " ") pause(!main.paused);
    else if (MOVES[e.key]) press(MOVES[e.key]);
    else if (key in names || key === "/") press(key);
    else return;
    e.preventDefault();
  });
  // The wheel only moves the list once the panel has focus; otherwise it scrolls the page.
  let wheel = 0;
  box.addEventListener("wheel", e => {
    if (document.activeElement !== box || e.ctrlKey) return;
    manual(); e.preventDefault();
    wheel += e.deltaMode === 1 ? e.deltaY * 33 : e.deltaY;
    const steps = Math.trunc(wheel / 100);
    if (steps) { wheel -= steps * 100; wasm.demo_wheel(main.demo, steps); main.render(); }
  }, { passive: false });
  canvas.addEventListener("click", e => {
    manual(); const r = canvas.getBoundingClientRect();
    wasm.demo_click(main.demo, Math.floor((e.clientX - r.left) / r.width * main.screen.columns), Math.floor((e.clientY - r.top) / r.height * main.screen.rows));
    main.render();
  });
  document.querySelectorAll("[data-key]").forEach(b => b.addEventListener("click", () => {
    if (wasm.demo_typing(main.demo)) wasm.demo_key(main.demo, 13); // otherwise the button would type its letter
    press(b.dataset.key);
    if (b.dataset.key === "f") box.focus();
  }));
  pauseButton.addEventListener("click", () => pause(!main.paused));
  document.querySelector("[data-burst]").addEventListener("click", () => {
    manual(); if (main.paused) pause(false);
    all.forEach(p => wasm.demo_burst(p.demo));
    wasm.demo_key(main.demo, 5);
    say(t("compiler.exe is open and loading the CPU", "compiler.exe se ha abierto y está cargando la CPU"));
  });
  document.getElementById("controles").hidden = false;
  if (reduced.matches) { all.forEach(p => { p.time = 6; p.render(); }); pause(true); }

  let previous = performance.now();
  const loop = now => {
    if (now - previous >= 32) {
      const dt = Math.min(0.25, (now - previous) / 1000); previous = now; all.forEach(p => p.tick(dt));
      if (auto && !reduced.matches && main.visible && !main.paused && main.time >= nextPreset) {
        presetIndex = (presetIndex + 1) % presets.length; nextPreset = main.time + 8; preset(presetIndex);
      }
    }
    requestAnimationFrame(loop);
  };
  requestAnimationFrame(loop);
}

const copy = document.getElementById("copiar");
if (navigator.clipboard) {
  copy.hidden = false;
  copy.addEventListener("click", async () => {
    try { await navigator.clipboard.writeText(document.getElementById("comandos").textContent); copy.textContent = t("Commands copied", "Comandos copiados"); }
    catch { copy.textContent = t("Could not copy: select the text", "No se pudo copiar: selecciona el texto"); }
    setTimeout(() => { copy.textContent = t("Copy commands", "Copiar comandos"); }, 2500);
  });
}

try {
  const [bytes] = await Promise.all([
    fetch("/taskmon.wasm").then(r => { if (!r.ok) throw new Error(r.status); return r.arrayBuffer(); }),
    document.fonts.load(`16px ${FONT}`),
  ]);
  wasm = (await WebAssembly.instantiate(bytes, {})).instance.exports;
  const crop = { x: 13, y: 2, w: 12, h: 4 };
  setUp(new Panel(document.getElementById("pantalla"), 0),
    [...document.querySelectorAll("[data-lens]")].map(c => new Panel(c, Number(c.dataset.lens), crop)));
} catch (error) {
  console.error(error);
  const image = new Image(990, 540);
  image.src = "/demo.png";
  image.alt = t("The panel: CPU, GPU and RAM graphs above a process list with colored bars", "El panel: gráficas de CPU, GPU y RAM sobre una lista de procesos con barras de color");
  document.getElementById("pantalla").replaceWith(image);
  document.getElementById("panel-ayuda").textContent = t("Your browser could not open the interactive demo. This is a picture of the panel with made-up processes.", "Tu navegador no ha podido abrir la demo interactiva. Esta es una imagen del panel con procesos inventados.");
}
