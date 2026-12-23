"use strict";
// What the memory does on this page: it carries a note, holds on to whichever agent is chosen, and jumps with a flash. It
// leans to the pointer, the liquid edges between the sections swing when the page is scrolled, and then everything rests.
// Without WebGL2 the page stays complete: site.css marks the chosen agent by itself.

// ---------------------------------------------------------------- the first screen
const Memory = (() => {
  const hero = document.querySelector(".hero"), note = document.querySelector(".carry"), canvas = document.getElementById("creature");
  const ink = new Ink(canvas, () => { mark(ink); measure(); });
  const title = hero.querySelector("h1 span"), words = [...hero.querySelectorAll(".pitch > *, .hosts legend, .hosts span"), note];
  const swing = { x: new Spring(150, 11), y: new Spring(150, 11) }, light = { x: new Spring(60, 13), y: new Spring(60, 13) };
  const mouse = { x: new Spring(70, 14), y: new Spring(70, 14), near: new Spring(40, 12) };
  let home = null, texts = [], lines = null, grip = null, goal = null, target = null, room = 90;
  let clock = 0, left = 0, drain = calm.matches ? 1 : 0, sparks = [], charge = 0, sent = 1, struck = -9;

  /** A tip that leans to the pointer when that is close. */
  function tip(x, y) {
    const dx = mouse.x.x - x, dy = mouse.y.x - y, far = Math.hypot(dx, dy) || 1, pull = mouse.near.x * Math.min(far, 58) * Math.exp(-((far / 280) ** 2));
    return [x + dx / far * pull, y + dy / far * pull];
  }
  const source = () => (ink.W > 860 ? [home.l + 26, home.t + 74] : [ink.W - 46, home.t - 22]);
  const middle = (from, to) => (ink.W > 860
    ? [mix(from[0], to[0], .52) + swing.x.x, mix(from[1], to[1], .72) + swing.y.x]
    : [Math.max(to[0] + 90, ink.W - 14) + swing.x.x, (from[1] + to[1]) / 2 + swing.y.x]);

  function limbs() {
    const out = [], { W, H } = ink, b = home, wide = W > 860, r = grip.h / 2 + 5, wave = k => Math.sin(clock * .8 + k) * 5;
    const from = source(), to = [grip.r + 8, grip.y], mid = middle(from, to), tide = Loop.tide.x * .5;
    if (wide) {
      // it comes in from the right edge of the page
      out.push([W + 60, b.t - 30, b.r - 20, b.t + 50, 165, 80], [W + 40, b.b, b.x, b.b + 46, 176, 88], [W + 30, H, W - 90, H, 120, 60], [b.l + 50, b.t + 40, b.l + 40, b.b - 10, 56, 64]);
      // up beside the headline where there is room, and never over it
      const beside = W - lines.r, under = lines.b + 34;
      if (beside > 96) Ink.tendril(out, [W + 10, b.t - 50], [W - 18, 270], tip(W - Math.min(112, beside * .62) + wave(0), 96), 92, 2, 7);
      else Ink.tendril(out, [W + 20, b.t - 30], [W - 20, under + 60], tip(W - 74 + wave(0), under), 78, 2);
      Ink.tendril(out, [W - 50, b.t - 50], [W - 176, Math.max(under + 12, b.t - 196)], tip(W - 330, Math.max(under + 40, b.t - 104) + wave(1)), 46, 1.4, 7);
      Ink.tendril(out, [b.x + 40, b.t], [b.x - 70, b.t - 126], tip(b.x - 214, b.t - 62 + wave(2)), 30, 1.2, 7);
      Ink.tendril(out, [b.l + 40, b.b - 6], [b.l - 70, b.b + 84], tip(b.l - 196, b.b + 26 + wave(3)), 36, 1.4, 7);
      Ink.tendril(out, [b.l + 130, H], [b.l - 90, H - 30], tip(b.l - 270, H - 128 + wave(4) + tide), 84, 1.8, 7);
      const far = Math.min(1, Math.hypot(from[0] - to[0], from[1] - to[1]) / 620);
      Ink.arm(out, from, mid, to, 38 - 12 * far, r * .74, .6);
      for (let i = 0; i < 3; i++) Ink.sinew(out, [from[0] + 14, from[1] - 40 + i * 44], mid, to, 26 + 8 * i, i * 2.1 + clock * .35, 6.4 - i);
    } else {
      Ink.arm(out, from, mid, to, 30, r * .7, .55);
      for (let i = 0; i < 2; i++) Ink.sinew(out, [from[0] + 6, from[1] - 14], mid, to, 17, i * 2.6 + clock * .35, 4.6);
      Ink.tendril(out, [W + 6, b.t - 10], [W + 8, mid[1] + 60], tip(W - 26 + wave(0), Math.max(to[1] + 40, b.t - 250)), 36, 1.8, 7);
      Ink.tendril(out, [W * .56, b.t], [W * .58, b.t - 60], tip(W * .5 + wave(1), b.t - 96), 30, 1.6);
    }
    for (const [x, lean, h, thick] of [[.045, 26, 74, 18], [.13, -18, 40, 13], [.31, 34, 92, 23], [.43, -22, 50, 15]]) {
      const floor = level() + 30, k = (wide ? 1 : .6) * Math.max(.2, 1 - Loop.tide.x / 90);
      Ink.tendril(out, [W * x, floor], [W * x + lean * .2, floor - h * .6 * k], tip(W * x + lean, floor - h * k + wave(x * 40)), thick * k + 4, 1.4);
    }
    // around what it holds, with claws that let the light through
    const w = grip.r - grip.l, long = Math.min(96, room);
    out.push([grip.l + 8, grip.y, grip.r + 8, grip.y, r * .96, r]);
    Ink.tendril(out, [grip.l + 24, grip.y - r * .5], [grip.l - long * .1, grip.y - r - 20], [grip.l - long * .64, grip.y - r - 4 - wave(5)], 8, .6);
    Ink.tendril(out, [grip.l + 6, grip.y], [grip.l - long * .45, grip.y - 10], [grip.l - long, grip.y + 14 + wave(6)], 9, .6);
    Ink.tendril(out, [grip.l + 18, grip.y + r * .5], [grip.l - long * .12, grip.y + r + 16], [grip.l - long * .5, grip.y + r + 26 + wave(7)], 7, .6);
    Ink.tendril(out, [grip.l + w * .74, grip.y - r * .6], [grip.l + w * .68, grip.y - r - 16], [grip.l + w * .5, grip.y - r - 19], 6, .6);
    Ink.tendril(out, [grip.l + w * .4, grip.y + r * .6], [grip.l + w * .34, grip.y + r + 12], [grip.l + w * .18, grip.y + r + 14], 6, .6);
    return out;
  }
  /** Where the liquid stands: it starts above the page and runs down once. */
  const level = () => mix(-60, (ink.W > 860 ? ink.H - 78 : home.t - 30), 1 - (1 - drain) ** 3) + Loop.tide.x * .5;

  function draw() {
    if (!home || !grip) return;
    const from = source(), to = [grip.r + 8, grip.y], c = middle(from, to), t = soft(Math.min(1, sent)), u = 1 - t;
    ink.draw({
      limbs: limbs(), time: clock, flood: level(), quiet: texts, look: [light.x.x, light.y.x], charge,
      sparks: sparks.slice(0, Math.ceil(sparks.length * Math.min(1, (1 - charge) * 5 + .25))), // it grows out of the mass
      box: [home.x, home.y, (home.r - home.l) / 2 + 40, (home.b - home.t) / 2 + 38],
      pulse: [u * u * from[0] + 2 * t * u * c[0] + t * t * (to[0] - 30), u * u * from[1] + 2 * t * u * c[1] + t * t * to[1], sent < 1.5 ? Math.sin(Math.min(1, sent / 1.5) * Math.PI) : 0],
    });
  }

  function step(dt) {
    left = Math.max(0, left - dt);
    clock += dt * soft(Math.min(1, left / 1.4)); // it slows down before it rests
    drain = Math.min(1, drain + dt / 1.5);
    charge = Math.max(0, charge - dt / .34);
    sent = Math.min(1.5, sent + dt / .5);
    let moving = 0;
    for (const k of ["l", "r", "y", "h"]) {
      const gap = goal[k] - grip[k];
      grip[k] += gap * (1 - Math.exp(-dt * 17));
      moving = Math.max(moving, Math.abs(gap));
    }
    // the middle of the arm comes after, and swings back
    swing.x.goal = (goal.r - grip.r) * -.35;
    swing.y.goal = (goal.y - grip.y) * -.5;
    moving = Math.max(moving, swing.x.step(dt), swing.y.step(dt), ...["x", "y"].map(k => light[k].step(dt) * 60), ...["x", "y", "near"].map(k => mouse[k].step(dt) * (k === "near" ? 40 : .2)));
    draw();
    return moving > .4 || left > 0 || drain < 1 || charge > 0 || sent < 1.5;
  }
  function wake(seconds) {
    left = Math.max(left, seconds);
    Loop.wake();
  }

  /** Take hold of a word on the page. */
  function hold(el, jump = true) {
    target = el;
    if (!ink.alive) return;
    const { l, r, y, h } = inside(el, hero), first = !grip;
    goal = { l, r, y, h };
    const beside = [...hero.querySelectorAll(".pitch > *")].filter(x => x !== el).map(x => inside(x, hero)).filter(x => x.r < l && x.t < y + 40 && x.b > y - 40);
    room = Math.min(l - 6, ...beside.map(x => l - x.r - 12));
    if (first || !jump || calm.matches) {
      grip = { ...goal };
      swing.x.still();
      swing.y.still();
      draw();
      if (first) wake(4);
      return;
    }
    const now = performance.now();
    if (now - struck > 450 && Math.abs(y - grip.y) + Math.abs(r - grip.r) > 4) { // never a flicker, however fast the keys are
      struck = now;
      sparks = Ink.bolt(ink.W > 860 ? [home.l - 24, home.y] : [source()[0], source()[1] + 16], [goal.r + 4, goal.y]);
      charge = 1;
    }
    sent = 0;
    wake(5);
  }
  function measure() {
    if (!ink.alive) return;
    ink.size();
    home = inside(note, hero);
    const o = hero.getBoundingClientRect(), rows = [...title.getClientRects()].map(r => ({ l: r.left - o.left, r: r.right - o.left, t: r.top - o.top + r.height * .12, b: r.bottom - o.top - r.height * .06 }));
    lines = { r: Math.max(...rows.map(r => r.r)), b: Math.max(...rows.map(r => r.b)) };
    texts = [...rows, ...words.map(el => { const r = inside(el, hero), in_ = el.closest(".hosts label") ? 7 : 0; return { l: r.l + in_ / 2, r: r.r - in_ / 2, t: r.t + in_, b: r.b - in_ }; })];
    if (target) hold(target, false);
  }
  mark(ink);
  hero.addEventListener("pointermove", e => {
    if (e.pointerType !== "mouse" || !grip || calm.matches) return;
    const o = hero.getBoundingClientRect(), x = e.clientX - o.left, y = e.clientY - o.top;
    if (mouse.near.goal === 0) { mouse.x.x = x; mouse.y.x = y; }
    [mouse.x.goal, mouse.y.goal, mouse.near.goal] = [x, y, 1];
    [light.x.goal, light.y.goal] = [x / o.width * 2 - 1, y / o.height * 2 - 1];
    wake(1.6);
  }, { passive: true });
  hero.addEventListener("pointerleave", () => { mouse.near.goal = light.x.goal = light.y.goal = 0; if (grip) wake(1.6); });
  Loop.add({ canvas, step: dt => (grip ? step(dt) : false), shown: true });
  return { hold, measure };
})();

// ---------------------------------------------------------------- the edges between the sections
/** Drips as a bar chart: each one hangs as far down as a warning still counts at that age. */
const Drips = (() => {
  const chart = document.querySelector(".fade"), canvas = chart.querySelector("canvas"), bars = [...chart.querySelectorAll("li")];
  let ink = null, grown = calm.matches ? 1 : 0, seen = false, full = 330, at = [], clock = 0;
  function draw() {
    const limbs = [], roof = 26, pull = 1 + Loop.tide.x / 300;
    bars.forEach((bar, i) => {
      const weight = +bar.dataset.weight, long = weight * full * grown * pull, thick = 20 + 20 * weight, drop = thick * .74, x = at[i];
      if (!weight || long < 4) return;
      limbs.push([x, 0, x, roof + long * .5, thick * 1.35, thick * .42], [x, roof + long * .45, x, roof + Math.max(long - drop, long * .5), thick * .42, drop]);
    });
    ink.draw({ limbs, roof, time: clock });
  }
  function step(dt) {
    const more = seen && grown < 1;
    if (more) grown = 1 - (1 - grown) * Math.exp(-dt * 4.2);
    if (grown > .999) grown = 1;
    clock += dt * Math.min(1, Math.abs(Loop.tide.v) / 60 + (more ? 1 : 0));
    draw();
    return more;
  }
  function measure() {
    if (!ink?.alive) return;
    ink.size();
    full = parseFloat(getComputedStyle(chart).getPropertyValue("--full"));
    at = bars.map(b => { const r = inside(b, canvas); return r.l + Math.min(46, (r.r - r.l) * .3); });
    draw();
  }
  new IntersectionObserver((list, watch) => {
    if (!list.some(s => s.isIntersecting)) return;
    watch.disconnect();
    seen = true;
    Loop.wake();
  }, { threshold: .35 }).observe(chart);
  Loop.add({ canvas, step: dt => (ink?.alive ? step(dt) : false), shown: false, start() { if (!ink) { ink = new Ink(canvas, () => measure()); measure(); } } });
  return { measure };
})();

/** Liquid that rises into the last section before the end of the page. */
const Floor = (() => {
  const canvas = document.getElementById("floor");
  let ink = null, peaks = [], clock = 4;
  function draw() {
    const { W, H } = ink, limbs = [], tide = Loop.tide.x, k = Math.max(.25, 1 - tide / 80), base = H - 70;
    for (const [x, tall, lean] of peaks) Ink.tendril(limbs, [x, base + 26], [x + lean * .15, base - tall * .6 * k], [x + lean, base - tall * k], 16 + tall * .2, 1.4);
    ink.draw({ limbs, flood: base + tide * .3, time: clock });
  }
  function measure() {
    if (!ink?.alive) return;
    ink.size();
    const { W, H } = ink, many = Math.max(5, Math.round(W / 150));
    peaks = Array.from({ length: many + 1 }, (_, i) => {
      const wild = k => { const v = Math.sin((i + 1) * k) * 43758.5453; return v - Math.floor(v); };
      return [W * (i + wild(12.9) * .7 - .3) / many, 14 + wild(78.2) ** 2 * (H - 112), (wild(37.7) - .5) * 90];
    });
    draw();
  }
  Loop.add({
    canvas, shown: false,
    start() { if (!ink) { ink = new Ink(canvas, () => measure()); measure(); } },
    step(dt) { if (ink?.alive) { clock += dt * Math.min(1, Math.abs(Loop.tide.v) / 60); draw(); } return false; },
  });
  return { measure };
})();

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
    if (!quiet) story = setTimeout(() => Memory.hold(chosen()), 1700);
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
