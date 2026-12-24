"use strict";
// The memory in the app: one mass that keeps the open note and holds on to every agent that is connected. What it holds is
// what is true, so an agent without an arm has no memory. On the other screens it lies along the bottom edge.
// Drawn by ink.js; without WebGL2 the words and rings of the page say the same.

const Creature = (() => {
  const ROOM = 10, AROUND = 30, LEAST = 250; // from what it holds to the outline: a row, and the note; and how tall it is at least
  const canvas = document.getElementById("creature"), ink = new Ink(canvas, () => { mark(ink); measure(); wake(3); });
  const arms = new Map(); // key -> { el, at, goal, out, swing }
  const box = Object.fromEntries(["x", "y", "w", "h"].map(k => [k, new Spring(70, 14)])), floor = new Spring(60, 13);
  const light = { x: new Spring(60, 13), y: new Spring(60, 13) };
  const work = { on: [], next: 0, turn: 0 }; // what the memory reaches for while Hive works
  let note = null, head = 0, list = 0, texts = [], clock = 0, left = 0, sparks = [], charge = 0, struck = -9, placed = false, still = calm.matches; // head, list: how far the headline and the list reach to the right

  /** An element without the padding above and below it. */
  function frame(el) {
    const r = el.getBoundingClientRect(), s = getComputedStyle(el), t = r.top + parseFloat(s.paddingTop), b = r.bottom - parseFloat(s.paddingBottom);
    return { l: r.left, r: r.right, t, b, x: (r.left + r.right) / 2, y: (t + b) / 2, h: b - t };
  }
  const wave = k => Math.sin(clock * .8 + k) * 4;
  const between = (low, x, high) => Math.max(low, Math.min(high, x));

  /** Where the arm for a row leaves the mass: about level with it. */
  const source = row => (ink.W > 860
    ? [box.x.x - box.w.x + 30, between(box.y.x - box.h.x + 34, mix(row.y, box.y.x, .4), Math.max(box.y.x - box.h.x + 34, box.y.x + box.h.x - 34))]
    : [ink.W - 30, box.y.x - box.h.x + 20]);

  function limbs() {
    const out = [], { W, H } = ink, wide = W > 860, [x, y, w, h] = [box.x.x, box.y.x, box.w.x, box.h.x], l = x - w, r = x + w, t = y - h, b = y + h;
    if (wide) {
      // it comes in from the right edge of the window
      out.push([W + 50, t + 24, r - 10, t + 62, 104, 60], [W + 40, b, x + w * .4, b - 32, 130, 52], [l + 46, t + 40, l + 42, b - 18, 44, 50]);
      // up beside the headline, where there is room for it
      const beside = W - head, low = Math.max(list + 30, l - 118);
      if (beside > 90) Ink.tendril(out, [W + 14, t - 20], [W - 12, t - 90], [W - Math.min(74, beside * .5) + wave(0), Math.max(84, t - 150)], 60, 1.6, 7);
      if (l - low > 40) Ink.tendril(out, [l + 60, b - 22], [l - 10, b + 84], [low, b + 52 + wave(2)], 38, 1.4, 7);
      Ink.tendril(out, [x + 40, b - 28], [x - 40, b + 90], [x - 170, b + 96 + wave(3)], 50, 1.6, 7);
    } else if (note) {
      Ink.tendril(out, [W * .7, t + 8], [W * .72, t - 40], [W * .62 + wave(0), t - 62], 26, 1.4);
      Ink.tendril(out, [W * .2, t + 8], [W * .18, t - 24], [W * .26 + wave(1), t - 38], 20, 1.2);
    }
    const level = floor.x + Loop.tide.x * .4;
    if (level < H + 60) for (const [at, lean, tall, thick] of [[.05, 22, 40, 14], [.2, -18, 26, 12], [.42, 26, 48, 17], [.63, -22, 30, 13], [.84, 24, 54, 18]]) {
      Ink.tendril(out, [W * at, level + 26], [W * at + lean * .2, level - tall * .5], [W * at + lean, level - tall + wave(at * 40)], thick, 1.4);
    }
    const rows = [...arms.values()].sort((a, b) => a.at.y - b.at.y);
    rows.forEach((arm, i) => {
      const o = between(0, arm.out.x, 1.06);
      if (o < .02) return;
      const { at } = arm, from = source(at), e = soft(Math.min(1, o)), R = (at.h / 2 + ROOM) * Math.min(1, .3 + .7 * o), to = [mix(from[0], at.r + 8, e), mix(from[1], at.y, e)];
      // it comes in level with the row, so it stays off the rows above and below
      const mid = wide ? [mix(from[0], to[0], .5), to[1] + arm.swing.x] : [Math.max(to[0] + 60, W - 10), mix(from[1], to[1], .7) + arm.swing.x];
      const far = Math.min(1, Math.hypot(from[0] - to[0], from[1] - to[1]) / 520);
      Ink.arm(out, from, mid, to, (26 - 8 * far) * o, R * .6, .6);
      Ink.sinew(out, [from[0] + 8, from[1] - 16], mid, to, 15, i * 2.1 + clock * .35, 3.8 * o);
      const end = mix(to[0], at.l + 8, e); // it closes around the row when it gets there
      out.push([end, to[1], to[0], to[1], R * .96, R]);
      if (o < .6) return;
      const reach = Math.min(60, at.l - 6) * Math.min(1, (o - .6) * 2.6); // three claws past it, all within its own row
      Ink.tendril(out, [end + 20, at.y - R * .5], [end - reach * .3, at.y - R * .95], [end - reach * .78, at.y - R * .5 - wave(i) * .6], 8, .6);
      Ink.tendril(out, [end + 6, at.y], [end - reach * .5, at.y - 6], [end - reach, at.y + 8 + wave(i + 3)], 9, .6);
      Ink.tendril(out, [end + 18, at.y + R * .5], [end - reach * .3, at.y + R * .9], [end - reach * .64, at.y + R * .72 + wave(i + 5) * .6], 7, .6);
      // two rows that touch are held by one body, so that no line runs between their words
      const up = rows[i - 1], gap = up ? at.y - at.h / 2 - up.at.y - up.at.h / 2 : 99, half = gap / 2 + 4;
      if (gap < 44 && up.out.x > .6) out.push([Math.max(at.l, up.at.l) + 14, at.y - at.h / 2 - gap / 2, Math.min(at.r, up.at.r) - 6, at.y - at.h / 2 - gap / 2, half, half]);
    });
    return out;
  }
  function draw() {
    if (!ink.alive || !placed) return;
    ink.draw({
      limbs: limbs(), time: clock, look: [light.x.x, light.y.x], quiet: texts, flood: floor.x + Loop.tide.x * .4, charge,
      box: note || box.y.x - box.h.x < ink.H ? [box.x.x, box.y.x, box.w.x, box.h.x] : undefined,
      sparks: sparks.slice(0, Math.ceil(sparks.length * Math.min(1, (1 - charge) * 5 + .25))),
    });
  }
  function step(dt) {
    left = Math.max(0, left - dt);
    clock += dt * soft(Math.min(1, left / 1.2));
    charge = Math.max(0, charge - dt / .34);
    work.next -= dt;
    if (work.on.length && work.next <= 0) {
      work.next = .52;
      flash(frame(work.on[work.turn++ % work.on.length]), .5);
    }
    let moving = 0;
    for (const s of [...Object.values(box), floor, light.x, light.y]) moving = Math.max(moving, s.step(dt));
    for (const [key, arm] of arms) {
      for (const k of ["l", "r", "y", "h"]) { const gap = arm.goal[k] - arm.at[k]; arm.at[k] += gap * (1 - Math.exp(-dt * 18)); moving = Math.max(moving, Math.abs(gap)); }
      moving = Math.max(moving, arm.out.step(dt) * 200, arm.swing.step(dt));
      if (!arm.out.goal && arm.out.x < .02) arms.delete(key);
    }
    draw();
    return moving > .4 || left > 0 || charge > 0 || work.on.length > 0;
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
  /** Lightning from the mass to the end of a row, never more than two in a second. */
  function flash(row, power = 1) {
    const now = performance.now();
    if (still || now - struck < 450) return;
    struck = now;
    sparks = Ink.bolt(source(row), [row.r + 6, row.y]).map(piece => piece.with(4, piece[4] * power));
    charge = 1;
  }

  /** Go around this note (none: lie down at the bottom edge) and hold these rows, [key, element] each. */
  function pose(at, held = [], { strike = null } = {}) {
    note = at;
    const keep = new Set(held.map(([key]) => key));
    for (const [key, arm] of arms) if (!keep.has(key)) arm.out.goal = 0;
    for (const [key, el] of held) {
      const goal = frame(el), arm = arms.get(key) ?? { at: { ...goal }, out: new Spring(80, 13), swing: new Spring(150, 11) };
      Object.assign(arm, { el, goal });
      arm.out.goal = 1;
      arms.set(key, arm);
    }
    measure();
    const hit = arms.get(strike);
    if (hit) { hit.swing.v = 260; flash(hit.goal); }
    wake(3);
  }
  /** Every line of the headline, as wide as it is written. */
  function lines(h1) {
    const range = document.createRange();
    range.selectNodeContents(h1);
    return [...range.getClientRects()].map(r => ({ l: r.left, r: r.right, t: r.top + r.height * .12, b: r.bottom - r.height * .06 }));
  }
  function measure() {
    if (!ink.alive) return;
    ink.size();
    canvas.classList.toggle("scrolls", innerWidth > document.documentElement.clientWidth);
    const { W, H } = ink, wide = W > 860, screen = document.querySelector("main section:not([hidden])"), h1 = screen?.querySelector("h1");
    const title = h1 ? lines(h1) : [], words = [...document.querySelectorAll("[data-quiet]")].filter(el => el.getClientRects().length);
    head = Math.max(0, ...title.map(r => r.r));
    texts = [...title, ...words.map(el => (el === note && wide ? { ...frame(el), r: W + 40 } : frame(el)))]; // beside the note is only the body of the mass: no light there
    if (note) {
      const r = frame(note);
      list = Math.max(0, ...texts.filter(q => q.r < r.l && q.b > r.t).map(q => q.r));
      const tall = Math.max(r.h + 2 * AROUND, wide ? LEAST : 0);
      box.x.goal = r.x;
      box.y.goal = r.t - AROUND + tall / 2;
      box.w.goal = (r.r - r.l) / 2 + (wide ? 34 : 60);
      box.h.goal = tall / 2;
      floor.goal = H + 90;
    } else {
      box.x.goal = W * .7;
      box.y.goal = H + 340; // with everything that hangs on it
      box.w.goal = 200;
      box.h.goal = 60;
      // along the bottom, unless a long list needs the room
      floor.goal = H - (screen?.getBoundingClientRect().bottom + scrollY || 0) > 110 ? H - 34 : H + 90;
    }
    for (const arm of arms.values()) if (arm.el.isConnected) arm.goal = frame(arm.el);
    if (!placed) { placed = true; for (const s of [...Object.values(box), floor]) s.still(); }
    draw();
  }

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
    /** Thin lightning runs from it to these rows, again and again, while Hive works on them. */
    busy(rows = []) { work.on = still ? [] : rows; work.next = 0; wake(1); },
    calm(on) {
      const was = still;
      still = on || calm.matches;
      document.documentElement.classList.toggle("calm", still);
      if (still) { charge = 0; work.on = []; settle(); } else if (was) wake(1);
    },
  };
})();
