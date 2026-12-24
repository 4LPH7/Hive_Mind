"use strict";
// The website: which light falls into which section, and what happens to the glass when something is chosen. The words work
// without this file, and without WebGL2 the panes get a plain border.

const wide = () => innerWidth > 860;
/** How far the page has moved past a section: 0 when its top reaches the top of the window, 1 when its end does. */
const past = el => { const r = el.getBoundingClientRect(); return between(0, -r.top / Math.max(1, r.height - (el.classList.contains("pinned") ? innerHeight : 0)), 1); };
const folder = document.querySelector(".folder"), top_ = document.getElementById("top");
/** The beam of the first screen again, but it always meets the upper edge of the sheet; its foot slides along while the files open. */
const onSheet = (W, H) => {
  const sheet = document.getElementById("sheets");
  if (!wide()) return { look: [.62, 1.05, 6, 0], areas: [] };
  const p = folder.classList.contains("pinned") ? past(folder) : .4, w = 1333, h = 780, x = sheet.offsetLeft + sheet.offsetWidth * (.2 + p * .5) - w * .125, y = sheet.offsetTop + h * .06;
  return { look: [.62, 1.05, 6, .95], view: [x, y, w, h], areas: [[x + w * .24, y - h * .14, w * .32, h * .56]] };
};
const scenes = Object.fromEntries([...document.querySelectorAll("canvas[data-scene]")].map(canvas => [canvas.dataset.scene, new Sheet(canvas, {
  shown: canvas.dataset.scene === "hero",
  arrive: true,
  rim: () => document.querySelector({ hero: ".pick", folder: "#sheets", install: "#builder" }[canvas.dataset.scene] ?? "none"),
  bright: ["hero", "install"].includes(canvas.dataset.scene) ? 0 : 1, // the light arrives: on the first screen at once, below when the command is copied
  // the beam turns while the page moves, and its flare slides along the edge of the glass
  light: (W, H) => ({
    hero: { look: [.62 + past(top_) * .7, 1.05, 6, .95], areas: wide() ? [[W * .8, H * .46, W * (W > 1100 ? .36 : .25), H * (W > 1100 ? .6 : .36)]] : [[W * .87, H * .4, W * .33, H * .33]] },
    folder: onSheet(W, H),
    end: { look: [1, 1, 6, 0], areas: [] },
    doubt: { look: [1.1, 1.3, 6, .6], areas: [] },
    install: { look: [.5, .9, 6, wide() ? .8 : .55], areas: [[W * .98, H * (wide() ? .3 : .72), W * .3, H * (wide() ? .42 : .2)]] },
  })[canvas.dataset.scene],
})]));
scenes.hero.bright.goal = 1;
addEventListener("resize", () => { for (const s of Object.values(scenes)) s.measure(); });
document.fonts.ready.then(() => { for (const s of Object.values(scenes)) s.measure(); });

// ---------------------------------------------------------------- links in the bar: the section lies in the middle of what the bar leaves free
const settle = () => {
  const free = innerHeight - parseFloat(getComputedStyle(document.documentElement).scrollPaddingTop);
  for (const section of document.querySelectorAll("main > section[id]")) {
    const s = getComputedStyle(section), words = section.clientHeight - parseFloat(s.paddingTop) - parseFloat(s.paddingBottom);
    section.style.setProperty("--mid", `${Math.max(0, (free - words) / 2 - 18).toFixed(0)}px`); // a little higher looks centred
  }
};
settle();
addEventListener("resize", settle);
// ---------------------------------------------------------------- the folder stays while the page moves, and its files open one after the other
{
  const shelf = folder.querySelector(".shelf");
  let open = -1;
  const pin = () => {
    const may = innerWidth > 1100 && innerHeight >= 560 && !calm.matches;
    folder.classList.toggle("pinned", may);
    if (may && shelf.offsetHeight > innerHeight + 2) folder.classList.remove("pinned"); // measured as it would stand there
    scenes.folder.measure();
  };
  const turn = () => {
    if (!folder.classList.contains("pinned")) return;
    const at = Math.min(files.length - 1, Math.floor(past(folder) * files.length));
    if (at === open) return;
    open = at;
    show(files[at]);
    scenes.folder.measure(true);
    scenes.folder.flash(.7);
  };
  for (const [i, file] of files.entries()) file.addEventListener("click", () => {
    if (!folder.classList.contains("pinned")) return;
    open = i; // the page goes to the place of this file
    scrollTo({ top: folder.offsetTop + (i + .5) / files.length * (folder.offsetHeight - innerHeight), behavior: "instant" });
  });
  addEventListener("scroll", turn, { passive: true });
  addEventListener("resize", pin);
  calm.addEventListener("change", pin);
  let touched = false; // by then somebody may have moved the page already
  for (const kind of ["wheel", "touchstart", "keydown", "pointerdown"]) addEventListener(kind, () => { touched = true; }, { once: true, passive: true });
  document.fonts.ready.then(() => {
    pin();
    settle();
    if (location.hash.length > 1 && !touched) document.getElementById(location.hash.slice(1))?.scrollIntoView({ behavior: "instant" });
    if (past(folder) > 0) turn();
  });
}
// ---------------------------------------------------------------- choosing an agent: the lens glides there
{
  const hosts = document.getElementById("hosts"), who = document.getElementById("who");
  hosts.addEventListener("change", () => {
    who.textContent = hosts.querySelector(":checked").closest("label").textContent.trim();
    scenes.hero.measure(true);
    scenes.hero.flash(.8);
    Loop.wake();
  });
}
