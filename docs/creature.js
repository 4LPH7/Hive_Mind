"use strict";
// The memory on this page: one black mass that keeps a note and holds on to whichever agent is chosen. Drawn like a
// comic, in flat ink on the colour of the page, with no picture files. It moves when something happens, then rests.
// Without WebGL the plain black shapes in site.css stay, and nothing is lost but the look.

class Ink {
  static LIMBS = 40; // near one tile
  static TEXTS = 6;
  static TILE = 112;
  static REACH = 64; // further away than this a limb cannot change a pixel

  static VERTEX = `#version 300 es
in vec2 at; void main() { gl_Position = vec4(at, 0., 1.); }`;

  static FRAGMENT = `#version 300 es
precision highp float;
uniform vec2 size;
uniform float scale, time;
uniform int count;
uniform vec4 seg[${Ink.LIMBS}];   // a limb from xy to zw
uniform vec2 rad[${Ink.LIMBS}];   // how thick it is at both ends
uniform vec4 box;                 // where the note is: centre, half size
uniform int texts;
uniform vec4 quiet[${Ink.TEXTS}];   // text over the ink: no strokes there
uniform sampler2D grain;          // 256 x 256 random numbers
uniform float flood, roof;        // ink from below this line, and above this one
out vec4 color;

float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p);
  return texture(grain, (i + f * f * (3. - 2. * f) + .5) / 256.).r;
}

const float MELT = 9., FLAT = 60., ROUND = 46.;
// Distance to the ink (negative inside), the way out of it (0 in the middle of a limb, 1 at its edge) and its thickness.
float ink(vec2 p, out vec2 way, out float thick) {
  p += (vec2(noise(p * .013 + vec2(0., time * .22)), noise(p * .013 + vec2(9., -time * .18))) - .5) * 20.;
  float sum = 0.;
  way = vec2(0.);
  thick = 0.;
  for (int i = 0; i < count; i++) {
    vec2 a = seg[i].xy, ab = seg[i].zw - a;
    float h = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-3), 0., 1.), r = mix(rad[i].x, rad[i].y, h);
    vec2 to = p - a - ab * h;
    float w = exp((r - length(to)) / MELT);
    sum += w;
    way += w * to / r;
    thick += w * r;
  }
  vec2 c = p - box.xy, q = abs(c) - box.zw + ROUND;
  float inside = min(max(q.x, q.y), 0.), far = length(max(q, 0.)) + inside - ROUND, w = exp(-far / MELT);
  vec2 g = inside < 0. ? (q.x > q.y ? vec2(1, 0) : vec2(0, 1)) : normalize(max(q, 1e-3));
  sum += w;
  way += w * g * sign(c) * clamp(1. + far / FLAT, 0., 1.);
  thick += w * FLAT;
  far = flood - p.y;
  w = exp(-far / MELT);
  sum += w;
  way += w * vec2(0, -1) * clamp(1. + far / FLAT, 0., 1.);
  thick += w * FLAT;
  far = p.y - roof;
  w = exp(-far / MELT);
  sum += w;
  way += w * vec2(0, 1) * clamp(1. + far / FLAT, 0., 1.);
  thick += w * FLAT;
  way /= sum;
  thick /= sum;
  return -MELT * log(sum);
}
// 0 on the text, 1 away from it
float clear(vec2 p, vec4 r) {
  vec2 d = max(r.xy - p, p - r.zw);
  return smoothstep(4., 26., length(max(d, 0.)) + min(max(d.x, d.y), 0.));
}
// How far inside a stroke of half width w; one that runs out ends, it does not turn into a hairline.
float stroke(float w, float off) { return w < .6 ? -1. : w - abs(off); }

void main() {
  vec2 p = vec2(gl_FragCoord.x, size.y * scale - gl_FragCoord.y) / scale, way;
  float thick, d = ink(p, way, thick), aa = .75 / scale, body = smoothstep(aa, -aa, d);
  if (body <= 0.) { color = vec4(0.); return; }
  float deep = -d, t = min(thick, FLAT), room = smoothstep(3., 24., min(p.y, size.y - p.y));
  for (int i = 0; i < texts; i++) room = min(room, clear(p, quiet[i]));
  vec2 dir = way / max(length(way), 1e-3);
  // Strokes along the edge, as an inker sets them: white where the light falls, the page's own colour on the far side.
  float lit = dot(dir, vec2(-.55, -.835)), dark = dot(dir, vec2(.72, .69)), at = min(.3 * t, 12.) + 5. * (noise(p * .028 + 17.) - .5);
  float white = stroke(min(.17 * t, 7.) * smoothstep(.12, .8, lit) * smoothstep(.34, .72, noise(p * .0155 + 3.)) * room, deep - at);
  float below = stroke(min(.065 * t, 2.6) * smoothstep(.2, .9, lit) * smoothstep(.42, .7, noise(p * .012 + 31.)) * room, deep - at - min(.32 * t, 15.));
  float rim = stroke(min(.1 * t, 3.8) * smoothstep(.15, .85, dark) * smoothstep(.3, .62, noise(p * .011 + 51.)) * room, deep - min(.24 * t, 8.));
  float page = smoothstep(-aa, aa, max(below, rim)), top = smoothstep(-aa, aa, white) * body;
  float alpha = max(body * (1. - page), top);
  color = vec4(vec3(top) + vec3(.039, .024, .063) * (alpha - top), alpha);
}`;

  constructor(canvas) {
    this.canvas = canvas;
    const gl = this.gl = canvas.getContext("webgl2", { premultipliedAlpha: true, antialias: false });
    if (!gl) return;
    const program = gl.createProgram();
    for (const [kind, source] of [[gl.VERTEX_SHADER, Ink.VERTEX], [gl.FRAGMENT_SHADER, Ink.FRAGMENT]]) {
      const shader = gl.createShader(kind);
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return;
    gl.useProgram(program);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const slot = gl.getAttribLocation(program, "at");
    gl.enableVertexAttribArray(slot);
    gl.vertexAttribPointer(slot, 2, gl.FLOAT, false, 0, 0);
    const grain = new Float32Array(256 * 256);
    for (let i = 0, a = 7; i < grain.length; i++) { a = Math.imul(a ^ (a >>> 15), 0x2c1b3c6d) + 0x9e3779b9 | 0; grain[i] = ((a ^ (a >>> 13)) >>> 0) / 4294967296; }
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.R16F, 256, 256, 0, gl.RED, gl.FLOAT, grain);
    for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.REPEAT], [gl.TEXTURE_WRAP_T, gl.REPEAT]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
    this.u = Object.fromEntries(["size", "scale", "time", "count", "seg", "rad", "box", "texts", "quiet", "flood", "roof"].map(n => [n, gl.getUniformLocation(program, n)]));
    this.sharp = Math.min(devicePixelRatio || 1, 1.5);
    this.alive = true;
  }

  size() {
    const r = this.canvas.getBoundingClientRect();
    [this.W, this.H] = [r.width, r.height];
    this.canvas.width = Math.round(r.width * this.sharp);
    this.canvas.height = Math.round(r.height * this.sharp);
  }

  /** Tile by tile, each with only the limbs near it: most of the page costs nothing. */
  draw({ limbs, box = [-9e3, -9e3, 0, 0], quiet = [], flood = 9e3, roof = -9e3, time = 0 }) {
    const { gl, u, W, H } = this;
    if (!this.alive || !W) return;
    const s = this.canvas.width / W, near = Ink.REACH;
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.disable(gl.SCISSOR_TEST);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.enable(gl.SCISSOR_TEST);
    gl.uniform2f(u.size, W, H);
    gl.uniform1f(u.scale, s);
    gl.uniform1f(u.time, time);
    gl.uniform4fv(u.box, box);
    gl.uniform1f(u.flood, flood);
    gl.uniform1f(u.roof, roof);
    const seg = new Float32Array(Ink.LIMBS * 4), rad = new Float32Array(Ink.LIMBS * 2), apart = (l, t, r, b, x, y, x1, y1) => r < x || l > x1 || b < y || t > y1;
    for (let y = 0; y < H; y += Ink.TILE) for (let x = 0; x < W; x += Ink.TILE) {
      const r = x + Ink.TILE, b = y + Ink.TILE;
      let n = 0;
      for (const [ax, ay, bx, by, ra, rb] of limbs) {
        const fat = Math.max(ra, rb) + near;
        if (n === Ink.LIMBS || apart(Math.min(ax, bx) - fat, Math.min(ay, by) - fat, Math.max(ax, bx) + fat, Math.max(ay, by) + fat, x, y, r, b)) continue;
        seg.set([ax, ay, bx, by], n * 4);
        rad.set([ra, rb], n++ * 2);
      }
      const [bx, by, bw, bh] = box, noted = !apart(bx - bw - near, by - bh - near, bx + bw + near, by + bh + near, x, y, r, b);
      if (!n && !noted && b < flood - near && y > roof + near) continue;
      const said = quiet.filter(q => !apart(q.l - 26, q.t - 26, q.r + 26, q.b + 26, x, y, r, b)).slice(0, Ink.TEXTS);
      gl.uniform1i(u.texts, said.length);
      if (said.length) gl.uniform4fv(u.quiet, said.flatMap(q => [q.l, q.t, q.r, q.b]));
      gl.uniform1i(u.count, n);
      if (n) { gl.uniform4fv(u.seg, seg.subarray(0, n * 4)); gl.uniform2fv(u.rad, rad.subarray(0, n * 2)); }
      const [x0, x1, y0, y1] = [x * s, r * s, (H - b) * s, (H - y) * s].map(Math.round);
      gl.scissor(x0, y0, x1 - x0, y1 - y0);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }
  }

  // ---- limbs, each [from x, from y, to x, to y, thick, thick]
  static #bend(out, a, c, b, n, r) {
    const on = (t, k) => (1 - t) ** 2 * a[k] + 2 * t * (1 - t) * c[k] + t * t * b[k];
    for (let i = 0; i < n; i++) out.push([on(i / n, 0), on(i / n, 1), on((i + 1) / n, 0), on((i + 1) / n, 1), r(i / n), r((i + 1) / n)]);
  }
  /** One that runs out into a tip. */
  static tendril(out, a, c, b, thick, tip) { Ink.#bend(out, a, c, b, 5, t => tip + (thick - tip) * (1 - t) ** 1.5); }
  /** One that holds something at both ends, and is thin where it is pulled. */
  static arm(out, a, c, b, from, to) { Ink.#bend(out, a, c, b, 6, t => (from + (to - from) * t) * (1 - .45 * Math.sin(Math.PI * t))); }
}

const calm = matchMedia("(prefers-reduced-motion: reduce)");
const inside = (el, frame) => {
  const r = el.getBoundingClientRect(), o = frame.getBoundingClientRect();
  return { l: r.left - o.left, r: r.right - o.left, t: r.top - o.top, b: r.bottom - o.top, x: (r.left + r.right) / 2 - o.left, y: (r.top + r.bottom) / 2 - o.top, h: r.height };
};

// ---------------------------------------------------------------- the first screen
const Memory = (() => {
  const hero = document.querySelector(".hero"), note = document.querySelector(".carry"), bolt = document.getElementById("bolt");
  const ink = new Ink(document.getElementById("creature"));
  const title = hero.querySelector("h1 span"), words = [...hero.querySelectorAll(".pitch > *, .hosts legend, .hosts span"), note];
  let home = null, texts = [], lines = null, grip = null, goal = null, target = null, swing = { x: 0, y: 0, vx: 0, vy: 0 };
  let clock = 0, last = 0, awake = 0, frame = 0;

  function limbs() {
    const out = [], { W, H } = ink, b = home, wide = W > 860, sway = Math.sin(clock * .9) * 3, r = grip.h / 2 + 4;
    const from = wide ? [b.l + 34, b.t + 74] : [W - 46, b.t - 22], to = [grip.r + 6, grip.y];
    const mid = [(wide ? (from[0] + to[0]) / 2 : Math.max(to[0] + 90, W - 14)) + swing.x, (from[1] + to[1]) / 2 + (wide ? 26 : 0) + swing.y];
    if (wide) {
      // it comes in from the right edge of the page
      out.push([W + 60, b.t - 30, b.r - 20, b.t + 50, 170, 80], [W + 40, b.b, b.x, b.b + 50, 180, 90], [W + 30, H, W - 90, H, 120, 60], [b.l + 50, b.t + 40, b.l + 40, b.b - 10, 56, 66]);
      // up beside the headline where there is room, and never over it
      const beside = W - lines.r, under = lines.b + 34;
      if (beside > 96) Ink.tendril(out, [W + 10, b.t - 50], [W - 24, 250], [W - Math.min(112, beside * .62) + sway, 92], 104, 3);
      else Ink.tendril(out, [W + 20, b.t - 30], [W - 20, under + 60], [W - 74 + sway, under], 84, 2.5);
      Ink.tendril(out, [W - 50, b.t - 50], [W - 176, Math.max(under + 12, b.t - 196)], [W - 306, Math.max(under + 40, b.t - 106) + sway], 52, 2);
      Ink.tendril(out, [b.x + 40, b.t], [b.x - 60, b.t - 118], [b.x - 176 - sway, b.t - 74], 34, 2);
      Ink.tendril(out, [b.l + 40, b.b - 6], [b.l - 70, b.b + 74], [b.l - 164, b.b + 22 + sway], 44, 2.5);
      Ink.tendril(out, [b.l + 130, H], [b.l - 90, H - 30], [b.l - 250, H - 122 - sway], 92, 3);
      const far = Math.min(1, Math.hypot(from[0] - to[0], from[1] - to[1]) / 620);
      Ink.arm(out, from, mid, to, 46 - 16 * far, r * .8);
      Ink.tendril(out, [from[0] + 6, from[1] + 84], [mid[0] + 30, mid[1] + 104 + sway], [to[0] - 30, to[1] + 6], 22, 3);
      Ink.tendril(out, [from[0] + 4, from[1] - 50], [mid[0] + 20, mid[1] - 96 - sway], [to[0] - 40, to[1] - 8], 17, 2.6);
    } else {
      Ink.arm(out, from, mid, to, 34, r * .7);
      Ink.tendril(out, [W + 6, b.t - 10], [W + 8, mid[1] + 60], [W - 26 + sway, Math.max(to[1] + 40, b.t - 250)], 40, 2.4);
      Ink.tendril(out, [W * .56, b.t], [W * .58, b.t - 60], [W * .5 + sway, b.t - 96], 34, 2.2);
    }
    for (const [x, lean, h, thick] of [[.045, 26, 66, 20], [.13, -18, 38, 15], [.31, 34, 86, 26], [.43, -22, 46, 17]]) {
      const floor = wide ? H : b.t - 16, k = wide ? 1 : .6;
      Ink.tendril(out, [W * x, floor], [W * x + lean * .2, floor - h * .6 * k], [W * x + lean, floor - h * k + sway], thick * k + 4, 1.8);
    }
    // round the word it holds, with claws past it
    const w = grip.r - grip.l;
    out.push([grip.l + 6, grip.y, grip.r + 8, grip.y, r, r + 1]);
    Ink.tendril(out, [grip.l + 22, grip.y - r * .55], [grip.l - 6, grip.y - r - 16], [grip.l - 52, grip.y - r - 8 - sway], 9, .7);
    Ink.tendril(out, [grip.l + 6, grip.y - 3], [grip.l - 44, grip.y - 8], [grip.l - 86 + sway, grip.y + 12], 10, .7);
    Ink.tendril(out, [grip.l + 18, grip.y + r * .55], [grip.l - 10, grip.y + r + 12], [grip.l - 44, grip.y + r + 30 + sway], 8, .7);
    Ink.tendril(out, [grip.l + w * .7, grip.y - r * .6], [grip.l + w * .66, grip.y - r - 14], [grip.l + w * .5, grip.y - r - 20], 7, .7);
    Ink.tendril(out, [grip.l + w * .34, grip.y + r * .6], [grip.l + w * .3, grip.y + r + 10], [grip.l + w * .16, grip.y + r + 15], 7, .7);
    return out;
  }

  function draw() {
    if (!home || !grip) return;
    const wide = ink.W > 860;
    ink.draw({
      limbs: limbs(), time: clock, flood: wide ? ink.H - 40 : home.t - 20,
      box: [home.x, home.y, (home.r - home.l) / 2 + 30, (home.b - home.t) / 2 + 26],
      quiet: texts,
    });
  }

  function step(now) {
    const dt = Math.min(.04, Math.max(.001, (now - last) / 1000)); // the first frame can carry an earlier time
    last = now;
    clock += dt;
    let moving = 0;
    for (const k of ["l", "r", "y", "h"]) {
      const gap = goal[k] - grip[k];
      grip[k] += gap * (1 - Math.exp(-dt * 17));
      moving = Math.max(moving, Math.abs(gap));
    }
    // the middle of the arm comes after, and swings back
    const pull = { x: (goal.r - grip.r) * -.35, y: (goal.y - grip.y) * -.5 };
    for (const a of ["x", "y"]) {
      swing["v" + a] += ((pull[a] - swing[a]) * 150 - swing["v" + a] * 11) * dt;
      swing[a] += swing["v" + a] * dt;
      moving = Math.max(moving, Math.abs(swing[a]));
    }
    if (moving > .5) awake = Math.max(awake, clock + .5);
    draw();
    frame = clock < awake && !document.hidden ? requestAnimationFrame(step) : 0;
  }
  function wake(seconds) {
    if (calm.matches) return;
    awake = Math.max(awake, clock + seconds);
    if (!frame) { last = performance.now(); frame = requestAnimationFrame(step); }
  }

  /** One jagged stroke from the mass to the word it jumps to. */
  function strike(to) {
    const wide = ink.W > 860, from = wide ? [home.l + 20, home.t + 60] : [ink.W - 46, home.t - 20];
    const dx = to.r + 4 - from[0], dy = to.y - from[1], len = Math.hypot(dx, dy) || 1, n = 7, there = [], back = [];
    for (let i = 0; i <= n; i++) {
      const t = i / n, off = i && i < n ? (i % 2 ? 1 : -1) * (13 + Math.random() * 19) : 0, w = 8.5 * (1 - t) + .8;
      const x = from[0] + dx * t - dy / len * off, y = from[1] + dy * t + dx / len * off;
      there.push(`${(x - dy / len * w).toFixed(1)} ${(y + dx / len * w).toFixed(1)}`);
      back.unshift(`${(x + dy / len * w).toFixed(1)} ${(y - dx / len * w).toFixed(1)}`);
    }
    bolt.setAttribute("d", `M${there.join("L")}L${back.join("L")}Z`);
    bolt.animate([{ opacity: 1 }, { opacity: 1, offset: .55 }, { opacity: 0 }], { duration: 260 });
  }

  /** Take hold of a word on the page. */
  function hold(el, jump = true) {
    if (!ink.alive) return;
    target = el;
    const { l, r, y, h } = inside(el, hero);
    goal = { l, r, y, h };
    if (!grip || !jump || calm.matches) {
      grip = { ...goal };
      swing = { x: 0, y: 0, vx: 0, vy: 0 };
      draw();
      return;
    }
    if (Math.abs(y - grip.y) + Math.abs(r - grip.r) > 4) strike(goal);
    wake(5);
  }
  function measure() {
    if (!ink.alive) return;
    ink.size();
    home = inside(note, hero);
    const o = hero.getBoundingClientRect(), rows = [...title.getClientRects()].map(r => ({ l: r.left - o.left, r: r.right - o.left, t: r.top - o.top + r.height * .12, b: r.bottom - o.top - r.height * .06 }));
    lines = { r: Math.max(...rows.map(r => r.r)), b: Math.max(...rows.map(r => r.b)) };
    texts = [...rows, ...words.map(el => inside(el, hero))];
    if (target) hold(target, false);
  }
  document.addEventListener("visibilitychange", () => { if (!document.hidden && target) wake(2); });
  return { hold, measure, alive: Boolean(ink.alive) };
})();

// ---------------------------------------------------------------- the edges between the sections
/** Drips as a bar chart: each one hangs as far down as a warning still counts at that age. */
const Drips = (() => {
  const chart = document.querySelector(".fade"), canvas = chart.querySelector("canvas"), bars = [...chart.querySelectorAll("li")];
  const ink = new Ink(canvas);
  let grown = calm.matches ? 1 : 0, start = 0;
  function draw() {
    const limbs = [], full = parseFloat(getComputedStyle(chart).getPropertyValue("--full")), roof = 26;
    for (const bar of bars) {
      const weight = +bar.dataset.weight, long = weight * full * grown, r = inside(bar, canvas), x = r.l + Math.min(46, (r.r - r.l) * .3), thick = 20 + 20 * weight, drop = thick * .72;
      if (!weight || long < 4) continue;
      limbs.push([x, 0, x, roof + long * .5, thick * 1.35, thick * .44], [x, roof + long * .45, x, roof + Math.max(long - drop, long * .5), thick * .44, drop]);
    }
    ink.draw({ limbs, roof });
  }
  function grow(now) {
    start ||= now;
    const t = Math.min(1, (now - start) / 1100);
    grown = 1 - (1 - t) ** 4;
    draw();
    if (t < 1) requestAnimationFrame(grow);
  }
  if (ink.alive && !grown) new IntersectionObserver((seen, watch) => {
    if (!seen.some(s => s.isIntersecting)) return;
    watch.disconnect();
    requestAnimationFrame(grow);
  }, { threshold: .35 }).observe(chart);
  return { measure() { if (ink.alive) { ink.size(); draw(); } } };
})();

/** Black that rises into the last section before the end of the page. */
const Floor = (() => {
  const ink = new Ink(document.getElementById("floor"));
  function measure() {
    if (!ink.alive) return;
    ink.size();
    const { W, H } = ink, limbs = [], many = Math.max(5, Math.round(W / 130));
    for (let i = 0; i <= many; i++) {
      const wild = k => { const v = Math.sin((i + 1) * k) * 43758.5453; return v - Math.floor(v); };
      const x = W * (i + wild(12.9) * .7 - .3) / many, tall = 16 + wild(78.2) ** 2 * (H - 48), lean = (wild(37.7) - .5) * 90;
      Ink.tendril(limbs, [x, H + 8], [x + lean * .15, H - tall * .6], [x + lean, H - tall], 18 + tall * .22, 1.6);
    }
    ink.draw({ limbs, flood: H - 16, time: 4 });
  }
  return { measure };
})();

document.documentElement.classList.toggle("alive", Memory.alive);
function measureAll() { Memory.measure(); Drips.measure(); Floor.measure(); }
let resizing = 0;
addEventListener("resize", () => { clearTimeout(resizing); resizing = setTimeout(measureAll, 60); });

// ---------------------------------------------------------------- choosing an agent
{
  const hosts = document.getElementById("hosts"), who = document.getElementById("who"), get = document.querySelector(".hero .get");
  const chosen = () => hosts.querySelector(":checked + span");
  let story = 0, back = 0;
  document.fonts.ready.then(() => {
    measureAll();
    // as the headline says: from the agent that learned it to the one you open next
    const first = hosts.querySelector("span"), quiet = calm.matches || chosen() === first;
    Memory.hold(quiet ? chosen() : first, false);
    if (!quiet) story = setTimeout(() => Memory.hold(chosen()), 900);
  });
  hosts.addEventListener("change", () => {
    clearTimeout(story);
    who.textContent = chosen().textContent;
    Memory.hold(chosen());
  });
  const reach = () => { clearTimeout(story); clearTimeout(back); Memory.hold(get); };
  const leave = () => { clearTimeout(back); back = setTimeout(() => Memory.hold(chosen()), 260); };
  get.addEventListener("pointerenter", e => { if (e.pointerType === "mouse") reach(); });
  get.addEventListener("pointerleave", e => { if (e.pointerType === "mouse") leave(); });
  get.addEventListener("focus", () => { if (get.matches(":focus-visible")) reach(); });
  get.addEventListener("blur", leave);
}
