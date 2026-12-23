"use strict";
// Two labs with the rules of src/trace.rs and src/quorum.rs. The numbers and words come first; the liquid only follows them.
const $ = id => document.getElementById(id);

// ---------------------------------------------------------------- warnings: KINDS, MIN_STRENGTH, PURGE_AFTER_SECS
const Fade = (() => {
  const LEAST = .15, DELETED = 7 * 24, MOST = 2;
  const age = $("age"), start = $("start"), hang = $("hang"), canvas = hang.querySelector("canvas");
  const rows = [...hang.querySelectorAll("li")].map(li => ({ li, half: +li.dataset.half, number: li.querySelector("strong"), words: li.querySelector("span"), long: new Spring(170, 13), x: 0 }));
  let ink = null, full = 360, clock = 0;
  const time = h => (h < 48 ? `${h} ${h === 1 ? "hour" : "hours"}` : `${Math.floor(h / 24)} days${h % 24 ? ` ${h % 24} h` : ""}`);

  function update() {
    const h = +age.value, w = +start.value;
    for (const [input, out, text] of [[age, $("age-out"), time(h)], [start, $("start-out"), w.toFixed(2)]]) {
      out.textContent = text;
      input.setAttribute("aria-valuetext", text);
      input.style.setProperty("--at", `${(input.value - input.min) / (input.max - input.min) * 100}%`);
    }
    for (const row of rows) {
      const now = w * 2 ** (-h / row.half), gone = h > DELETED, seen = now >= LEAST && !gone, until = row.half * Math.log2(w / LEAST);
      row.number.textContent = gone ? "0" : now.toFixed(2);
      row.words.textContent = gone ? "Deleted" : seen ? `Agents see it for ${time(Math.min(DELETED, Math.max(1, Math.floor(until))) - h || 1)} more` : "Hidden from agents";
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
    ink.draw({ limbs, roof, time: clock });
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
    for (const row of rows) { const r = inside(row.li, canvas); row.x = r.l + Math.min(46, (r.r - r.l) * .3); }
    draw();
  }
  age.addEventListener("input", update);
  start.addEventListener("input", update);
  Loop.add({ canvas, shown: false, step, start() { if (!ink) { ink = new Ink(canvas, () => { mark(ink); measure(); }); mark(ink); measure(); } } });
  update();
  return { measure };
})();

// ---------------------------------------------------------------- lessons: WEIGHTS, PROMOTE_SCORE, PROMOTE_SESSIONS, CHALLENGE_MARGIN
const Trust = (() => {
  const SCORE = 1.5, SESSIONS = 2, MARGIN = 1, MOST = 5;
  const form = $("trust"), tank = $("tank"), lesson = $("lesson"), verdict = $("verdict"), gate = $("gate"), canvas = tank.querySelector("canvas");
  const says = [["0", "Nothing"], ["0.35", "Helpful"], ["1", "Found it too"], ["1.5", "Proved it"]];
  const rivals = [["0", "None"], ["1.5"], ["2"], ["3"]];
  const level = new Spring(60, 8), grab = new Spring(50, 11), wave = new Spring(130, 5);
  let ink = null, clock = 0, left = 0, sheet = null, label = null, drops = [], sparks = [], charge = 0, held = false;

  for (const [box, name, list] of [...form.querySelectorAll("[data-session]")].map(b => [b, `session-${b.dataset.session}`, says]).concat([[form.querySelector("[data-rival]"), "rival", rivals]])) {
    for (const [value, ...words] of list) {
      const label = document.createElement("label"), input = document.createElement("input"), span = document.createElement("span");
      Object.assign(input, { type: "radio", name, value, defaultChecked: value === (name === "session-b" ? "1" : "0") });
      span.innerText = [...words, ...(+value ? [(+value).toFixed(2)] : [])].join("\n");
      label.append(input, span);
      box.append(label);
    }
  }
  function judge() {
    const data = new FormData(form), backed = ["b", "c", "d"].map(s => +data.get(`session-${s}`)).filter(Boolean);
    const score = backed.reduce((a, b) => a + b, 0), rival = +data.get("rival"), need = rival ? Math.max(rival, SCORE) + MARGIN : SCORE;
    return { sessions: backed.length, score, need, rival, trusted: backed.length >= SESSIONS && score >= need };
  }
  function update(first = false) {
    const { sessions, score, need, rival, trusted } = judge();
    const count = `${score.toFixed(2)} of ${need.toFixed(2)}, from ${sessions} ${sessions === 1 ? "session" : "sessions"}.`;
    verdict.textContent = trusted
      ? `Trusted. ${count} Agents see it first, without a label.${rival ? " The older lesson loses its place." : ""}`
      : `UNVERIFIED. ${count} ${sessions < SESSIONS && score >= need ? "One session alone is not enough." : rival ? `It has to beat the older lesson by ${MARGIN.toFixed(2)}.` : "Agents see it with that label."}`;
    gate.firstElementChild.textContent = `Trusted from ${need.toFixed(2)}`;
    tank.style.setProperty("--gate", need / MOST * 60);
    tank.style.setProperty("--level", score / MOST * 60);
    if (!first && score / MOST > level.goal && ink?.alive && !calm.matches) drops.push({ x: .3 + Math.random() * .4, y: 0, v: 40, size: 10 + 8 * (score / MOST - level.goal) * MOST });
    level.goal = score / MOST;
    grab.goal = trusted ? 1 : 0;
    if (first || calm.matches) { level.still(); grab.still(); }
    else if (trusted && !held && ink?.alive) {
      const { H, W } = ink;
      sparks = Ink.bolt([W * .42, H - score / MOST * .6 * H], [sheet.x, sheet.b + 16]);
      charge = 1;
    }
    held = trusted;
    left = 1.6;
    if (ink?.alive) setTimeout(() => { label = inside(gate.firstElementChild, tank); draw(); }, 320); // after the line has moved
    draw();
    Loop.wake();
  }
  function draw() {
    if (!ink?.alive) return;
    const { W, H } = ink, g = Math.max(0, Math.min(1.1, grab.x)), top = H - Math.max(.004, level.x) * .6 * H + Loop.tide.x * .3, limbs = [];
    const lift = y => top + 30 + (y - top - 30) * g;
    for (const [x, lean, h, thick] of [[.1, 20, 26, 14], [.34, -26, 40, 18], [.62, 24, 30, 15], [.86, -18, 46, 18]]) {
      const tall = h * (1 + wave.x * Math.sin(x * 40)) * Math.min(1, level.x * 8);
      Ink.tendril(limbs, [W * x, top + 24], [W * x + lean * .2, top - tall * .5], [W * x + lean, top - tall + Math.sin(clock * 2 + x * 9) * 3], thick, 1.4);
    }
    let box;
    if (g > .02) {
      const wide = (sheet.r - sheet.l) / 2, y = lift(sheet.y);
      box = [sheet.x, y, wide * (.4 + .6 * g) + 30, ((sheet.b - sheet.t) / 2 + 26) * (.3 + .7 * g)];
      for (const s of [-1, 1]) {
        const foot = [sheet.x + s * wide * .5, top + 30], hand = [sheet.x + s * wide * .62, y + box[3] - 20], mid = [foot[0] + s * 40 + Math.sin(clock * 1.4 + s) * 6, (foot[1] + hand[1]) / 2];
        Ink.arm(limbs, foot, mid, hand, 34 * g, 26 * g, .62);
        Ink.sinew(limbs, [foot[0] + 22 * s, foot[1]], mid, hand, 20, clock * .5 + s, 4.4 * g);
      }
    }
    for (const d of drops) limbs.push([W * d.x, d.y, W * d.x, d.y - 8 - d.v * .03, d.size, d.size * .3]);
    ink.draw({ limbs, box, flood: top, time: clock, quiet: [label, ...(g > .3 ? [sheet] : [])], sparks: sparks.slice(0, Math.ceil(sparks.length * Math.min(1, (1 - charge) * 5 + .25))), charge });
  }
  function step(dt) {
    left = Math.max(0, left - dt);
    charge = Math.max(0, charge - dt / .34);
    for (const d of drops) { d.v += 2400 * dt; d.y += d.v * dt; }
    const top = ink ? ink.H - level.x * .6 * ink.H : 0;
    if (drops.some(d => d.y > top)) { drops = drops.filter(d => d.y <= top); wave.v += 9; }
    const moving = level.step(dt) * 300 + grab.step(dt) * 200 + wave.step(dt) * 30;
    clock += dt * Math.min(1, moving / 12 + left);
    draw();
    return moving > .5 || left > 0 || charge > 0 || drops.length > 0;
  }
  function measure() {
    if (!ink?.alive) return;
    ink.size();
    const a = inside(lesson, tank), b = inside(verdict, tank);
    sheet = { ...a, b: b.b, y: (a.t + b.b) / 2 };
    label = inside(gate.firstElementChild, tank);
    draw();
  }
  form.addEventListener("change", () => update());
  form.addEventListener("reset", () => setTimeout(update));
  form.addEventListener("submit", e => e.preventDefault());
  Loop.add({ canvas, shown: false, step: dt => (ink?.alive ? step(dt) : false), start() { if (!ink) { ink = new Ink(canvas, () => { mark(ink); measure(); }); measure(); } } });
  update(true);
  return { measure };
})();

function measureAll() { Fade.measure(); Trust.measure(); }
document.fonts.ready.then(measureAll);
let resizing = 0;
addEventListener("resize", () => { clearTimeout(resizing); resizing = setTimeout(measureAll, 60); });
