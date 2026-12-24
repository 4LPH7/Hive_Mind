"use strict";
// The light and the glass of the window. The light is the memory: every pane that has it (an agent that is connected, a
// folder that is chosen) shows the same light, the others are clear. Drawn by glass.js; without WebGL2 the words and rings
// of the page say the same.

const Scene = (() => {
  const canvas = document.getElementById("stage");
  let panel = false, working = [], turn = 0;
  const sheet = new Sheet(canvas, {
    root: document.body, shown: true,
    light: (W, H) => ({
      look: [.6, W > 860 ? 1 : .8, 6, .78],
      areas: panel && W > 860 ? [[W * .92, H * .3, W * .34, H * .5], [W * .12, H * 1.06, W * .3, H * .24]] : [[W * .94, H * 1.02, W * .5, H * (W > 860 ? .34 : .2)]],
    }),
  });
  /** Rows that hive works on fill with light and lose it again, slowly. */
  function breathe() {
    if (!working.length) return;
    turn++;
    for (const el of working) { const pane = sheet.pane(el); if (pane) pane.lit_.goal = turn % 2 ? .55 : .08; }
    Loop.wake(1);
    setTimeout(breathe, 480);
  }
  const still = () => document.documentElement.classList.contains("calm");
  addEventListener("scroll", () => sheet.measure(), { passive: true });
  addEventListener("resize", () => sheet.measure());

  return {
    measure: () => { sheet.measure(true); Loop.wake(1); },
    /** `at`: the open panel, or null. `held`: the rows that have the light. `strike`: the one that gets it just now. */
    pose(at, held = [], { strike = null } = {}) {
      panel = Boolean(at);
      for (const el of document.querySelectorAll("[data-glass=row]")) el.dataset.lit = held.includes(el) ? 1 : 0;
      sheet.measure(true);
      if (strike) sheet.drop(at, strike);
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
