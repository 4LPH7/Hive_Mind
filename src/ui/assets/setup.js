"use strict";
// The first screen on a new PC: two folders, chosen from what is already there. Nothing is made or changed before the button.

const Setup = (() => {
  const wish = { vault: "", projects: "", shortcut: true, demo: false };
  const looks = {}; // what hive found in each folder
  let ready = null, waiting = 0;

  const about = {
    vault: p => (!p.there ? "New folder" : `${p.obsidian ? "Obsidian vault" : "Folder"}, ${p.count >= 5000 ? "more than 5,000 notes" : plural(p.count, "note")}`),
    projects: p => (!p.there ? "New folder" : p.count ? plural(p.count, "repository", "repositories") : "No repositories in it"),
  };
  function group(key, legend, places) {
    const own = el("input", { type: "text", id: `own-${key}`, "aria-label": `${legend}: full path`, "aria-describedby": `is-${key}`, placeholder: key === "vault" ? "D:\\Notes" : "D:\\Code", spellcheck: "false", autocomplete: "off", oninput: () => { choose(key, own.value.trim()); clearTimeout(waiting); waiting = setTimeout(() => look(key), 350); } });
    const browse = el("button", { class: "act quiet", type: "button", onclick: async () => {
      if (browse.getAttribute("aria-disabled")) return;
      browse.setAttribute("aria-disabled", "true");
      try {
        const { path } = await call("POST", "/api/pick", { title: legend, start: own.value.trim() });
        if (path) { own.value = path; choose(key, path); await look(key); }
      } catch (e) { tell(e); } finally { browse.removeAttribute("aria-disabled"); browse.focus(); }
    } }, "Browse…");
    const other = el("div", { class: "own", "data-quiet": true, hidden: true }, own, el("p", { class: "is", id: `is-${key}`, role: "status" }), browse);
    const option = (value, title, sub) => el("label", { "data-quiet": true }, el("input", { type: "radio", name: key, value, onchange: () => {
      other.hidden = value !== "";
      choose(key, value || own.value.trim());
      if (!value) { own.focus(); other.scrollIntoView({ block: "nearest" }); }
    } }), el("span", { class: "word" }, breaks(title)), sub && el("span", { class: "is" }, sub));
    for (const p of places) looks[p.path] = { place: p };
    return el("fieldset", { class: "choose", "data-key": key }, el("legend", { "data-quiet": true }, legend), places.slice(0, 3).map(p => option(p.path, p.path, about[key](p))), option("", "Another folder"), other);
  }
  function choose(key, path) {
    wish[key] = path;
    plan();
    hold();
  }
  async function look(key) {
    const path = wish[key];
    if (!path) return;
    const found = await call("POST", "/api/look", { vault: wish.vault, projects: wish.projects }).catch(() => null);
    if (!found || wish[key] !== path) return;
    const { problem, place } = looks[path] = found[key];
    byId(`is-${key}`).textContent = problem ?? about[key](place);
    byId(`is-${key}`).classList.toggle("no", Boolean(problem));
    byId(`own-${key}`).setAttribute("aria-invalid", Boolean(problem));
    plan();
  }
  /** In words, what the button does. */
  function plan() {
    const [v, p] = [looks[wish.vault], looks[wish.projects]], bad = !wish.vault || !wish.projects || v?.problem || p?.problem;
    byId("will").replaceChildren(...[
      wish.vault && (v?.place.there ? ["Keep the memory in ", breaks(wish.vault), ". The notes in there stay as they are."] : ["Make ", breaks(wish.vault), " and keep the memory there."]),
      wish.projects && (p?.place.there === false ? ["Make ", breaks(wish.projects), " for your code."] : ["Look for your code in ", breaks(wish.projects), "."]),
      "Copy itself into your user folder. That needs no administrator rights.",
    ].filter(Boolean).map(text => el("li", {}, text)));
    ready.toggleAttribute("disabled", Boolean(bad));
    Creature.measure();
  }
  /** The row that is chosen in each group. */
  const held = () => ["vault", "projects"].map(key => [key, document.querySelector(`[data-key="${key}"] label:has(:checked)`)]).filter(([, row]) => row);
  const hold = () => Creature.pose(byId("plan"), held());
  const tell = e => { byId("why").textContent = e.message; };
  /** While hive works nothing can be chosen any more. */
  function busy(on) {
    for (const part of byId("s-setup").querySelectorAll("fieldset,.tick input")) part.disabled = on;
    on ? ready.setAttribute("aria-disabled", "true") : ready.removeAttribute("aria-disabled");
    Creature.busy(on ? held().map(([, row]) => row) : []);
  }
  async function start() {
    if (ready.getAttribute("aria-disabled")) return;
    busy(true);
    ready.textContent = "Setting up…";
    byId("why").textContent = "";
    try {
      // hive goes on in the installed program, and that page says that it is new
      location.replace((await call("POST", "/api/setup", wish)).next + FRESH);
    } catch (e) {
      busy(false);
      if (!e.status || e.status === 401) { failed(e); return; }
      ready.textContent = "Try again";
      tell(e);
    }
  }
  function show(found) {
    const tick = (key, text) => el("label", { class: "tick" }, el("input", { type: "checkbox", checked: wish[key], onchange: e => { wish[key] = e.target.checked; } }), el("span", {}, text));
    ready = el("button", { class: "act", type: "button", onclick: start }, "Set up Hive Mind");
    byId("s-setup").replaceChildren(el("h1", {}, "Where should the memory live?"),
      el("p", { class: "intro", "data-quiet": true }, "Your coding agents will share one memory: Markdown notes in a folder on this PC."),
      el("div", {}, group("vault", "Folder for notes", found.vaults), group("projects", "Folder your code is in", found.projects)),
      el("div", { class: "carry", id: "plan", "data-quiet": true }, el("h2", {}, "Hive will"), el("ul", { id: "will" }),
        el("div", {}, tick("shortcut", "Add Hive Mind to the Start menu"), tick("demo", "Add a demo note")), ready, el("p", { id: "why", class: "wrong", role: "alert" })));
    for (const [key, places] of [["vault", found.vaults], ["projects", found.projects]]) {
      wish[key] = places[0].path;
      document.querySelector(`[data-key="${key}"] input`).checked = true;
    }
    plan();
    hold();
  }
  return { show };
})();
