"use strict";
// Two labs with the rules of src/trace.rs and src/quorum.rs. The numbers and words come first; the glass only follows them.
const $ = id => document.getElementById(id);
const scene = (name, tips, light) => {
  const canvas = document.querySelector(`canvas[data-scene=${name}]`), sheet = new Sheet(canvas, { shown: name !== "trust", arrive: true, tips, light });
  addEventListener("resize", () => sheet.measure());
  document.fonts.ready.then(() => sheet.measure());
  return sheet;
};
const count = (n, unit) => `${n}\u00a0${unit}${n === 1 ? "" : "s"}`; // a number stays with its unit
/** How full a tube is, from 0 to 1. */
const fill = (tube, share) => {
  const i = tube.firstElementChild;
  i.style.setProperty("--full", Math.min(1, share));
  i.classList.toggle("none", share < .004);
};

scene("lead", () => [], () => ({ look: [1, 1, 6, 0], areas: [] })); // only for the light at the pointer

// ---------------------------------------------------------------- warnings: KINDS, MIN_STRENGTH, PURGE_AFTER_SECS
{
  const LEAST = .15, DELETED = 7 * 24, MOST = 2;
  const age = $("age"), start = $("start"), sheet = scene("fade", () => [...document.querySelectorAll("#kinds i:not(.none)")], () => ({ look: [.6, 1, 6, .8], areas: [] }));
  const rows = [...$("kinds").children].map(li => ({ li, half: +li.dataset.half, number: li.querySelector("strong"), words: li.querySelector("p"), tube: li.querySelector(".tube") }));
  const time = h => [h >= 24 && count(Math.floor(h / 24), "day"), (h % 24 || h < 24) && count(h % 24, "hour")].filter(Boolean).join(" ");
  for (const { tube } of rows) tube.style.setProperty("--line", LEAST / MOST);
  function update() {
    const h = +age.value, w = +start.value;
    for (const [input, out, text] of [[age, $("age-out"), time(h)], [start, $("start-out"), w.toFixed(2)]]) {
      out.textContent = text;
      input.setAttribute("aria-valuetext", text);
      input.style.setProperty("--at", `${(input.value - input.min) / (input.max - input.min) * 100}%`);
    }
    for (const { li, half, number, words, tube } of rows) {
      const now = w * 2 ** (-h / half), gone = h > DELETED, seen = now >= LEAST && !gone, until = Math.min(DELETED, Math.floor(half * Math.log2(w / LEAST)));
      number.textContent = gone ? "0" : now.toFixed(2);
      words.textContent = gone ? "Deleted" : seen ? `Visible for ${time(Math.max(1, until - h))} more` : "Hidden from agents";
      li.classList.toggle("gone", !seen);
      tube.firstElementChild.dataset.strong = gone ? 0 : Math.min(1, .2 + now / 1.5); // the light fades with the weight
      fill(tube, gone ? 0 : now / MOST);
    }
    sheet.measure(true);
    sheet.flash(.75); // light at the end of each tube, as strong as the warning still is
  }
  age.addEventListener("input", update);
  start.addEventListener("input", update);
  update();
}

// ---------------------------------------------------------------- lessons: WEIGHTS, PROMOTE_SCORE, PROMOTE_SESSIONS, CHALLENGE_MARGIN
{
  const SCORE = 1.5, SESSIONS = 2, MARGIN = 1, ROOM = 1.5; // the line stands at two thirds
  const form = $("trust"), lesson = $("lesson"), score_ = $("score"), sheet = scene("trust", () => (score_.firstElementChild.matches(".none") ? [] : [score_.firstElementChild]), () => ({ look: [.7, 1.05, 6, .8], areas: [] }));
  const says = [["0", "Nothing"], ["0.35", "Helpful"], ["1", "Agrees"], ["1.5", "Proved it"]], rivals = [["0", "No"], ["1.5", "Score"], ["2", "Score"], ["3", "Score"]];
  let held = false, waiting = false;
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
    if (trusted) return `Backed by ${sessions} sessions, worth ${score.toFixed(2)}. ${need.toFixed(2)} is enough. Agents see it first, without a label.${rival ? " The older lesson loses its place." : ""}`;
    if (sessions < SESSIONS) return `Backed by ${sessions} of the ${SESSIONS} sessions it needs, worth ${worth}. The one that wrote it does not count.`;
    return `Backed by ${sessions} sessions, but worth only ${worth}.${rival ? ` It has to beat the older lesson by ${MARGIN.toFixed(2)}.` : " Agents see it marked as unverified."}`;
  }
  /** A lesson that has just become trusted changes when the drop of light reaches it. */
  function update(from = null) {
    const { trusted } = judge();
    if (from && trusted && !held && !waiting) {
      waiting = true;
      sheet.measure(true);
      sheet.drop(from, lesson, { wait: .04, there: () => { waiting = false; show(true); } });
    } else if (!waiting || !trusted) show();
  }
  function pour(at_once) {
    const { need, score } = judge();
    $("scale").style.setProperty("--line", 1 / ROOM);
    fill(score_, score / need / ROOM);
    sheet.measure(true, at_once ? score_.firstElementChild : null); // the drop, the words and the tube say it in the same moment
    sheet.flash(.9);
  }
  function show(at_once = false) {
    const now = judge();
    pour(at_once);
    $("need").textContent = `${now.need.toFixed(2)} needed`;
    $("worth").textContent = now.score.toFixed(2);
    $("verdict").textContent = now.trusted ? "Trusted" : "Unverified";
    $("why").textContent = explain(now);
    lesson.dataset.lit = now.trusted ? .8 : 0; // a trusted lesson has the light
    $("now").textContent = `${now.trusted ? "Trusted" : "Unverified"}: ${count(now.sessions, "session")}, ${now.score.toFixed(2)} of ${now.need.toFixed(2)}`;
    sheet.measure(true);
    held = now.trusted;
    Loop.wake(2.5);
  }
  form.addEventListener("change", e => update(e.target.closest("[data-glass]")));
  form.addEventListener("reset", () => setTimeout(show));
  form.addEventListener("submit", e => e.preventDefault());
  update();
}
