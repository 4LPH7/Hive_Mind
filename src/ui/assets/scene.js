"use strict";
// The light and the glass of the window. The light is the memory: every pane that has it (an agent that is connected, a
// folder that is chosen) shows the same light, the others are clear. Drawn by glass.js; without WebGL2 the words and rings
// of the page say the same.

const Scene = (() => {
  const canvas = document.getElementById("stage");
  const bulk = document.getElementById("everyone"); // its words change with the state
  let deep = false, working = [], turn = 0; // deep: the pane at the right is a tall one
  const sheet = new Sheet(canvas, {
    root: document.body, shown: true, bright: 0,
    rim: () => document.querySelector("section:not([hidden]) [data-glass=panel]"), // where the beam meets glass
    light: (W, all, H = Math.min(all, innerHeight)) => ({
      view: [W / 2, H / 2, W, H], // the page can be longer than the window; the light belongs to its upper part and scrolls with it
      look: [.6, W > 860 ? 1 : .8, 6, .78],
      areas: [W > 860 ? [W * .92, H * (deep ? .3 : .15), W * .32, H * (deep ? .44 : .27)] : [W * .98, H * .05, W * .36, H * .18]], // the same on every screen: it falls into the pane at the right
    }),
  });
  /** The edge of a row that hive works on glows and fades, slowly. Its light comes only when it is connected. */
  function breathe() {
    if (!working.length) return;
    turn++;
    for (const el of working) { const pane = sheet.pane(el); if (pane) pane.shine_.goal = turn % 2 ? 4 : .8; }
    Loop.wake(1);
    setTimeout(breathe, 480);
  }
  const still = () => document.documentElement.classList.contains("calm");
  sheet.bright.goal = 1; // the light arrives when the window opens
  addEventListener("resize", () => sheet.measure());

  return {
    /** `changed`: a button whose words are new; it is there at once, everything else glides. */
    measure: (changed = null) => { sheet.measure(true, changed ?? bulk); Loop.wake(1); },
    /** `at`: the open panel, or null. `held`: the rows that have the light. `strike`: the one that gets it just now, after
     * `wait` seconds. */
    pose(at, held = [], { strike = null, wait } = {}) {
      deep = Boolean(at);
      for (const el of document.querySelectorAll("[data-glass=row]")) el.dataset.lit = held.includes(el) ? 1 : 0;
      sheet.measure(true, bulk);
      if (strike) sheet.drop(at, strike, { wait });
      Loop.wake();
    },
    busy(rows = []) {
      const was = working.length;
      working = still() ? [] : rows;
      if (rows.length && !was) breathe();
      if (!rows.length) sheet.measure(true);
    },
    calm(on) {
      document.documentElement.classList.toggle("calm", on || calm.matches);
      if (still()) { working = []; sheet.still(); } else Loop.wake();
    },
  };
})();
