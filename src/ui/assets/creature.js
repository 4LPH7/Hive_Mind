"use strict";
// The memory in the app: one mass that keeps the open note and holds on to every agent that is connected. What it holds is
// what is true, so an agent without an arm has no memory. On the other screens it lies along the bottom edge.
// Drawn by ink.js; without WebGL2 the words and marks of the page say the same.

const Creature = (() => {
  const canvas = document.getElementById("creature"), ink = new Ink(canvas, () => { mark(ink); measure(); });
  const arms = new Map(); // key -> { el, at, goal, out }
  const box = Object.fromEntries(["x", "y", "w", "h"].map(k => [k, new Spring(70, 14)])), floor = new Spring(60, 13);
  const light = { x: new Spring(60, 13), y: new Spring(60, 13) };
  let note = null, texts = [], clock = 0, left = 0, sparks = [], charge = 0, struck = -9, work = 0, placed = false, still = calm.matches;

  const frame = el => { const r = el.getBoundingClientRect(); return { l: r.left, r: r.right, t: r.top, b: r.bottom, x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2, h: r.height }; };
  const wave = k => Math.sin(clock * .8 + k) * 4;

  /** Where an arm leaves the mass, spread over its near side. */
  const source = (i, n) => (ink.W > 860
    ? [box.x.x - box.w.x + 24, mix(box.y.x - box.h.x + 34, box.y.x + box.h.x - 34, n > 1 ? i / (n - 1) : .5)]
    : [ink.W - 30, box.y.x - box.h.x + 20]);

  function limbs() {
    const out = [], { W, H } = ink, wide = W > 860, [x, y, w, h] = [box.x.x, box.y.x, box.w.x, box.h.x], l = x - w, r = x + w, t = y - h, b = y + h;
    if (wide) {
      out.push([W + 50, t - 10, r - 10, t + 46, 120, 62], [W + 40, b, x + w * .4, b + 14, 130, 58], [l + 46, t + 36, l + 40, b - 16, 46, 52]);
      Ink.tendril(out, [W + 6, t - 20], [W - 10, t - 130], [W - 70 + wave(0), Math.max(74, t - 206)], 66, 1.6, 7);
      Ink.tendril(out, [x + 60, t], [x - 30, t - 74], [x - 150, t - 44 + wave(1)], 28, 1.2, 7);
      Ink.tendril(out, [l + 60, b - 6], [l - 20, b + 78], [l - 132, b + 40 + wave(2)], 34, 1.4, 7);
      Ink.tendril(out, [x + 40, b + 10], [x - 40, b + 90], [x - 170, b + 96 + wave(3)], 44, 1.6, 7);
    } else if (note) {
      Ink.tendril(out, [W * .7, t + 8], [W * .72, t - 40], [W * .62 + wave(0), t - 62], 26, 1.4);
      Ink.tendril(out, [W * .2, t + 8], [W * .18, t - 24], [W * .26 + wave(1), t - 38], 20, 1.2);
    }
    const level = floor.x + Loop.tide.x * .4;
    if (level < H + 60) for (const [at, lean, tall, thick] of [[.05, 22, 40, 14], [.2, -18, 26, 12], [.42, 26, 48, 17], [.63, -22, 30, 13], [.84, 24, 54, 18]]) {
      Ink.tendril(out, [W * at, level + 26], [W * at + lean * .2, level - tall * .5], [W * at + lean, level - tall + wave(at * 40)], thick, 1.4);
    }
    const list = [...arms.values()];
    list.forEach((arm, i) => {
      const o = Math.max(0, Math.min(1.06, arm.out.x));
      if (o < .02) return;
      const { at } = arm, from = source(i, list.length), e = soft(Math.min(1, o)), R = (at.h / 2 + 4) * Math.min(1, .3 + .7 * o), to = [mix(from[0], at.r + 8, e), mix(from[1], at.y, e)];
      const mid = wide ? [mix(from[0], to[0], .5), mix(from[1], to[1], .8) + arm.swing.x] : [Math.max(to[0] + 60, W - 10), (from[1] + to[1]) / 2 + arm.swing.x];
      const far = Math.min(1, Math.hypot(from[0] - to[0], from[1] - to[1]) / 520);
      Ink.arm(out, from, mid, to, (25 - 8 * far) * o, R * .66, .6);
      Ink.sinew(out, [from[0] + 8, from[1] - 16], mid, to, 15, i * 2.1 + clock * .35, 3.8 * o);
      const long = mix(to[0], at.l + 8, e); // it closes around the word when it gets there
      out.push([long, to[1], to[0], to[1], R * .94, R]);
      if (o > .6) {
        const k = Math.min(1, (o - .6) * 2.6), reach = Math.min(44, at.l - 4) * k;
        Ink.tendril(out, [long + 14, at.y - R * .5], [long - 4, at.y - R - 9], [long - reach * .66, at.y - R + 2 - wave(i)], 6, .6);
        Ink.tendril(out, [long + 4, at.y], [long - reach * .5, at.y - 4], [long - reach, at.y + 8 + wave(i + 3)], 7, .6);
        Ink.tendril(out, [long + 12, at.y + R * .5], [long - 2, at.y + R + 8], [long - reach * .5, at.y + R + 12 + wave(i + 5)], 5.4, .6);
      }
    });
    return out;
  }
  function draw() {
    if (!ink.alive || !placed) return;
    const quick = Math.sin(work * 9) * .5 + .5;
    ink.draw({
      limbs: limbs(), time: clock, look: [light.x.x, light.y.x], quiet: texts, flood: floor.x + Loop.tide.x * .4, charge,
      box: note || box.y.x - box.h.x < ink.H ? [box.x.x, box.y.x, box.w.x, box.h.x] : undefined,
      sparks: sparks.slice(0, Math.ceil(sparks.length * Math.min(1, (1 - charge) * 5 + .25))),
      pulse: work ? [box.x.x - box.w.x * .5, box.y.x + box.h.x, .35 + .5 * quick] : [0, 0, 0],
    });
  }
  function step(dt) {
    left = Math.max(0, left - dt);
    clock += dt * soft(Math.min(1, left / 1.2));
    charge = Math.max(0, charge - dt / .34);
    if (work) work += dt;
    let moving = 0;
    for (const s of [...Object.values(box), floor, light.x, light.y]) moving = Math.max(moving, s.step(dt));
    for (const [key, arm] of arms) {
      for (const k of ["l", "r", "y", "h"]) { const gap = arm.goal[k] - arm.at[k]; arm.at[k] += gap * (1 - Math.exp(-dt * 18)); moving = Math.max(moving, Math.abs(gap)); }
      moving = Math.max(moving, arm.out.step(dt) * 200, arm.swing.step(dt));
      if (!arm.out.goal && arm.out.x < .02) arms.delete(key);
    }
    draw();
    return moving > .4 || left > 0 || charge > 0 || work > 0;
  }
  function wake(seconds) {
    if (still) { settle(); return; }
    left = Math.max(left, seconds);
    Loop.wake();
  }
  function settle() {
    for (const s of [...Object.values(box), floor, light.x, light.y]) s.still();
    for (const [key, arm] of arms) { arm.at = { ...arm.goal }; arm.out.still(); arm.swing.still(); if (!arm.out.goal) arms.delete(key); }
    draw();
  }
  function flash(to) {
    const now = performance.now();
    if (still || now - struck < 450) return; // never a flicker
    struck = now;
    sparks = Ink.bolt([box.x.x - box.w.x, box.y.x], to);
    charge = 1;
  }

  /** Go around this note (none: lie down at the bottom edge) and hold these words, [key, element] each. */
  function pose(at, held = [], { strike = null } = {}) {
    note = at;
    const keep = new Set(held.map(([key]) => key));
    for (const [key, arm] of arms) if (!keep.has(key)) arm.out.goal = 0;
    for (const [key, el] of held) {
      const goal = frame(el), arm = arms.get(key) ?? { at: { ...goal }, out: new Spring(80, 13), swing: new Spring(150, 11) };
      Object.assign(arm, { el, goal });
      arm.out.goal = 1;
      arms.set(key, arm);
      if (key === strike) { arm.swing.v = 260; flash([goal.r + 4, goal.y]); }
    }
    measure();
    wake(3);
  }
  function measure() {
    if (!ink.alive) return;
    ink.size();
    const { W, H } = ink, wide = W > 860;
    if (note) {
      const r = frame(note);
      box.x.goal = r.x;
      box.y.goal = r.y;
      box.w.goal = (r.r - r.l) / 2 + (wide ? 34 : 60);
      box.h.goal = (r.b - r.t) / 2 + (wide ? 30 : 26);
      floor.goal = H + 90;
    } else {
      box.x.goal = W * .7;
      box.y.goal = H + 340; // with everything that hangs on it
      box.w.goal = 200;
      box.h.goal = 60;
      // along the bottom, unless a long list needs the room
      const list = document.querySelector("main section:not([hidden])");
      floor.goal = H - (list?.getBoundingClientRect().bottom + scrollY || 0) > 110 ? H - 34 : H + 90;
    }
    for (const arm of arms.values()) if (arm.el.isConnected) arm.goal = frame(arm.el);
    texts = [...document.querySelectorAll("[data-quiet]")].filter(el => el.getClientRects().length).map(el => { const r = frame(el), in_ = +el.dataset.quiet; return { l: r.l + in_ / 2, r: r.r - in_ / 2, t: r.t + in_, b: r.b - in_ }; });
    if (!placed) { placed = true; for (const s of [...Object.values(box), floor]) s.still(); }
    draw();
  }

  mark(ink);
  Loop.add({ canvas, shown: true, step: dt => (ink.alive ? step(dt) : false) });
  addEventListener("scroll", () => { for (const arm of arms.values()) if (arm.el.isConnected) arm.at = arm.goal = frame(arm.el); measure(); if (note) { box.x.still(); box.y.still(); } draw(); }, { passive: true });
  addEventListener("resize", () => { measure(); settle(); });
  addEventListener("pointermove", e => {
    if (e.pointerType !== "mouse" || still) return;
    [light.x.goal, light.y.goal] = [e.clientX / innerWidth * 2 - 1, e.clientY / innerHeight * 2 - 1];
    wake(1);
  }, { passive: true });
  return {
    pose, measure,
    /** Light runs through it while Hive works. */
    busy(on) { work = on && !still ? .001 : 0; wake(1); },
    calm(on) { still = on || calm.matches; if (still) { charge = work = 0; settle(); } else wake(1); },
  };
})();
