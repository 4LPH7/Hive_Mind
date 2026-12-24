"use strict";
// Two labs with the rules of src/trace.rs and src/quorum.rs. The numbers and words come first; the liquid only follows them.
const $ = id => document.getElementById(id);

// ---------------------------------------------------------------- warnings: KINDS, MIN_STRENGTH, PURGE_AFTER_SECS
const Fade = (() => {
  const LEAST = .15, DELETED = 7 * 24, MOST = 2;
  const age = $("age"), start = $("start"), hang = $("hang"), canvas = hang.querySelector("canvas"), least = hang.querySelector(".least span");
  const rows = [...hang.querySelectorAll("li")].map(li => ({ li, half: +li.dataset.half, number: li.querySelector("strong"), words: li.querySelector("span"), long: new Spring(170, 13), x: 0 }));
  let ink = null, full = 360, clock = 0, quiet = [];
  const count = (n, unit) => `${n}\u00a0${unit}${n === 1 ? "" : "s"}`; // a number stays with its unit
  const time = h => [h >= 24 && count(Math.floor(h / 24), "day"), (h % 24 || h < 24) && count(h % 24, "hour")].filter(Boolean).join(" ");

  function update() {
    const h = +age.value, w = +start.value;
    for (const [input, out, text] of [[age, $("age-out"), time(h)], [start, $("start-out"), w.toFixed(2)]]) {
      out.textContent = text;
      input.setAttribute("aria-valuetext", text);
      input.style.setProperty("--at", `${(input.value - input.min) / (input.max - input.min) * 100}%`);
    }
    for (const row of rows) {
      const now = w * 2 ** (-h / row.half), gone = h > DELETED, seen = now >= LEAST && !gone, until = Math.min(DELETED, Math.floor(row.half * Math.log2(w / LEAST)));
      row.number.textContent = gone ? "0" : now.toFixed(2);
      row.words.textContent = gone ? "Deleted" : seen ? `Agents see it for ${time(Math.max(1, until - h))} more` : "Hidden from agents";
      row.li.classList.toggle("gone", !seen);
      row.li.style.setProperty("--w", gone ? 0 : now / MOST);
      row.long.goal = gone ? 0 : now / MOST;
      if (calm.matches) row.long.still();
    }
    draw();
    Loop.wake();
  }
  function draw() {
    if (!ink?.alive) return;
    const roof = 26, limbs = [];
    for (const row of rows) {
      const long = Math.max(0, row.long.x) * full * (1 + Loop.tide.x / 300), thick = 14 + 26 * Math.sqrt(Math.min(1, long / full)), drop = thick * .74, x = row.x;
      if (long < 3) continue;
      limbs.push([x, 0, x, roof + long * .5, thick * 1.35, thick * .42], [x, roof + long * .45, x, roof + Math.max(long - drop, long * .5), thick * .42, Math.min(drop, long * .6)]);
    }
    ink.draw({ limbs, roof, time: clock, quiet });
  }
  function step(dt) {
    const moving = Math.max(...rows.map(r => r.long.step(dt))) * full;
    clock += dt * Math.min(1, moving / 20);
    draw();
    return moving > .4;
  }
  function measure() {
    if (!ink?.alive) return;
    ink.size();
    full = parseFloat(getComputedStyle(hang).getPropertyValue("--full"));
    quiet = [inside(least, canvas)];
    for (const row of rows) { const r = inside(row.li, canvas); row.x = r.l + Math.min(46, (r.r - r.l) * .3); }
    draw();
  }
  age.addEventListener("input", update);
  start.addEventListener("input", update);
  Loop.add({ canvas, shown: false, step, start() { ink ??= new Ink(canvas, () => { mark(ink); measure(); Loop.wake(); }); } });
  update();
  return { measure };
})();

// ---------------------------------------------------------------- lessons: WEIGHTS, PROMOTE_SCORE, PROMOTE_SESSIONS, CHALLENGE_MARGIN
const Trust = (() => {
  const SCORE = 1.5, SESSIONS = 2, MARGIN = 1, MOST = 5;
  const PART = .6, SPIKE = 46, GROUND = 34; // the part of the tank that MOST fills, the tallest spike, and what is always there
  const high = score => ink.H - GROUND - (ink.H - GROUND) * PART * score; // where the liquid stands
  const form = $("trust"), tank = $("tank"), lesson = $("lesson"), verdict = $("verdict"), gate = $("gate"), canvas = tank.querySelector("canvas");
  const says = [["0", "Nothing"], ["0.35", "Helpful"], ["1", "Agrees"], ["1.5", "Proved it"]];
  const rivals = [["0", "None"], ["1.5"], ["2"], ["3"]];
  const level = new Spring(60, 8), grab = new Spring(50, 11), wave = new Spring(130, 5);
  let ink = null, clock = 0, left = 0, sheet = null, label = null, drops = [], sparks = [], charge = 0, held = false;

  for (const [box, name, list] of [...form.querySelectorAll("[data-session]")].map(b => [b, `session-${b.dataset.session}`, says]).concat([[form.querySelector("[data-rival]"), "rival", rivals]])) {
    for (const [value, ...words] of list) {
      const option = document.createElement("label"), input = document.createElement("input"), span = document.createElement("span");
      Object.assign(input, { type: "radio", name, value, defaultChecked: value === (name === "session-b" ? "1" : "0") });
      span.innerText = [...words, ...(+value ? [(+value).toFixed(2)] : [])].join("\n");
      option.append(input, span);
      box.append(option);
    }
  }
  function judge() {
    const data = new FormData(form), backed = ["b", "c", "d"].map(s => +data.get(`session-${s}`)).filter(Boolean);
    const score = backed.reduce((a, b) => a + b, 0), rival = +data.get("rival"), need = rival ? Math.max(rival, SCORE) + MARGIN : SCORE;
    return { sessions: backed.length, score, need, rival, trusted: backed.length >= SESSIONS && score >= need };
  }
  function explain({ sessions, score, need, rival, trusted }) {
    const worth = `${score.toFixed(2)} of ${need.toFixed(2)}`;
    if (trusted) return `Backed by ${sessions} sessions, worth ${worth}. Agents see it first, without a label.${rival ? " The older lesson loses its place." : ""}`;
    if (sessions < SESSIONS) return `Backed by ${sessions} of the ${SESSIONS} sessions it needs, worth ${worth}. The one that wrote it does not count.`;
    return `Backed by ${sessions} sessions, but worth only ${worth}.${rival ? ` It has to beat the older lesson by ${MARGIN.toFixed(2)}.` : " Agents see it marked as unverified."}`;
  }
  function update(first = false) {
    const now = judge(), { score, need, trusted } = now, share = score / MOST;
    verdict.firstElementChild.textContent = trusted ? "Trusted" : "Unverified";
    verdict.lastElementChild.textContent = explain(now);
    gate.firstElementChild.textContent = `Trusted from ${need.toFixed(2)}`;
    tank.classList.toggle("trusted", trusted);
    tank.style.setProperty("--gate", need / MOST * PART * 100);
    tank.style.setProperty("--level", share * PART * 100);
    if (!first && share > level.goal && sheet && !calm.matches) drops.push({ x: .3 + Math.random() * .4, y: sheet.b + 30, v: 40, size: 10 + 8 * (share - level.goal) * MOST });
    level.goal = share;
    grab.goal = trusted ? 1 : 0;
    if (first || calm.matches) { level.still(); grab.still(); }
    else if (trusted && !held && sheet) {
      sparks = Ink.bolt([sheet.x, high(share)], [sheet.x, sheet.b + 24]);
      charge = 1;
    }
    held = trusted;
    left = 1.6;
    if (sheet) { place(); setTimeout(() => { place(); draw(); }, 320); } // once more after the line has moved
    draw();
    Loop.wake();
  }
  function draw() {
    if (!ink?.alive || !sheet) return;
    const { W, H } = ink, g = Math.max(0, Math.min(1.1, grab.x)), some = Math.min(1, level.x * 8), spike = Math.min(SPIKE, H * .08), limbs = [];
    // the highest spike stands exactly as high as the score, so it reaches the line when the score does
    const top = high(Math.max(0, level.x)) + spike * some + 4 + Loop.tide.x * .3;
    for (const [x, lean, h, thick] of [[.16, 20, .56, 14], [.38, -26, .87, 18], [.64, 24, .65, 15], [.87, -18, 1, 18]]) {
      const tall = spike * h * (1 + wave.x * Math.sin(x * 40)) * some;
      Ink.tendril(limbs, [W * x, top + 24], [W * x + lean * .2, top - tall * .5], [W * x + lean, top - tall + Math.sin(clock * 2 + x * 9) * 2], thick, 1.4);
    }
    let box;
    if (g > .02) {
      const wide = (sheet.r - sheet.l) / 2, y = top + 30 + (sheet.y - top - 30) * g;
      box = [sheet.x, y, wide * (.4 + .6 * g) + 34, ((sheet.b - sheet.t) / 2 + 30) * (.3 + .7 * g)];
      for (const s of [-1, 1]) {
        const foot = [sheet.x + s * wide * .5, top + 30], hand = [sheet.x + s * wide * .62, y + box[3] - 20], mid = [foot[0] + s * 40 + Math.sin(clock * 1.4 + s) * 6, (foot[1] + hand[1]) / 2];
        Ink.arm(limbs, foot, mid, hand, 34 * g, 26 * g, .62);
        Ink.sinew(limbs, [foot[0] + 22 * s, foot[1]], mid, hand, 20, clock * .5 + s, 4.4 * g);
      }
    }
    for (const d of drops) limbs.push([W * d.x, d.y, W * d.x, d.y - 8 - d.v * .03, d.size, d.size * .3]);
    ink.draw({ limbs, box, flood: top, time: clock, quiet: held ? [sheet] : [sheet, label], charge, sparks: sparks.slice(0, Math.ceil(sparks.length * Math.min(1, (1 - charge) * 5 + .25))) });
  }
  function step(dt) {
    left = Math.max(0, left - dt);
    charge = Math.max(0, charge - dt / .34);
    for (const d of drops) { d.v += 2400 * dt; d.y += d.v * dt; }
    const top = high(level.x);
    if (drops.some(d => d.y > top)) { drops = drops.filter(d => d.y <= top); wave.v += 9; }
    const moving = level.step(dt) * 300 + grab.step(dt) * 200 + wave.step(dt) * 30;
    clock += dt * Math.min(1, moving / 12 + left);
    draw();
    return moving > .5 || left > 0 || charge > 0 || drops.length > 0;
  }
  function place() {
    const a = inside(lesson, canvas), b = inside(verdict, canvas);
    sheet = { ...a, b: b.b, y: (a.t + b.b) / 2 };
    label = inside(gate.firstElementChild, canvas);
  }
  function measure() {
    if (!ink?.alive) return;
    ink.size();
    place();
    draw();
  }
  form.addEventListener("change", () => update());
  form.addEventListener("reset", () => setTimeout(update));
  form.addEventListener("submit", e => e.preventDefault());
  Loop.add({ canvas, shown: false, step: dt => (ink?.alive && sheet ? step(dt) : false), start() { ink ??= new Ink(canvas, () => { mark(ink); measure(); Loop.wake(); }); } });
  update(true);
  return { measure };
})();

function measureAll() { Fade.measure(); Trust.measure(); }
document.fonts.ready.then(measureAll);
let resizing = 0;
addEventListener("resize", () => { clearTimeout(resizing); resizing = setTimeout(measureAll, 60); });
