"use strict";
// Liquid glass over ribbons of light, in one WebGL2 canvas behind the words of a page. The light is the memory, and a pane
// that is `lit` carries that light in itself: so every connected agent shows the same one. Everything else is black.
// The website and the window of the Hive program both use this file.
//
// Two components of React Bits (reactbits.dev, (c) David Haz, MIT + Commons Clause, see licenses.txt) are the base:
// "Color Bends" for the ribbons, and "Glass Surface" for the shape of a pane, how it bends light at its edge, melts into the
// next one and gives way under a finger. Both are reworked for this canvas, without React.

const RIBBONS = `
const vec3 DEEP = vec3(.2, .03, .74), VIOLET = vec3(.427, .157, 1.), LILAC = vec3(.62, .48, 1.);
vec3 ribbons(vec2 p, float t, float turn, float zoom, float band) {
  vec2 q = vec2(p.x * cos(turn) - p.y * sin(turn), p.x * sin(turn) + p.y * cos(turn)) / zoom;
  q /= .5 + .2 * dot(q, q);
  q += .2 * cos(t) - 7.56;
  vec3 sum = vec3(0.);
  for (int i = 0; i < 3; i++) {
    q -= .01;
    vec2 r = sin(1.5 * q.yx + 2. * cos(q));
    float m = length(r + sin(5. * r.y - 3. * t + float(i) * .9) / 4.), w = 1. - exp(-band / exp(band * m));
    sum += (i == 0 ? DEEP : i == 1 ? VIOLET : LILAC) * w * (i == 2 ? w * .8 : 1.);
  }
  return sum;
}`;

class Glass {
  static PANES = 12; // in one group
  static SPOTS = 6; // flares at the same time

  static VERTEX = `#version 300 es
in vec2 at; void main() { gl_Position = vec4(at, 0., 1.); }`;

  static LIGHT = `#version 300 es
precision highp float;
uniform vec2 size, pixels;       // of the canvas in CSS pixels, and of this picture
uniform vec4 view;               // the middle and the size of what the light is made for
uniform vec4 area[3];            // where light may be: centre and radius
uniform vec4 look;               // turn, zoom, how sharp the bands are, how bright
uniform vec2 lean;               // it follows the pointer a little
uniform float time;
out vec4 color;
${RIBBONS}
void main() {
  vec2 p = vec2(gl_FragCoord.x, pixels.y - gl_FragCoord.y) / pixels * size, c = (p - view.xy) / min(view.z, view.w) * 2.;
  float here = 0.;
  for (int i = 0; i < 3; i++) if (area[i].z > 0.) here = max(here, 1. - smoothstep(.3, 1., length((p - area[i].xy) / area[i].zw)));
  color = vec4(here > 0. ? ribbons(c + lean * .1, time, look.x, look.y, look.z) * look.w * here : vec3(0.), 1.);
}`;

  static BLUR = `#version 300 es
precision highp float;
uniform sampler2D from;
uniform vec2 pixels, along;      // of this picture; one step
out vec4 color;
void main() {
  vec2 at = gl_FragCoord.xy / pixels;
  vec3 sum = texture(from, at).rgb * .1964;
  sum += (texture(from, at + along * 1.41).rgb + texture(from, at - along * 1.41).rgb) * .2969;
  sum += (texture(from, at + along * 3.29).rgb + texture(from, at - along * 3.29).rgb) * .0945;
  sum += (texture(from, at + along * 5.18).rgb + texture(from, at - along * 5.18).rgb) * .0104;
  color = vec4(sum, 1.);
}`;

  static SHOW = `#version 300 es
precision highp float;
uniform sampler2D from;
uniform vec2 pixels;
uniform float time;
out vec4 color;
float grain(vec2 p) { return fract(52.9829189 * fract(dot(p, vec2(.06711056, .00583715)))); }
void main() {
  vec3 c = texture(from, gl_FragCoord.xy / pixels).rgb;
  // almost black is black: an OLED pixel that is nearly off smears when it moves. The grain hides the steps between shades.
  color = vec4(clamp((c - .06) * 1.064 + (grain(gl_FragCoord.xy) - .5) / 150. * smoothstep(.06, .14, max(c.r, c.b)), 0., 1.), 1.);
}`;

  static PANE = `#version 300 es
precision highp float;
const int N = ${Glass.PANES};
uniform sampler2D sharp, soft;   // the light, and the same blurred
uniform vec2 size;               // of the canvas, in CSS pixels
uniform float scale, time;       // device pixels per CSS pixel
uniform int count;
uniform vec4 box[N];             // centre, half size
uniform vec4 flex[N];            // how it is stretched, inverted
uniform vec4 form[N];            // radius of the corners, how much it is there, width of the bent edge, how far that bends
uniform vec4 tint[N];
uniform vec4 lit[N];             // how much of the memory it shows, where that begins, how bright its edge is, over which width it begins
uniform vec4 touch[N];           // where a finger or the pointer is, how large, how strong
uniform float merge, frost, disperse, shadow;
uniform int count2;
uniform vec4 spot[${Glass.SPOTS}]; // flares: the edge near one shines
uniform vec2 lamp;
uniform vec4 hand;              // an unseen light at the pointer, and how strong: only edges show it
uniform vec4 look, small;        // of the light, and of the light inside a pane: turn, zoom, sharpness, how tall
out vec4 color;
const vec3 LUMA = vec3(.2126, .7152, .0722);
${RIBBONS}

// Distance to a box whose corners curve evenly, and the way out of it.
vec3 round_(vec2 p, vec2 half_, float radius) {
  float limit = min(half_.x, half_.y), r = min(radius, limit), R = max(min(r * 1.5, limit), .001), n = -1. / log2(1. - .29289 * r / R);
  vec2 side = vec2(p.x < 0. ? -1. : 1., p.y < 0. ? -1. : 1.), q = abs(p) - half_ + R;
  if (q.x > 0. && q.y > 0.) {
    float l = pow(pow(q.x, n) + pow(q.y, n), 1. / n);
    vec2 g = pow(q / l, vec2(n - 1.));
    float k = length(g);
    return vec3((l - R) / k, g / k * side);
  }
  float a = max(q.x, q.y), k = clamp(-a, .001, limit * .6), t = max(k - abs(q.x - q.y), 0.) / k, w = .5 * t * t;
  return vec3(a + t * t * t * k / 6. - R, normalize(q.x > q.y ? vec2(1. - w, w) : vec2(w, 1. - w)) * side);
}
vec3 pane(int i, vec2 p) {
  vec2 d = p - box[i].xy;
  vec4 f = flex[i];
  vec3 at = round_(vec2(f.x * d.x + f.z * d.y, f.y * d.x + f.w * d.y), box[i].zw, form[i].x);
  vec2 g = vec2(f.x * at.y + f.y * at.z, f.z * at.y + f.w * at.z);
  float k = max(length(g), .001);
  return vec3(at.x / k, g / k);
}
float bend(float inside, float edge, float far) {
  float u = 1. - clamp(inside / edge, 0., 1.);
  return far * (1. - sqrt(max(1. - u * u, 0.)));
}
float grain(vec2 p) { return fract(52.9829189 * fract(dot(p, vec2(.06711056, .00583715)))); }

void main() {
  vec2 p = vec2(gl_FragCoord.x, size.y * scale - gl_FragCoord.y) / scale, center = vec2(0.), half_ = vec2(0.);
  vec3 field = vec3(1e4, 0., 0.), shape = vec3(0.);
  vec4 hue = vec4(0.), memory = vec4(0.);
  float mass = 0., press = 0., reach = max(merge * 3., .001), under = 1e4;
  for (int i = 0; i < count; i++) {
    vec3 f = pane(i, p);
    float gap = max(reach - abs(field.x - f.x), 0.) / reach, w = .5 * gap * gap;
    bool first = f.x < field.x;
    field = vec3(min(f.x, field.x) - gap * gap * gap * reach / 6., first ? mix(f.yz, field.yz, w) : mix(field.yz, f.yz, w));
    float share = exp(-max(f.x, 0.) / max(merge * .5, 1.)) * smoothstep(0., .05, form[i].y) + 1e-5;
    vec2 away = p - touch[i].xy;
    press += touch[i].w * exp(-dot(away, away) / max(touch[i].z * touch[i].z, 1.));
    center += box[i].xy * share;
    half_ += box[i].zw * share;
    hue += vec4(tint[i].rgb * tint[i].a, tint[i].a) * share;
    memory += lit[i] * share;
    shape += form[i].yzw * share;
    mass += share;
    if (shadow > 0.) under = min(under, pane(i, p - vec2(0., 10.)).x);
  }
  center /= mass; half_ /= mass; hue /= mass; memory /= mass; shape /= mass;
  if (hue.a > 0.) hue.rgb /= hue.a;
  float there = shape.x, edge = field.x * scale, cover = clamp(.5 - edge, 0., 1.);
  vec4 ground = vec4(0., 0., 0., shadow * there * (1. - smoothstep(-16., 30., under)));
  if (cover <= 0.) { color = ground; return; }

  // the light behind it, bent at the edge, and there split into its colours
  float inside = max(-field.x, 0.);
  vec2 shift = -field.yz * bend(inside, shape.y, shape.z * there), uv = vec2(p.x, size.y - p.y) / size, by = vec2(shift.x, -shift.y) / size;
  vec3 body = vec3(0.), total = vec3(0.), mist = texture(soft, uv + by).rgb;
  if (inside > shape.y) { body = texture(sharp, uv).rgb; total = vec3(1.); }
  else for (int i = 0; i < 7; i++) {
    float w = (float(i) + .5) / 7.;
    vec3 weight = max(1. - abs(w - vec3(.17, .5, .83)) * 2.6, .02);
    body += texture(sharp, uv + by * (1. + (w - .5) * disperse)).rgb * weight;
    total += weight;
  }
  body = mix(body / total, mist * .56, frost * there * mix(.55, 1., clamp(inside / shape.y * .8, 0., 1.)));

  body = mix(body, hue.rgb * (1. + .12 * field.z * smoothstep(half_.y, 0., inside)), hue.a * there);

  // the memory itself, small, the same in every pane that has it
  if (memory.x > .002) {
    vec2 q = (p + shift * 1.6 - center) / half_;
    vec3 own = ribbons(vec2(q.x, q.y * small.w), time, small.x, small.y, small.z);
    body += own * memory.x * there * smoothstep(memory.y, memory.y + memory.w, q.x * .5 + .5) * .95;
  }

  // a lamp above it: the edge towards it and the one across shine
  float pole = dot(field.yz, lamp);
  pole *= pole;
  float ring = (cover - clamp(.5 - edge - scale, 0., 1.)) / cover, second = clamp(.5 - edge - scale, 0., 1.) - clamp(.5 - edge - 2. * scale, 0., 1.);
  float slope = pow(max(1. - inside / (shape.y * .8), 0.), 2.2), luma = dot(body, LUMA);
  vec3 shine = mix(vec3(.62, .5, 1.), vec3(1.), pow(pole, 1.5));
  float bright = memory.z * there, near = 0.;
  for (int i = 0; i < count2; i++) near += min(spot[i].z, 1.) * exp(-length(p - spot[i].xy) / (120. * spot[i].w));
  float line = clamp((ring * (.2 + .75 * pow(pole, .6)) + second * .1) * bright, 0., 1.);
  body += shine * slope * (.05 + .2 * pole) * bright + vec3(.5, .34, 1.) * press * .5 * there;
  // the pointer is a light nobody sees: like real glass, only the edges near it catch it, most where they face it
  if (hand.z > .001) {
    vec2 to = hand.xy - p;
    float d2 = dot(to, to), face = dot(field.yz, to / sqrt(d2 + 1.)), caught = hand.z * exp(-d2 / 26000.) * mix(.3, 1., face * face) * bright;
    line = clamp(line + ring * caught * .85 + second * caught * .3, 0., 1.);
    // the bent edge splits it: violet runs further in than white
    body += (vec3(.34, .2, 1.) * slope + vec3(.5, .45, .55) * slope * slope) * caught * .42;
    shine = mix(shine, vec3(1.), caught * .7);
  }
  line = clamp(line * (1. + near * 2.5) + ring * near * .35, 0., 1.);
  body += vec3(.55, .38, 1.) * slope * near * .5 * there;
  body = mix(body, mix(shine, vec3(1.), min(near, 1.) * .6), line);
  body += (grain(gl_FragCoord.xy) - .5) / 190. * smoothstep(.05, .12, max(luma, line));
  body = clamp((body - .035) * 1.036, 0., 1.);
  float solid = cover * smoothstep(0., .35, there);
  color = vec4(body, 1.) * solid + ground * (1. - solid);
}`;

  /** What a camera lens makes of a bright point: glare that thins out, rays that are never quite equal, and reflections of the
   * aperture between its glasses. Those lie on the line from the light through the middle of the window, each at another
   * depth, so they swing past each other when the page or the pointer moves. It ends at exactly nothing: black stays black. */
  static FLARE = `#version 300 es
precision highp float;
uniform vec2 size, middle, lean;             // of the canvas; where the lens looks; how the pointer tilts it
uniform float scale;
uniform int count;
uniform vec4 spot[${Glass.SPOTS}];           // where, how strong, how large
out vec4 color;
float bell(float x, float w) { return exp(-x * x / (2. * w * w)); }
float hash(float n) { return fract(sin(n * 91.345) * 47453.5453); }
float around(float a, float n, float seed) {  // noise on a circle: a from 0 to 1
  float x = a * n, i = floor(x), f = fract(x);
  return mix(hash(mod(i, n) + seed), hash(mod(i + 1., n) + seed), f * f * (3. - 2. * f));
}
// Distance to a six-bladed aperture with round corners, turned by the roll of the lens.
float blades(vec2 q, float R, float roll) {
  float c = cos(roll), s = sin(roll);
  q = abs(vec2(q.x * c - q.y * s, q.x * s + q.y * c));
  float hex = max(q.x * .866 + q.y * .5, q.y);
  return mix(length(q), hex * 1.04, .72) - R;
}
void main() {
  vec2 p = vec2(gl_FragCoord.x, size.y * scale - gl_FragCoord.y) / scale;
  vec3 sum = vec3(0.);
  for (int i = 0; i < count; i++) {
    float power = min(spot[i].z, 1.4), s = spot[i].w;
    if (power < .01) continue;
    vec2 d = p - spot[i].xy, axis = middle - spot[i].xy;
    float r = length(d), roll = .35 + axis.x * .0011 + lean.x * .25, a = atan(d.y, d.x) / 6.28318 + .5 + roll * .06;
    // glare
    float wide = max(1. - r / (s * (40. + 190. * power)), 0.);
    vec3 one = vec3(1., .97, 1.) * bell(r, 2.3 * s) * 1.5;
    one += mix(vec3(.3, .12, 1.), vec3(.9, .82, 1.), bell(r, 9. * s)) * (.62 / (1. + r * r / (64. * s * s)) + .055 * wide) * wide * wide;
    // rays: many fine ones, and six that come from the blades
    float fine = pow(around(a, 90., 3.), 5.) * (.35 + .65 * around(a, 17., 40.)), reach = s * (10. + 58. * power) * (.35 + around(a, 31., 7.));
    one += mix(vec3(.5, .3, 1.), vec3(.95, .9, 1.), exp(-r / (14. * s))) * fine * exp(-r / reach) * wide * 1.15;
    float six = pow(abs(cos((a - roll * .06) * 18.8496 + roll)), 260.) * (.55 + .45 * around(a, 6., 21.));
    one += vec3(.82, .74, 1.) * six * exp(-r / (s * (9. + 34. * power))) * .8;
    // the streak of a wide lens, thin and uneven
    float far = max(1. - abs(d.x) / (s * (70. + 250. * power)), 0.);
    one += mix(vec3(.36, .16, 1.), vec3(.9, .84, 1.), far * far) * far * far * far * bell(d.y, (.45 + .6 * far) * s) * .75;
    float strong = smoothstep(.42, 1.05, power);
    if (strong > 0.) {
      vec3 lens = vec3(0.);
      // a broken rainbow of blue and rose around the light
      float ring = r / (s * 118.) + .03 * around(a, 9., 5.), arc = smoothstep(.35, .95, around(a, 5., 66.)) * smoothstep(-.35, .8, dot(d, -axis) / max(r * length(axis), 1.));
      lens += (vec3(.2, .12, 1.) * bell(ring - .95, .022) + vec3(.6, .3, 1.) * bell(ring - 1., .02) + vec3(.86, .42, 1.) * bell(ring - 1.045, .02)) * arc * .34;
      for (int k = 0; k < 9; k++) {
        float n = float(k), h = hash(n + 2.), t = .22 + n * .21 + h * .1, near = .75 + .5 * t; // further along: nearer to the eye, larger, and more tilted
        vec2 at = spot[i].xy + axis * t + lean * (t - 1.) * vec2(46., 30.), q = p - at;
        float R = s * near * (k == 2 ? 46. : k == 5 ? 30. : k == 8 ? 74. : 5. + 15. * hash(n + 11.)), soft = 1.2 + R * (k == 2 || k == 8 ? .16 : .05);
        if (length(q) > R * 1.4 + 6.) continue;
        // each colour is bent a little differently; no green comes through this coating
        float out_ = blades(q, R * 1.035, roll), in_ = blades(q, R * .965, roll);
        vec2 both = vec2(1. - smoothstep(-soft, soft, out_), 1. - smoothstep(-soft, soft, in_));
        float rim = bell(in_ + soft, 1.4 + R * .05), side = .55 + .45 * dot(normalize(q + 1e-4), normalize(axis + 1e-4)); // lit from one side: it has depth
        vec3 tone = h < .33 ? vec3(.3, .2, 1.) : h < .66 ? vec3(.62, .3, 1.) : vec3(.74, .4, 1.);
        float body = k == 2 || k == 8 ? .1 : .17 + .12 * hash(n + 5.);
        lens += (tone * both.y * (.45 + .55 * smoothstep(-R, 0., in_)) + vec3(.22, .1, .9) * max(both.x - both.y, 0.) + mix(tone, vec3(1.), .35) * rim * .55 * both.x) * body * side;
      }
      one += lens * strong * smoothstep(20., 160., length(axis));
    }
    sum += one * power;
  }
  sum = 1. - exp(-sum * 1.15); // like film: bright parts run together instead of being cut off
  color = vec4(max(sum - .05, 0.) * 1.05, 0.);
}`;

  /** How bright the light is at a point: the same sum as in RIBBONS, for the places where a flare can sit. */
  static at(x, y, [cx, cy, W, H], { time, lean, areas, look: [turn, zoom, band, bright] }) {
    let here = 0;
    for (const [ax, ay, rx, ry] of areas) here = Math.max(here, 1 - between(0, (Math.hypot((x - ax) / rx, (y - ay) / ry) - .3) / .7, 1));
    if (!here) return 0;
    const m = Math.min(W, H) / 2, px = (x - cx) / m + lean[0] * .1, py = (y - cy) / m + lean[1] * .1, c = Math.cos(turn), s = Math.sin(turn);
    let qx = (px * c - py * s) / zoom, qy = (px * s + py * c) / zoom, sum = 0;
    const d = .5 + .2 * (qx * qx + qy * qy);
    qx = qx / d + .2 * Math.cos(time) - 7.56;
    qy = qy / d + .2 * Math.cos(time) - 7.56;
    for (let i = 0; i < 3; i++) {
      qx -= .01; qy -= .01;
      const rx = Math.sin(1.5 * qy + 2 * Math.cos(qx)), ry = Math.sin(1.5 * qx + 2 * Math.cos(qy)), k = Math.sin(5 * ry - 3 * time + i * .9) / 4;
      sum += 1 - Math.exp(-band / Math.exp(band * Math.hypot(rx + k, ry + k)));
    }
    return sum / 3 * bright * here;
  }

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

  /** The graphics driver translates the programs on its own time, and the page goes on meanwhile. */
  #build() {
    const gl = this.gl = this.canvas.getContext("webgl2", { alpha: false, antialias: false });
    if (!gl) { queueMicrotask(() => this.#is(false)); return; }
    const beside = gl.getExtension("KHR_parallel_shader_compile");
    this.half = gl.getExtension("EXT_color_buffer_float") || gl.getExtension("EXT_color_buffer_half_float"); // finer steps between shades
    const made = Object.fromEntries(["LIGHT", "BLUR", "SHOW", "PANE", "FLARE"].map(name => {
      const program = gl.createProgram();
      for (const [kind, source] of [[gl.VERTEX_SHADER, Glass.VERTEX], [gl.FRAGMENT_SHADER, Glass[name]]]) {
        const shader = gl.createShader(kind);
        gl.shaderSource(shader, source);
        gl.compileShader(shader);
        gl.attachShader(program, shader);
      }
      gl.bindAttribLocation(program, 0, "at");
      gl.linkProgram(program);
      return [name, program];
    }));
    const all = Object.values(made), wait = () => {
      if (beside && !gl.isContextLost() && !all.every(p => gl.getProgramParameter(p, beside.COMPLETION_STATUS_KHR))) setTimeout(wait, 12);
      else this.#is(this.#prepare(made));
    };
    setTimeout(wait);
  }
  #prepare(made) {
    const { gl } = this;
    if (gl.isContextLost() || !Object.values(made).every(p => gl.getProgramParameter(p, gl.LINK_STATUS))) return false;
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    this.programs = Object.fromEntries(Object.entries(made).map(([name, program]) => {
      const at = {};
      for (let i = 0; i < gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS); i++) { const { name: n, type } = gl.getActiveUniform(program, i), key = n.replace("[0]", ""); at[key] = [gl.getUniformLocation(program, n), type]; }
      return [name, { program, at }];
    }));
    this.pictures = Object.fromEntries(["sharp", "half", "soft"].map(n => [n, { texture: gl.createTexture(), frame: gl.createFramebuffer(), w: 0, h: 0 }]));
    this.scale = Math.min(devicePixelRatio || 1, 1.5);
    return true;
  }

  size() {
    const r = this.canvas.getBoundingClientRect(), s = this.scale;
    [this.W, this.H] = [r.width, r.height];
    const w = Math.max(1, Math.round(r.width * s)), h = Math.max(1, Math.round(r.height * s));
    if (this.canvas.width !== w || this.canvas.height !== h) [this.canvas.width, this.canvas.height] = [w, h]; // setting it clears it, even to the same size
    for (const [name, part] of [["sharp", .5], ["half", .2], ["soft", .2]]) this.#fit(this.pictures[name], Math.max(1, Math.round(r.width * part * Math.min(s, 1.25))), Math.max(1, Math.round(r.height * part * Math.min(s, 1.25))));
  }
  #fit(to, w, h) {
    const { gl } = this;
    if (to.w === w && to.h === h) return;
    Object.assign(to, { w, h });
    gl.bindTexture(gl.TEXTURE_2D, to.texture);
    if (this.half) gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, w, h, 0, gl.RGBA, gl.HALF_FLOAT, null);
    else gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
    gl.bindFramebuffer(gl.FRAMEBUFFER, to.frame);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, to.texture, 0);
  }
  /** Run one program into a picture, or onto the canvas. */
  #run(name, to, values, pictures = []) {
    const { gl } = this, { program, at } = this.programs[name];
    gl.bindFramebuffer(gl.FRAMEBUFFER, to?.frame ?? null);
    gl.viewport(0, 0, to?.w ?? this.canvas.width, to?.h ?? this.canvas.height);
    gl.useProgram(program);
    pictures.forEach(([key, from], i) => {
      gl.activeTexture(gl.TEXTURE0 + i);
      gl.bindTexture(gl.TEXTURE_2D, from.texture);
      if (at[key]) gl.uniform1i(at[key][0], i);
    });
    for (const [key, value] of Object.entries(values)) {
      const [place, type] = at[key] ?? [];
      if (place === undefined) continue;
      if (type === gl.INT) gl.uniform1i(place, value);
      else if (type === gl.FLOAT) gl.uniform1f(place, value);
      else gl[type === gl.FLOAT_VEC2 ? "uniform2fv" : "uniform4fv"](place, value);
    }
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  /** `areas`: where the light is, [x, y, radius across, radius down] each. `look`: [turn, zoom, sharpness, brightness].
   * `groups`: panes that can melt together, { panes, merge, frost, disperse, shadow }, the lower ones first. */
  draw({ time = 0, lean = [0, 0], areas = [], look = [1.4, 1, 6, 1], small = [1.4, 1, 6, .5], hand = [0, 0, 0, 0], groups = [], spots = [], view = [this.W / 2, this.H / 2, this.W, this.H], middle = [0, 0], lamp = -2.36 }) {
    if (!this.alive || !this.W) return;
    const { gl, W, H, scale, pictures: { sharp, half, soft } } = this;
    gl.disable(gl.BLEND);
    gl.disable(gl.SCISSOR_TEST);
    this.#run("LIGHT", sharp, { size: [W, H], view, pixels: [sharp.w, sharp.h], area: [...areas, ...Array(3).fill([0, 0, 0, 0])].slice(0, 3).flat(), look, lean, time });
    for (const step of [1.2, 2.6]) {
      this.#run("BLUR", half, { pixels: [half.w, half.h], along: [step / half.w, 0] }, [["from", step > 2 ? soft : sharp]]);
      this.#run("BLUR", soft, { pixels: [soft.w, soft.h], along: [0, step / soft.h] }, [["from", half]]);
    }
    this.#run("SHOW", null, { pixels: [this.canvas.width, this.canvas.height], time }, [["from", sharp]]);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.enable(gl.SCISSOR_TEST);
    const spot = new Float32Array(Glass.SPOTS * 4), count2 = Math.min(spots.length, Glass.SPOTS);
    spots.slice(0, Glass.SPOTS).forEach((s, i) => spot.set(s, i * 4));
    for (const { panes, merge = 0, frost = 0, disperse = .5, shadow = 0 } of groups) {
      const all = panes.filter(p => p.there > .01 && p.w > 0).slice(0, Glass.PANES);
      if (!all.length) continue;
      const room = shadow ? 42 : 3 + merge, l = Math.min(...all.map(p => p.x - p.w * .62)) - room, r = Math.max(...all.map(p => p.x + p.w * .62)) + room, t = Math.min(...all.map(p => (p.py ?? p.y) - p.h * .75)) - room, b = Math.max(...all.map(p => (p.py ?? p.y) + p.h * .75)) + room;
      if (r < 0 || l > W || b < 0 || t > H) continue;
      const [x0, x1, y0, y1] = [l, r, H - b, H - t].map((v, i) => Math.round(Math.max(0, Math.min(i < 2 ? W : H, v)) * scale));
      gl.scissor(x0, y0, Math.max(0, x1 - x0), Math.max(0, y1 - y0));
      const each = f => { const list = new Float32Array(Glass.PANES * 4); all.forEach((p, i) => list.set(f(p), i * 4)); return list; };
      this.#run("PANE", null, {
        size: [W, H], scale, time, count: all.length, merge: all.length > 1 ? merge : 0, frost, disperse, shadow, look, small, hand, count2, spot, lamp: [Math.cos(lamp), Math.sin(lamp)],
        box: each(p => [p.x, p.py ?? p.y, p.w / 2, p.h / 2]), flex: each(p => p.flex ?? [1, 0, 0, 1]), tint: each(p => p.hue ?? p.tint ?? [0, 0, 0, 0]),
        form: each(p => { const thin = Math.min(p.w, p.h), deep = p.deep ?? 20; return [p.radius, p.there, Math.max(.5, Math.min(deep, thin * .36)), Math.min(thin, deep * 3) * (p.bend ?? 1)]; }),
        lit: each(p => [p.lit ?? 0, p.from ?? 0, p.shine ?? 1, between(.1, 1 - (p.from ?? 0), .55)]), touch: each(p => p.touch ?? [0, 0, 1, 0]),
      }, [["sharp", sharp], ["soft", soft]]);
    }
    if (!count2) return;
    // over everything, added to it
    gl.blendFunc(gl.ONE, gl.ONE);
    gl.scissor(0, 0, this.canvas.width, this.canvas.height);
    this.#run("FLARE", null, { size: [W, H], scale, count: count2, spot, middle, lean });
  }
}

// ---------------------------------------------------------------- moving it
const calm = matchMedia("(prefers-reduced-motion: reduce)"), solid = matchMedia("(prefers-reduced-transparency: reduce)");
const mix = (a, b, t) => a + (b - a) * t;
const between = (low, x, high) => Math.max(low, Math.min(high, x));

/** A number on a spring. */
class Spring {
  constructor(stiff, damp, x = 0) { Object.assign(this, { x, v: 0, goal: x, stiff, damp }); }
  step(dt) {
    for (let n = Math.ceil(dt / .008), h = dt / n; n--;) {
      this.v += ((this.goal - this.x) * this.stiff - this.v * this.damp) * h;
      this.x += this.v * h;
    }
    return Math.abs(this.goal - this.x) + Math.abs(this.v) * .08;
  }
  still() { this.x = this.goal; this.v = 0; }
}

/** An element of the page as a pane of glass: it lies where the element lies, brightens under the pointer, and gives way
 * when it is pressed. */
class Pane {
  constructor(el, { tint, lit = 0, from = 0, deep = 20, bend = 1, shine = 1, press = el.matches("a,button,label"), there = 1 } = {}) {
    Object.assign(this, { el, tint, from, deep, bend, x: 0, y: 0, w: 0, h: 0, radius: 0, flex: [1, 0, 0, 1], touch: [0, 0, 60, 0], ready: false });
    this.lit_ = new Spring(60, 14, lit);
    this.shine_ = new Spring(120, 18, shine);
    this.there_ = new Spring(50, 13, there);
    this.squeeze = new Spring(420, 17);
    this.glow = new Spring(90, 17);
    this.lift = new Spring(42, 11); // how far below its place it is
    this.delay = null; // seconds until it arrives; null: it is there
    this.at = null; // where it glides to
    if (press) this.#listen();
  }
  get lit() { return Math.max(0, this.lit_.x); }
  get shine() { return Math.max(0, this.shine_.x) * (1 + this.glow.x * .8); }
  get there() { return between(0, this.there_.x, 1) * (this.carrier?.there ?? 1); }
  /** Where it is drawn: what lies on a pane that arrives comes with it. */
  get py() { return this.y + this.lift.x + (this.carrier?.lift.x ?? 0); }
  /** The main button gets lighter under the pointer. `data-strong`: how strong the colour is, from 0 to 1. */
  get hue() { const { tint } = this, more = this.kind === "main" ? this.glow.x * .22 : 0; return tint && [...tint.slice(0, 3).map(c => c + (1 - c) * more), tint[3] * +(this.el.dataset.strong ?? 1)]; }
  #listen() {
    const { el } = this, aim = e => { const r = el.getBoundingClientRect(); this.hand = [e.clientX - r.left - r.width / 2, e.clientY - r.top - r.height / 2]; };
    const wake = () => Loop.wake(.4);
    el.addEventListener("pointerenter", e => { if (e.pointerType === "mouse") { this.hand = [0, -this.h / 2]; this.glow.goal = .55; wake(); } }); // at the upper edge
    el.addEventListener("pointerdown", e => { aim(e); this.squeeze.goal = 1; this.glow.goal = 1; wake(); for (const end of ["pointerup", "blur"]) addEventListener(end, () => { this.squeeze.goal = 0; wake(); }, { once: true }); });
    for (const kind of ["pointerup", "pointercancel", "pointerleave"]) el.addEventListener(kind, e => { this.squeeze.goal = 0; this.glow.goal = kind === "pointerup" && e.pointerType === "mouse" ? .55 : 0; wake(); });
  }
  /** Take the place of the element, seen from the canvas. `glide`: move there instead of being there. */
  measure(frame, glide = false) {
    const r = this.el.getBoundingClientRect(), to = { x: r.left + r.width / 2 - frame.left, y: r.top + r.height / 2 - frame.top, w: r.width, h: r.height };
    this.radius = Math.min(parseFloat(getComputedStyle(this.el).borderTopLeftRadius) || 0, r.height / 2);
    this.at = to;
    this.words = this.el.dataset.lit != null && !this.el.dataset.from ? this.#wordsEnd(r) : null;
    if (!glide || !this.ready) { Object.assign(this, to); this.ready = r.width > 0; }
  }
  /** Out of sight until somebody scrolls to it. */
  hide() {
    Object.assign(this, { delay: Infinity, dark: true });
    this.there_.x = this.there_.goal = this.lit_.x = this.lit_.goal = 0;
    this.lift.x = this.lift.goal = this.kind === "row" ? 26 : 54;
    this.el.style.opacity = "0";
  }
  /** The words ride on their glass. */
  ride(on = true) {
    const [dx, dy] = on && this.at ? [["x", "w"], ["y", "h"]].map(([at, size]) => this[at] - this[size] / 2 - this.at[at] + this.at[size] / 2 + (at === "y" ? this.lift.x : 0)) : [0, 0], away = Math.abs(dx) + Math.abs(dy) > .2;
    if (away || this.shifted) { this.el.style.translate = away ? `${dx.toFixed(2)}px ${dy.toFixed(2)}px` : ""; this.shifted = away; }
  }
  /** Where the words end, as a part of the width: the light begins there, so nothing has to be read on it. */
  #wordsEnd(box) {
    const range = document.createRange(), texts = document.createTreeWalker(this.el, NodeFilter.SHOW_TEXT);
    let end = box.left;
    while (texts.nextNode()) {
      range.selectNodeContents(texts.currentNode);
      for (const r of range.getClientRects()) end = Math.max(end, r.right);
    }
    return between(0, (end + 14 - box.left) / box.width, .8);
  }
  /** Light runs from where a drop came in to where it stays. */
  surge(x, y) { this.surge_ = { x, y, t: 0 }; }
  step(dt) {
    const { squeeze, glow } = this;
    let moving = Math.max(this.lit_.step(dt), this.shine_.step(dt), this.there_.step(dt), squeeze.step(dt), glow.step(dt)) * 100;
    if (this.delay != null && this.delay < Infinity) {
      this.delay -= dt;
      if (this.delay <= 0) { this.there_.goal = 1; this.lift.goal = 0; }
      const left = this.lift.step(dt);
      this.el.style.opacity = between(0, this.there_.x * 1.15, 1).toFixed(3);
      if (this.delay <= 0 && left < .3 && this.there_.x > .97) { this.lift.still(); this.delay = null; this.el.style.opacity = ""; }
      moving = 100;
    }
    if (this.at) {
      for (const k of ["x", "y", "w", "h"]) { const gap = this.at[k] - this[k]; this[k] += gap * (1 - Math.exp(-dt * 16)); moving = Math.max(moving, Math.abs(gap) * 10); }
      this.ride();
    }
    const s = 1 - Math.min(6 / Math.max(this.w, 60), .05) * squeeze.x;
    this.flex = [1 / s, 0, 0, 1 / s];
    if (this.hand) this.touch = [this.x + this.hand[0], this.py + this.hand[1], Math.min(120, 40 + this.h * .6), glow.x * .5 + Math.max(0, squeeze.x) * .4];
    if (this.surge_) {
      const s = this.surge_, t = s.t += dt / .9, e = 1 - (1 - Math.min(1, t)) ** 2;
      this.touch = t < 1 ? [mix(s.x, this.x + this.w * .36, e), mix(s.y, this.y, e), 50 + this.h * .35, 1.5 * Math.sin(Math.PI * Math.min(1, t * .85 + .15))] : [0, 0, 60, 0];
      if (t >= 1) this.surge_ = null; else moving = 100;
    }
    if (Math.abs(squeeze.x) > .002 || this.squeezed) { this.el.style.scale = Math.abs(squeeze.x) > .002 ? s.toFixed(4) : ""; this.squeezed = Math.abs(squeeze.x) > .002; }
    return moving > .4;
  }
  still() {
    if (this.delay != null) { this.there_.goal = 1; this.lift.goal = 0; this.delay = null; this.el.style.opacity = ""; }
    this.dark = false;
    for (const s of [this.lift, this.lit_, this.shine_, this.there_, this.squeeze, this.glow]) s.still(); if (this.at) Object.assign(this, this.at); this.el.style.translate = this.el.style.scale = ""; this.shifted = this.squeezed = false;
  }
}

/** One clock for every picture on the page. The light flows for a few seconds after somebody did something, and then rests. */
const Loop = (() => {
  const FLOW = 4.6, scenes = [], pointer = { x: new Spring(26, 10), y: new Spring(26, 10) };
  const stir = new Spring(9, 6.5); // how much is going on: it makes flares brighter
  const hand = { x: new Spring(260, 32), y: new Spring(260, 32), on: new Spring(40, 12) }; // where the pointer is, and whether it is in the window
  let frame = 0, last = 0, left = FLOW, clock = 0, was = scrollY;
  function tick(now) {
    const dt = Math.min(.04, Math.max(.001, (now - last) / 1000)); // the first frame can carry an earlier time
    last = now;
    left = Math.max(0, left - dt);
    const t = Math.min(1, left / 1.8);
    clock += dt * t * t * (3 - 2 * t); // it slows down before it rests
    let busy = left > 0;
    if (pointer.x.step(dt) + pointer.y.step(dt) + stir.step(dt) > .002) busy = true;
    if (hand.on.step(dt) > .002) busy = true;
    if (hand.x.step(dt) + hand.y.step(dt) > .2) busy = true;
    for (const s of scenes) if (s.shown && s.step(dt)) busy = true;
    frame = busy && !document.hidden ? requestAnimationFrame(tick) : 0;
  }
  function wake(seconds = FLOW) {
    if (calm.matches || document.documentElement.classList.contains("calm")) return;
    left = Math.max(left, seconds);
    if (frame || document.hidden) return;
    last = performance.now();
    frame = requestAnimationFrame(tick);
  }
  addEventListener("pointermove", e => {
    if (e.pointerType !== "mouse") return;
    [pointer.x.goal, pointer.y.goal] = [e.clientX / innerWidth * 2 - 1, e.clientY / innerHeight * 2 - 1];
    [hand.x.goal, hand.y.goal] = [e.clientX, e.clientY];
    if (hand.on.x < .03) { hand.x.still(); hand.y.still(); }
    hand.on.goal = 1;
    wake(3);
  }, { passive: true });
  addEventListener("scroll", () => { stir.x = Math.min(1, stir.x + Math.abs(scrollY - was) / 700); was = scrollY; wake(3); }, { passive: true });
  document.documentElement.addEventListener("pointerleave", () => { hand.on.goal = 0; wake(1); });
  addEventListener("keydown", () => wake(3), { passive: true });
  document.addEventListener("visibilitychange", () => wake());
  const watch = new IntersectionObserver(seen => {
    for (const s of seen) {
      const scene = scenes.find(x => x.canvas === s.target);
      scene.shown = s.isIntersecting;
      if (scene.shown) scene.start?.();
    }
    wake();
  }, { rootMargin: "30%" });
  return {
    wake, pointer,
    /** It sways around one good picture: left to itself the light would drift out of sight. */
    get time() { return 2 + .5 * Math.sin(clock * .3); },
    /** The pointer in the window: [x, y, how much it is there]. Nothing is drawn at it. */
    get hand() { return [hand.x.x, hand.y.x, between(0, hand.on.x, 1)]; },
    get stir() { return Math.max(0, stir.x); },
    /** Where the lamp is: it turns towards the pointer. */
    get lamp() { return -2.36 + pointer.x.x * .5 + pointer.y.x * .25; },
    add(scene) { scenes.push(scene); watch.observe(scene.canvas); },
  };
})();
/** The lens over the chosen one of several. The edge in front leaps ahead and the one behind catches up, so it stretches like
 * something liquid (after "Elastic Tabs" of Nexus UI, (c) Nexus UI Labs, MIT). */
class Lens extends Pane {
  constructor(el, options) {
    super(el, { ...options, press: false });
    this.edges = Object.fromEntries(["l", "r", "t", "b"].map(k => [k, new Spring(520, 41)]));
  }
  measure(frame, glide = false) {
    const pane = this.target() ?? this.el, r = pane.getBoundingClientRect(), to = { l: r.left - frame.left, r: r.right - frame.left, t: r.top - frame.top, b: r.bottom - frame.top };
    this.radius = Math.min(parseFloat(getComputedStyle(pane).borderTopLeftRadius) || 0, r.height / 2);
    for (const [low, high] of [["l", "r"], ["t", "b"]]) {
      const ahead = to[low] + to[high] > this.edges[low].x + this.edges[high].x;
      for (const k of [low, high]) Object.assign(this.edges[k], (k === high) === ahead ? { stiff: 580, damp: 40 } : { stiff: 520, damp: 41 }, { goal: to[k] });
    }
    if (!glide || !this.ready) { for (const e of Object.values(this.edges)) e.still(); this.ready = true; }
    this.#lie();
  }
  /** On its way the rim is faint: no bright line runs through a word. */
  get shine() { return super.shine * (1 - .85 * Math.min(1, Math.max(...Object.values(this.edges).map(e => Math.abs(e.goal - e.x))) / 40)); }
  target() { return this.el.querySelector(':scope > [aria-current], :scope > [aria-pressed=true], :scope > :has(> :checked)'); }
  #lie() {
    const { l, r, t, b } = this.edges;
    Object.assign(this, { x: (l.x + r.x) / 2, y: (t.x + b.x) / 2, w: Math.max(4, r.x - l.x), h: Math.max(4, b.x - t.x) });
  }
  step(dt) {
    const moving = Math.max(...Object.values(this.edges).map(e => e.step(dt)));
    this.#lie();
    return super.step(dt) || moving > .3;
  }
  still() { super.still(); for (const e of Object.values(this.edges)) e.still(); this.#lie(); }
}

/** One canvas and the glass in front of it. Elements inside `root` say what they are: data-glass="panel", "row", "bar",
 * "main" or "quiet" (buttons), and data-lens on what holds the choices. data-lit="1" puts the memory into a pane. */
class Sheet {
  static KINDS = { // in the order they lie on each other
    panel: { frost: 1, deep: 26, shine: 1, press: false, shadow: .5 },
    row: { frost: .7, deep: 18, shine: .7 },
    clear: { frost: 0, deep: 22, shine: 1, press: false },
    bar: { frost: 1, deep: 14, shine: .75, press: false },
    main: { frost: .5, deep: 16, shine: 1.2, tint: [.427, .157, 1, .94] },
    quiet: { frost: .3, deep: 14, shine: .9, tint: [.5, .35, 1, .12] },
    off: { frost: .3, deep: 14, shine: .35, tint: [.12, .08, .2, .5], press: false },
    lens: { frost: 0, deep: 12, shine: 1.3, tint: [.55, .4, 1, .2] },
  };
  static FLIGHT = .7; // seconds
  static REACH = 420; // from here on the light on an edge feels the pointer
  #panes = new Map();
  #drops = [];
  #flares = [];

  /** `light(W, H)` gives the picture its light: { areas, look }. `rim()` names the element on whose edge that light flares,
   * `tips()` elements whose right end flares when something changed. `arrive`: rows and panels further down come into view when somebody scrolls to them. */
  constructor(canvas, { root = canvas.parentElement, light, rim = () => null, tips = () => [], arrive = false, bright = 1, shown = false, changed = () => {} }) {
    Object.assign(this, { canvas, root, light, rim, tips, arrive, changed, bright: new Spring(16, 8, bright), kick: new Spring(3.2, 3.8), hit: null });
    this.bright.goal = bright;
    Loop.add({ canvas, shown, start: () => this.start(), step: dt => (this.glass?.alive ? this.step(dt) : false) });
    if (shown) this.start();
    new ResizeObserver(() => this.measure(this.placed)).observe(root);
    if (arrive) {
      this.seen = new IntersectionObserver(all => this.#come(all.filter(e => e.isIntersecting).map(e => e.target)), { rootMargin: "0px 0px -14%" });
      addEventListener("beforeprint", () => this.still());
    }
  }
  start() {
    this.glass ??= new Glass(this.canvas, () => {
      mark(this.glass);
      if (this.glass.dead) for (const p of this.#panes.values()) p.still(); // nothing stays hidden
      this.measure();
      this.flash(1.9);
      this.changed();
      Loop.wake();
    });
  }
  /** The pane of an element, if it has one now. */
  pane(el) { return this.#panes.get(el); }
  #make(el, kind) {
    const { frost: _, shadow: __, ...options } = Sheet.KINDS[kind], first = !this.placed;
    if (solid.matches) options.tint ??= [.03, .015, .07, .34]; // less of what is behind it, but a beam must not end at its edge
    const pane = new (kind === "lens" ? Lens : Pane)(el, { ...options, from: +(el.dataset.from ?? 0), lit: +(el.dataset.lit ?? 0), there: first ? 1 : .5 });
    pane.there_.goal = 1;
    pane.kind = kind;
    if (this.arrive && first && ["row", "panel"].includes(kind) && !this.#calm && el.getBoundingClientRect().top > innerHeight * .9) { pane.hide(); this.seen.observe(el); }
    return pane;
  }
  get #calm() { return calm.matches || document.documentElement.classList.contains("calm"); }
  /** What came into view together arrives as one wave, from top to bottom, each a little sooner after the last. */
  #come(els) {
    let wait = 0, gap = .13;
    for (const pane of els.map(el => this.pane(el)).filter(p => p?.delay === Infinity).sort((a, b) => a.y - b.y)) {
      this.seen.unobserve(pane.el);
      pane.delay = wait;
      const lit = +(pane.el.dataset.lit ?? 0), shown = pane.el.dataset.glass === "row" && lit > 0;
      if (shown) this.flare(pane, { from: pane.from, to: .97, power: .35 + lit * .85, wait: wait + .22, there: () => this.#light(pane) }); // light runs through it and stays
      else this.#light(pane);
      wait += gap;
      gap *= .8;
    }
    Loop.wake();
  }
  #light(pane) {
    pane.dark = false;
    pane.lit_.goal = +(pane.el.dataset.lit ?? 0);
  }
  /** A flare that runs over a pane, from one part of its width to another. `there` is called on the way, when its light may stay. */
  flare(pane, { from = .5, to = from, down = .5, power = 1, size = 1, seconds = .95, wait = 0, there = () => {} } = {}) {
    if (this.#calm || !this.glass?.alive) { there(); return; }
    while (this.#flares.length > Glass.SPOTS - 2) { const old = this.#flares.shift(); if (!old.done) old.there(); }
    this.#flares = [...this.#flares, { pane, from, to, down, power, size, seconds, there, t: -wait / seconds }];
    Loop.wake(1);
  }
  /** Light has just arrived: the flare on the edge is at its brightest. */
  flash(power = 1.25) { if (!this.#calm) { this.kick.x = Math.max(this.kick.x, power); Loop.wake(); } }
  /** Look where everything is now. `glide`: what moved goes there, except `at_once`. */
  measure(glide = false, at_once = null) {
    if (!this.glass?.alive) return;
    this.glass.size();
    for (const p of this.#panes.values()) p.ride(false);
    const frame = this.canvas.getBoundingClientRect(), found = new Map();
    for (const el of this.root.querySelectorAll("[data-glass],[data-lens]")) {
      if (!el.checkVisibility({ visibilityProperty: true })) continue;
      for (const kind of [el.dataset.glass && (el.matches(":disabled,[aria-disabled=true]:not(.busy)") ? "off" : el.dataset.glass), el.dataset.lens != null && "lens"].filter(Boolean)) {
        const key = kind === "lens" ? el.dataset : el, old = this.#panes.get(key), pane = old ?? this.#make(el, kind);
        if (old && old.kind !== kind) { old.kind = kind; old.tint = Sheet.KINDS[kind].tint; }
        pane.shine_.goal = kind === "row" && el.querySelector(":checked") ? (el.closest(":disabled") ? .9 : 1.9) : Sheet.KINDS[kind].shine; // the chosen one has the bright edge
        pane.lit_.goal = pane.dark ? 0 : +(el.dataset.lit ?? 0) * (el.closest(":disabled") ? .4 : 1);
        const under = el.parentElement.closest("[data-glass=panel],[data-glass=row]");
        pane.carrier = under ? found.get(under) : null;
        pane.measure(frame, glide && el !== at_once);
        found.set(key, pane);
      }
    }
    // in a list the light starts at one place, behind the longest words: whoever has the memory shows the same light
    const ends = new Map(), lists = [...found.values()].filter(p => p.words != null);
    for (const p of lists) ends.set(p.el.parentElement, Math.max(p.words, ends.get(p.el.parentElement) ?? 0));
    for (const p of lists) p.from = ends.get(p.el.parentElement);
    this.#panes = found;
    this.placed = true;
    if (this.#calm) this.still(); else { for (const p of found.values()) p.ride(); this.draw(); }
  }
  still() {
    const late = this.#drops.filter(d => !d.hit);
    this.#drops = [];
    for (const d of [...late, ...this.#flares.filter(f => !f.done)]) d.there();
    this.#flares = [];
    for (const p of this.#panes.values()) p.still();
    this.bright.still();
    this.kick.still();
    this.draw();
  }
  /** A drop leaves one pane, melts into another, and brings it the light. `wait`: seconds until everything else lies still.
   * `there` is called when it arrives, at once when it cannot be drawn. */
  drop(from, to, { wait = .3, there = () => {} } = {}) {
    const [a, b] = [this.pane(from), this.pane(to)];
    if (!a || !b || !this.glass?.alive || document.hidden || this.#calm) { there(); return; }
    b.lit_.x = 0;
    this.#drops.push({ a, b, there, t: -wait / Sheet.FLIGHT });
    Loop.wake();
  }
  step(dt) {
    let busy = this.bright.step(dt) + this.kick.step(dt) > .002;
    for (const p of this.#panes.values()) busy = p.step(dt) || busy;
    for (const d of this.#drops) {
      d.t += dt / Sheet.FLIGHT;
      if (d.t < .6) d.b.lit_.x = d.b.lit_.v = 0; // it is dark until the drop is there
      else if (!d.hit) {
        d.hit = true;
        d.b.squeeze.v = 7;
        d.b.glow.x = 1;
        const left = d.b.x > d.a.x + 8, down = between(.1, (d.a.y - d.b.y) / d.b.h + .5, .9); // it came in from the left
        if (left) d.b.surge(d.b.x - d.b.w / 2, d.b.y + (down - .5) * d.b.h);
        this.flare(d.b, { from: left ? 0 : 1, to: left ? .94 : .66, down: left ? down : .5, power: 1.25 });
        d.there();
      }
    }
    this.#drops = this.#drops.filter(d => d.t < 1);
    for (const f of this.#flares) {
      f.t += dt / f.seconds;
      if (f.t > .42 && !f.done) { f.done = true; f.there(); }
    }
    this.#flares = this.#flares.filter(f => f.t < 1);
    this.draw();
    return busy || this.#drops.length + this.#flares.length > 0;
  }
  /** A round drop swells out of the edge of one pane, crosses the gap and sinks into the other. Panes under each other: down
   * or up instead of across. */
  #flight({ a, b, t }) {
    const beside = Math.abs(b.x - a.x) > (a.w + b.w) / 2 - 8, [along, across, length, breadth] = beside ? ["x", "y", "w", "h"] : ["y", "x", "h", "w"];
    const side = b[along] < a[along] ? -1 : 1, start = a[along] + side * (a[length] / 2 + 3), end = b[along] - side * (b[length] / 2 - 6);
    const line = beside ? b.y : b.x + b.w * .3, corner = Math.min(a[breadth] / 2, a.radius + 14), inA = between(a[across] - a[breadth] / 2 + corner, line, a[across] + a[breadth] / 2 - corner);
    const go = between(0, (t - .16) / .5, 1), e = go * go * (3 - 2 * go), out = Math.sin(Math.PI * between(0, t, 1)), size = 12 + 32 * out, long = size * (1 + .3 * Math.sin(Math.PI * go));
    const drop = { [along]: mix(start, end, e), [across]: mix(inA, line, e), [length]: long, [breadth]: size, radius: size / 2, there: 1, tint: [.62, .4, 1, .97 * between(0, (out - .3) * 2.2, 1)], shine: 2, deep: 11 };
    return { panes: [a, b, drop], merge: 6 + 16 * out, frost: .8, shadow: .4 };
  }
  #spot({ pane, from, to, down, power, size, t }) {
    const e = 1 - (1 - t) ** 2.4, shine = Math.min(1, t / .1) * (1 - t) ** 1.3;
    return [pane.x + pane.w * (mix(from, to, e) - .5), pane.py + pane.h * (down - .5), power * shine * pane.there, size];
  }
  #tips() {
    const power = this.kick.x;
    if (power < .02) return [];
    return this.tips().map(el => this.pane(el)).filter(p => p?.there > .1 && p.w > 8).map(p => [p.x + p.w / 2 - Math.min(p.h / 2, 12), p.py, Math.min(.5, power * .6) * p.there * +(p.el.dataset.strong ?? 1), .8]);
  }
  /** The flare on the edge of a pane, at the point where the light behind it is brightest. It glides there, and gets
   * brighter when the pointer comes near. */
  #rim(light) {
    const pane = this.pane(this.rim()), view = light.view ?? [this.glass.W / 2, this.glass.H / 2, this.glass.W, this.glass.H];
    if (!pane || pane.there < .3 || this.bright.x < .02) { this.hit = null; return []; }
    const l = pane.x - pane.w / 2, t = pane.py - pane.h / 2, r = Math.min(pane.radius, 40), points = [];
    for (let i = 0; i <= 28; i++) points.push([l + r + (pane.w - 2 * r) * i / 28, t]);
    for (let i = 1; i <= 12; i++) for (const x of [l, l + pane.w]) points.push([x, t + r + (pane.h - 2 * r) * i / 12]);
    let best = null, most = 0;
    for (const [x, y] of points) {
      const b = Glass.at(x, y, view, light), score = b - (this.hit ? Math.hypot(x - this.hit.x.x, y - this.hit.y.x) * .0007 : 0);
      if (b > .08 && score > most) { most = score; best = [x, y, b]; }
    }
    if (!best) return [];
    this.hit ??= { x: new Spring(120, 20, best[0]), y: new Spring(120, 20, best[1]) };
    [this.hit.x.goal, this.hit.y.goal] = best;
    if (this.#calm) { this.hit.x.still(); this.hit.y.still(); } else { this.hit.x.step(1 / 60); this.hit.y.step(1 / 60); }
    return [[this.hit.x.x, this.hit.y.x, Math.min(1.3, (.26 + this.#near(best) * .7 + Loop.stir * .7 + Math.max(0, this.kick.x)) * Math.min(1, best[2] * 2.2)) * pane.there, 1]];
  }
  /** How near the pointer is to a light on an edge, from 0 to 1. */
  #near([x, y]) {
    const [px, py, on] = Loop.hand;
    if (on < .02) return 0;
    const box = this.canvas.getBoundingClientRect(), n = between(0, 1 - Math.hypot(px - box.left - x, py - box.top - y) / Sheet.REACH, 1);
    return on * n * n * (3 - 2 * n);
  }
  draw() {
    const { glass } = this;
    if (!glass?.alive || !glass.W) return;
    const groups = [], melting = new Set();
    for (const d of this.#drops) {
      if (d.t <= 0) continue;
      groups.push(this.#flight(d));
      melting.add(d.a).add(d.b);
    }
    for (const kind of Object.keys(Sheet.KINDS)) {
      const { frost, shadow } = Sheet.KINDS[kind], panes = [...this.#panes.values()].filter(p => p.kind === kind && !melting.has(p));
      for (let i = 0; i < panes.length; i += Glass.PANES) groups.push({ panes: panes.slice(i, i + Glass.PANES), frost, shadow });
    }
    const light = { time: Loop.time, lean: [-Loop.pointer.x.x, -Loop.pointer.y.x], areas: [], ...this.light(glass.W, glass.H) }, look = [...light.look.slice(0, 3), light.look[3] * this.bright.x];
    const spots = [...this.#flares.filter(f => f.t > 0).map(f => this.#spot(f)), ...this.#rim({ ...light, look }), ...this.#tips()];
    const [hx, hy, on] = Loop.hand, frame = (spots.length || on > .001) && this.canvas.getBoundingClientRect(), middle = frame ? [innerWidth / 2 - frame.left, innerHeight / 2 - frame.top] : [0, 0]; // the eye is in front of the window
    glass.draw({ middle, hand: frame ? [hx - frame.left, hy - frame.top, on, 0] : [0, 0, 0, 0], lamp: Loop.lamp, small: [2.9, 1, 6, .5], ...light, look, spots, groups: [...groups.filter(g => g.merge), ...groups.filter(g => !g.merge)] });
  }
}
/** Tell the style sheet whether the glass can be drawn. */
const mark = glass => { for (const [name, on] of [["alive", glass.alive], ["plain", glass.dead]]) document.documentElement.classList.toggle(name, on); };
