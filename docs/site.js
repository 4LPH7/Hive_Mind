"use strict";
// The website: which light falls into which section, and what happens to the glass when something is chosen. The words work
// without this file, and without WebGL2 the panes get a plain border.

const wide = () => innerWidth > 860;
const scenes = Object.fromEntries([...document.querySelectorAll("canvas[data-scene]")].map(canvas => [canvas.dataset.scene, new Sheet(canvas, {
  shown: canvas.dataset.scene === "hero",
  light: (W, H) => ({
    hero: { look: [.62, 1.05, 6, .95], areas: wide() ? [[W * .8, H * .46, W * (W > 1100 ? .36 : .28), H * (W > 1100 ? .6 : .4)]] : [[W * .86, H * .74, W * .7, H * .24]] },
    folder: { look: [2.2, 1, 6, .8], areas: wide() ? [[W * .84, H * .42, W * .34, H * .44]] : [] },
    doubt: { look: [1.1, 1.3, 6, .6], areas: [] },
    install: { look: [.5, .9, 6, .8], areas: [[W * .98, H * (wide() ? .3 : .72), W * .3, H * (wide() ? .42 : .2)]] },
  })[canvas.dataset.scene],
})]));
addEventListener("resize", () => { for (const s of Object.values(scenes)) s.measure(); });
document.fonts.ready.then(() => { for (const s of Object.values(scenes)) s.measure(); });

// ---------------------------------------------------------------- choosing an agent: the lens glides there
{
  const hosts = document.getElementById("hosts"), who = document.getElementById("who"), warned = document.getElementById("warned");
  hosts.addEventListener("change", () => {
    const input = hosts.querySelector(":checked");
    who.textContent = input.closest("label").textContent.trim();
    warned.textContent = input.value === "claude" ? "Its next session" : who.textContent;
    scenes.hero.measure(true);
    Loop.wake();
  });
}
