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
    const own = el("input", { type: "text", id: `own-${key}`, "aria-label": `${legend}: full path`, placeholder: key === "vault" ? "D:\\Notes" : "D:\\Code", spellcheck: "false", autocomplete: "off", oninput: () => { choose(key, own.value.trim()); clearTimeout(waiting); waiting = setTimeout(() => look(key), 350); } });
    const browse = el("button", { class: "act quiet", type: "button", onclick: async () => {
      if (browse.getAttribute("aria-disabled")) return;
      browse.setAttribute("aria-disabled", "true");
      try {
        const { path } = await call("POST", "/api/pick", { title: legend, start: own.value.trim() });
        if (path) { own.value = path; choose(key, path); await look(key); }
      } catch (e) { tell(e); } finally { browse.removeAttribute("aria-disabled"); browse.focus(); }
    } }, "Browse…");
    const other = el("div", { class: "own", hidden: true }, own, browse, el("p", { class: "is", id: `is-${key}`, role: "status" }));
    const option = (value, title, sub) => el("label", {}, el("input", { type: "radio", name: key, value, onchange: () => {
      other.hidden = value !== "";
      choose(key, value || own.value.trim());
      if (!value) own.focus();
    } }), el("span", { class: "pick", "data-quiet": "4" }, breaks(title)), sub && el("span", { class: "is", "data-quiet": "2" }, sub));
    for (const p of places) looks[p.path] = { place: p };
    return el("fieldset", { class: "choose", "data-key": key }, el("legend", { "data-quiet": "2" }, legend), places.slice(0, 3).map(p => option(p.path, p.path, about[key](p))), option("", "Another folder"), other);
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
    looks[path] = found[key];
    byId(`is-${key}`).textContent = found[key].problem ?? about[key](found[key].place);
    byId(`is-${key}`).classList.toggle("wrong", Boolean(found[key].problem));
    plan();
  }
  /** In words, what the button does. */
  function plan() {
    const [v, p] = [looks[wish.vault], looks[wish.projects]], bad = !wish.vault || !wish.projects || v?.problem || p?.problem;
    byId("will").replaceChildren(...[
      wish.vault && (v?.place.there ? ["Keep the memory in ", breaks(wish.vault), ". The notes in there stay as they are."] : ["Make ", breaks(wish.vault), " and keep the memory there."]),
      wish.projects && (p?.place.there === false ? ["Make ", breaks(wish.projects), " for your code."] : ["Look for your code in ", breaks(wish.projects), "."]),
      "Copy itself into your user folder. That needs no administrator rights.",
      wish.shortcut && "Add Hive Mind to the Start menu.",
      wish.demo && "Add a demo note to try it with.",
    ].filter(Boolean).map(text => el("li", {}, text)));
    ready.toggleAttribute("disabled", Boolean(bad));
    Creature.measure();
  }
  function hold() {
    const words = ["vault", "projects"].map(key => [key, document.querySelector(`[data-key="${key}"] input:checked + .pick`)]);
    Creature.pose(byId("plan"), words.filter(([, word]) => word));
  }
  const tell = e => { byId("why").textContent = e.message; };
  async function start() {
    if (ready.getAttribute("aria-disabled")) return;
    ready.setAttribute("aria-disabled", "true");
    ready.textContent = "Setting up…";
    byId("why").textContent = "";
    Creature.busy(true);
    try {
      // hive goes on in the installed program
      location.replace((await call("POST", "/api/setup", wish)).next);
    } catch (e) {
      if (!e.status || e.status === 401) { failed(e); return; }
      ready.removeAttribute("aria-disabled");
      ready.textContent = "Try again";
      tell(e);
    }
    Creature.busy(false);
  }
  function show(found) {
    const tick = (key, text) => el("label", { class: "tick" }, el("input", { type: "checkbox", checked: wish[key], onchange: e => { wish[key] = e.target.checked; plan(); } }), el("span", { "data-quiet": "0" }, text));
    ready = el("button", { class: "act", type: "button", onclick: start }, "Set up Hive Mind");
    byId("s-setup").replaceChildren(el("h1", {}, "Where should the memory live?"),
      el("div", {}, group("vault", "Folder for notes", found.vaults), group("projects", "Folder your code is in", found.projects), tick("shortcut", "Add Hive Mind to the Start menu"), tick("demo", "Add a demo note")),
      el("div", { class: "carry", id: "plan", "data-quiet": "0" }, el("h2", {}, "Hive will"), el("ul", { id: "will" }), ready, el("p", { id: "why", role: "alert" })));
    for (const [key, places] of [["vault", found.vaults], ["projects", found.projects]]) {
      wish[key] = places[0].path;
      document.querySelector(`[data-key="${key}"] input`).checked = true;
    }
    plan();
    hold();
  }
  return { show };
})();
