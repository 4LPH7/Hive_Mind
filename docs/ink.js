"use strict";
// Black liquid on a black page: only the light on it is drawn. Limbs melt into each other, a lamp up on the left and violet
// light from behind reflect in them, and lightning lights them. One WebGL2 pass, no picture files, no library.
// The website and the Hive app both use this file; keep the two copies the same.

class Ink {
  static LIMBS = 48; // near one tile
  static TEXTS = 6;
  static SPARKS = 36;
  static TILE = 112;
  static REACH = 60; // further away than this a limb changes nothing

  static VERTEX = `#version 300 es
in vec2 at; void main() { gl_Position = vec4(at, 0., 1.); }`;

  static FRAGMENT = `#version 300 es
precision highp float;
uniform vec2 size, look;            // look: where the light leans, -1 to 1
uniform float scale, time;
uniform int count;
uniform vec4 seg[${Ink.LIMBS}];     // a limb from xy to zw
uniform vec2 rad[${Ink.LIMBS}];     // how thick it is at both ends
uniform vec4 box;                   // where the note is: centre, half size
uniform int texts;
uniform vec4 quiet[${Ink.TEXTS}];   // text over the ink: the surface is flat there, so no light falls on it
uniform sampler2D grain;            // 256 x 256 random numbers
uniform float flood, roof;          // ink from below this line, and above this one
uniform int sparks;
uniform vec4 spark[${Ink.SPARKS}];  // pieces of a flash, from xy to zw
uniform float power[${Ink.SPARKS}]; // how strong each piece is
uniform float charge;               // how bright it is
uniform vec3 pulse;                 // light that travels inside the ink: where, how bright
out vec4 color;

const vec3 VIOLET = vec3(.427, .157, 1.), LILAC = vec3(.8, .7, 1.);
const float MELT = 10., FLAT = 52., ROUND = 46.;

float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p);
  return texture(grain, (i + f * f * (3. - 2. * f) + .5) / 256.).r;
}
// Distance to the ink (negative inside) and how far off the middle of its limb a point is, which gives the round normal.
float ink(vec2 p, out vec2 way) {
  p += (vec2(noise(p * .012 + vec2(0., time * .21)), noise(p * .012 + vec2(9., -time * .17))) - .5) * 22.;
  float sum = 0., far, w;
  way = vec2(0.);
  for (int i = 0; i < count; i++) {
    vec2 a = seg[i].xy, ab = seg[i].zw - a;
    float h = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-3), 0., 1.), r = mix(rad[i].x, rad[i].y, h);
    vec2 to = p - a - ab * h;
    w = exp((r - length(to)) / MELT);
    sum += w;
    way += w * to;
  }
  vec2 c = p - box.xy, q = abs(c) - box.zw + ROUND;
  float inside = min(max(q.x, q.y), 0.);
  far = length(max(q, 0.)) + inside - ROUND;
  w = exp(-far / MELT);
  vec2 g = inside < 0. ? (q.x > q.y ? vec2(1, 0) : vec2(0, 1)) : normalize(max(q, 1e-3));
  sum += w;
  way += w * g * sign(c) * clamp(FLAT + far, 0., FLAT);
  far = flood - p.y;
  w = exp(-far / MELT);
  sum += w;
  way += w * vec2(0, -1) * clamp(FLAT + far, 0., FLAT);
  far = p.y - roof;
  w = exp(-far / MELT);
  sum += w;
  way += w * vec2(0, 1) * clamp(FLAT + far, 0., FLAT);
  way /= sum;
  return -MELT * log(sum);
}
// 0 on the text, 1 away from it
float clear(vec2 p, vec4 r) {
  vec2 d = max(r.xy - p, p - r.zw);
  return smoothstep(0., clamp((r.w - r.y) * .34, 14., 40.), length(max(d * vec2(.55, 1.), 0.)));
}
// A lamp with straight sides, seen in the direction r.
float lamp(vec3 r, vec3 at, vec3 side, vec2 half_, float soft) {
  float z = dot(r, at);
  if (z <= .02) return 0.;
  vec2 q = abs(vec2(dot(r, side), dot(r, cross(at, side))) / z) - half_;
  float in_ = max(q.x / half_.x, q.y / half_.y); // -1 in the middle, 0 at the edge
  return smoothstep(soft, -soft, max(q.x, q.y)) * (.62 - .38 * max(in_, -1.));
}
float reach(vec2 p, vec4 s) {
  vec2 ab = s.zw - s.xy;
  return length(p - s.xy - ab * clamp(dot(p - s.xy, ab) / max(dot(ab, ab), 1e-3), 0., 1.));
}

void main() {
  vec2 p = vec2(gl_FragCoord.x, size.y * scale - gl_FragCoord.y) / scale, way;
  float d = ink(p, way), aa = .75 / scale, body = smoothstep(aa, -aa, d), bolt = 1e4, core = 0., halo_ = 0.;
  vec3 col = vec3(0.);
  for (int i = 0; i < sparks; i++) {
    float far = reach(p, spark[i]), w = 1.9 * power[i] * charge;
    bolt = min(bolt, far / power[i]);
    core = max(core, smoothstep(w + .9, w - .6, far) * min(1., 3. * charge));
    halo_ = max(halo_, power[i] * exp(-far / (5. + 9. * power[i])));
  }
  if (body > 0.) {
    float plain = 1., end = smoothstep(0., 26., min(p.y, size.y - p.y)), flash = charge * exp(-bolt / 80.);
    float off = length(way), wide = off + max(-d, 0.), px = 2.6 * aa / max(wide, 1.);
    for (int i = 0; i < texts; i++) plain = min(plain, clear(p, quiet[i]));
    // the skin is never quite even
    way /= max(wide, 1e-3);
    float round_ = min(length(way), .999), rim = 1. - sqrt(1. - round_ * round_);
    way *= plain;
    vec2 k = p * .019 + vec2(time * .1, -time * .07);
    float n0 = noise(k), m = noise(k * 2.6 + 40.), e = .5;
    vec2 bump = vec2(noise(k + vec2(e, 0.)) - n0, noise(k + vec2(0., e)) - n0) * .7
              + vec2(noise(k * 2.6 + vec2(40. + e, 40.)) - m, noise(k * 2.6 + vec2(40., 40. + e)) - m) * .22;
    vec2 t = way + bump * smoothstep(3., 46., wide) * (1. - .55 * smoothstep(70., 170., wide)) * plain;
    float tt = min(dot(t, t), .998);
    vec3 n = vec3(t * sqrt(tt / max(dot(t, t), 1e-4)), sqrt(1. - tt)), r = vec3(2. * n.z * n.xy, 2. * n.z * n.z - 1.);
    float edge = 1. - n.z, side = dot(n.xy, vec2(.62, .5)) + .1;
    vec3 key = normalize(vec3(-.42 + look.x * .5, -.78 + look.y * .36, .5)), across = normalize(cross(vec3(0., 0., 1.), key));
    float window = lamp(r, key, across, vec2(1.15, .17), .03 + px), halo = lamp(r, key, across, vec2(1.6, .6), .7);
    vec3 tube = normalize(vec3(.7, .66 - look.y * .2, .16)), up = vec3(0., 0., 1.);
    float strip = lamp(r, tube, up, vec2(.055, .9), .03 + px) + lamp(r, normalize(tube + vec3(0., 0., .34)), up, vec2(.03, .7), .03 + px) * .45;
    vec3 light = vec3(.96, .94, 1.) * window + VIOLET * halo * .2;
    light += mix(VIOLET, LILAC, .3) * strip;
    light += VIOLET * (pow(rim, 3.4) * (.9 + .8 * smoothstep(-.3, .7, side)) * mix(.6, 1., plain) + edge * edge * .07);
    light += LILAC * flash * (.05 + 1.5 * edge * edge + .8 * halo);
    // the light inside
    float vein = pow(1. - abs(2. * noise(p * .034 + vec2(time * .5, 3.)) - 1.), 9.), glow = pulse.z * exp(-dot(p - pulse.xy, p - pulse.xy) / 4200.);
    col = body * end * (light + (VIOLET * .5 + LILAC * vein * 1.2) * glow * mix(.3, 1., plain));
  }
  // the flash itself only adds light
  col += mix(VIOLET, vec3(1.), smoothstep(.1, .7, charge)) * core + charge * (mix(VIOLET, LILAC, .5) * halo_ * .8 + VIOLET * exp(-bolt / 38.) * .4);
  // almost black is black: an OLED pixel that is nearly off smears when it moves
  color = vec4(clamp((col - .022) * 1.0225, 0., 1.), body);
}`;

  static #UNIFORMS = ["size", "look", "scale", "time", "count", "seg", "rad", "box", "texts", "quiet", "flood", "roof", "sparks", "spark", "power", "charge", "pulse"];

  /** `changed` is called when it can draw (`alive`) or cannot (`dead`): at the start, and when the graphics card takes the
   * picture away or gives it back. */
  constructor(canvas, changed = () => {}) {
    Object.assign(this, { canvas, changed, alive: false, dead: false });
    this.#build();
    canvas.addEventListener("webglcontextlost", e => { e.preventDefault(); this.#is(false); });
    canvas.addEventListener("webglcontextrestored", () => this.#build());
  }
  #is(alive) {
    [this.alive, this.dead] = [alive, !alive];
    this.changed();
  }

  /** The graphics driver translates the program on its own time, and the page goes on meanwhile. */
  #build() {
    const gl = this.gl = this.canvas.getContext("webgl2", { premultipliedAlpha: true, antialias: false });
    if (!gl) { queueMicrotask(() => this.#is(false)); return; }
    const program = gl.createProgram(), beside = gl.getExtension("KHR_parallel_shader_compile");
    for (const [kind, source] of [[gl.VERTEX_SHADER, Ink.VERTEX], [gl.FRAGMENT_SHADER, Ink.FRAGMENT]]) {
      const shader = gl.createShader(kind);
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    const wait = () => {
      if (beside && !gl.isContextLost() && !gl.getProgramParameter(program, beside.COMPLETION_STATUS_KHR)) setTimeout(wait, 12);
      else this.#is(this.#prepare(program));
    };
    setTimeout(wait);
  }
  #prepare(program) {
    const { gl } = this;
    if (gl.isContextLost() || !gl.getProgramParameter(program, gl.LINK_STATUS)) return false;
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
    this.u = Object.fromEntries(Ink.#UNIFORMS.map(n => [n, gl.getUniformLocation(program, n)]));
    this.sharp = Math.min(devicePixelRatio || 1, 1.5);
    return true;
  }

  size() {
    const r = this.canvas.getBoundingClientRect();
    [this.W, this.H] = [r.width, r.height];
    this.canvas.width = Math.round(r.width * this.sharp);
    this.canvas.height = Math.round(r.height * this.sharp);
  }

  /** Tile by tile, each with only the limbs near it: most of the page costs nothing. */
  draw({ limbs, box = [-9e3, -9e3, 0, 0], quiet = [], flood = 9e3, roof = -9e3, time = 0, look = [0, 0], sparks = [], charge = 0, pulse = [0, 0, 0] }) {
    const { gl, u, W, H } = this;
    if (!this.alive || !W) return;
    const s = this.canvas.width / W, near = Ink.REACH;
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.disable(gl.SCISSOR_TEST);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.enable(gl.SCISSOR_TEST);
    gl.uniform2f(u.size, W, H);
    gl.uniform2fv(u.look, look);
    gl.uniform1f(u.scale, s);
    gl.uniform1f(u.time, time);
    gl.uniform4fv(u.box, box);
    gl.uniform1f(u.flood, flood);
    gl.uniform1f(u.roof, roof);
    gl.uniform3fv(u.pulse, pulse);
    const flash = charge > .01 ? sparks.slice(0, Ink.SPARKS) : [];
    gl.uniform1i(u.sparks, flash.length);
    gl.uniform1f(u.charge, flash.length ? charge : 0);
    if (flash.length) { gl.uniform4fv(u.spark, flash.flatMap(f => f.slice(0, 4))); gl.uniform1fv(u.power, flash.map(f => f[4])); }
    const seg = new Float32Array(Ink.LIMBS * 4), rad = new Float32Array(Ink.LIMBS * 2), apart = (l, t, r, b, x, y, x1, y1) => r < x || l > x1 || b < y || t > y1;
    for (let y = 0; y < H; y += Ink.TILE) for (let x = 0; x < W; x += Ink.TILE) {
      const r = x + Ink.TILE, b = y + Ink.TILE, away = ([ax, ay, bx, by], fat) => apart(Math.min(ax, bx) - fat, Math.min(ay, by) - fat, Math.max(ax, bx) + fat, Math.max(ay, by) + fat, x, y, r, b);
      let n = 0;
      for (const limb of limbs) {
        if (n === Ink.LIMBS || away(limb, Math.max(limb[4], limb[5]) + near)) continue;
        seg.set(limb.slice(0, 4), n * 4);
        rad.set(limb.slice(4), n++ * 2);
      }
      const [bx, by, bw, bh] = box, noted = !apart(bx - bw - near, by - bh - near, bx + bw + near, by + bh + near, x, y, r, b);
      if (!n && !noted && b < flood - near && y > roof + near && !flash.some(f => !away(f, 120))) continue;
      const said = quiet.filter(q => !apart(q.l - 74, q.t - 42, q.r + 74, q.b + 42, x, y, r, b)) // as far as `clear` reaches
        .slice(0, Ink.TEXTS);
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
  static #bend(out, a, c, b, n, thick, off = () => 0) {
    const at = t => {
      const u = 1 - t, dx = 2 * u * (c[0] - a[0]) + 2 * t * (b[0] - c[0]), dy = 2 * u * (c[1] - a[1]) + 2 * t * (b[1] - c[1]), len = Math.hypot(dx, dy) || 1, o = off(t);
      return [u * u * a[0] + 2 * t * u * c[0] + t * t * b[0] - dy / len * o, u * u * a[1] + 2 * t * u * c[1] + t * t * b[1] + dx / len * o];
    };
    for (let i = 0; i < n; i++) out.push([...at(i / n), ...at((i + 1) / n), thick(i / n), thick((i + 1) / n)]);
  }
  /** One that runs out into a tip. */
  static tendril(out, a, c, b, thick, tip, n = 5) { Ink.#bend(out, a, c, b, n, t => tip + (thick - tip) * (1 - t) ** 1.5); }
  /** One that holds something at both ends, and is thin where it is pulled. */
  static arm(out, a, c, b, from, to, pinch = .45) { Ink.#bend(out, a, c, b, 7, t => (from + (to - from) * t) * (1 - pinch * Math.sin(Math.PI * t))); }
  /** A thread that winds around an arm. */
  static sinew(out, a, c, b, wide, turn, thick) { Ink.#bend(out, a, c, b, 8, t => thick * (1.5 - Math.sin(Math.PI * t) * .8), t => Math.sin(Math.PI * t) * wide * Math.sin(turn + t * 4.6)); }
  /** The pieces of a flash, [from, to, power], in the order it grows: halved again and again, with side branches. */
  static bolt(a, b, wild = .13) {
    const split = (a, b, deep, off) => {
      if (!deep) return [[...a, ...b]];
      const t = .4 + Math.random() * .2, o = (Math.random() - .5) * 2 * off, m = [a[0] + (b[0] - a[0]) * t - (b[1] - a[1]) * o, a[1] + (b[1] - a[1]) * t + (b[0] - a[0]) * o];
      return [...split(a, m, deep - 1, off), ...split(m, b, deep - 1, off)];
    };
    const main = split(a, b, 4, wild * 1.6).map(p => [...p, 1]), out = [];
    main.forEach((p, i) => {
      out.push(p);
      if (![3, 7, 11].includes(i)) return;
      const [x, y] = [p[2], p[3]], turn = (i % 2 ? .75 : -.75) * (Math.random() < .5 ? 1 : -1), long = .24 + Math.random() * .16, dx = (b[0] - a[0]) * long, dy = (b[1] - a[1]) * long;
      split([x, y], [x + dx * Math.cos(turn) - dy * Math.sin(turn), y + dx * Math.sin(turn) + dy * Math.cos(turn)], 2, wild * 2).forEach((q, k) => out.push([...q, .62 - k * .13]));
    });
    return out;
  }
}

// ---------------------------------------------------------------- moving it
const calm = matchMedia("(prefers-reduced-motion: reduce)");
const inside = (el, frame) => {
  const r = el.getBoundingClientRect(), o = frame.getBoundingClientRect();
  return { l: r.left - o.left, r: r.right - o.left, t: r.top - o.top, b: r.bottom - o.top, x: (r.left + r.right) / 2 - o.left, y: (r.top + r.bottom) / 2 - o.top, h: r.height };
};
const mix = (a, b, t) => a + (b - a) * t;
const soft = t => t * t * (3 - 2 * t);

/** A number on a spring. */
class Spring {
  constructor(stiff, damp) { Object.assign(this, { x: 0, v: 0, goal: 0, stiff, damp }); }
  step(dt) {
    this.v += ((this.goal - this.x) * this.stiff - this.v * this.damp) * dt;
    this.x += this.v * dt;
    return Math.abs(this.goal - this.x) + Math.abs(this.v) * .08;
  }
  still() { this.x = this.goal; this.v = 0; }
}

// ---------------------------------------------------------------- one clock for all pictures; it stops when nothing moves
const Loop = (() => {
  const scenes = [], tide = new Spring(120, 9);
  let frame = 0, last = 0, top = scrollY;
  function tick(now) {
    const dt = Math.min(.04, Math.max(.001, (now - last) / 1000)); // the first frame can carry an earlier time
    last = now;
    let busy = tide.step(dt) > .3;
    for (const s of scenes) if (s.shown && s.step(dt)) busy = true;
    frame = busy && !document.hidden ? requestAnimationFrame(tick) : 0;
  }
  function wake() {
    if (frame || calm.matches || document.hidden) return;
    last = performance.now();
    frame = requestAnimationFrame(tick);
  }
  addEventListener("scroll", () => {
    const by = scrollY - top;
    top = scrollY;
    if (calm.matches || Math.abs(by) > innerHeight) return;
    tide.v = Math.max(-520, Math.min(520, tide.v + by * 5));
    wake();
  }, { passive: true });
  document.addEventListener("visibilitychange", wake);
  const watch = new IntersectionObserver(seen => {
    for (const s of seen) {
      const scene = scenes.find(x => x.canvas === s.target);
      scene.shown = s.isIntersecting;
      if (scene.shown) scene.start?.();
    }
    wake();
  }, { rootMargin: "50%" });
  return { tide, wake, add(scene) { scenes.push(scene); watch.observe(scene.canvas); } };
})();
/** Tell the style sheet whether the liquid can be drawn. */
const mark = ink => { for (const [name, on] of [["alive", ink.alive], ["plain", ink.dead]]) document.documentElement.classList.toggle(name, on); };
