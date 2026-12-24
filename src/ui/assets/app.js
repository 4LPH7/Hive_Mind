"use strict";
// The screens. Everything that comes from the vault or from an agent is set as text, never as markup.

const byId = id => document.getElementById(id);
const KEY = "hive-token";
const store = {
  get token() { try { return sessionStorage.getItem(KEY); } catch { return null; } },
  set token(t) { try { sessionStorage.setItem(KEY, t); } catch { /* this window works until it is reloaded */ } this.now = t; },
};

/** An element: `el("p", {class: "x"}, "text", child)`. */
function el(tag, attributes = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attributes)) {
    if (k.startsWith("on")) node.addEventListener(k.slice(2), v);
    else if (v !== false && v != null) node.setAttribute(k, v === true ? "" : v);
  }
  node.append(...children.flat(3).filter(c => c != null && c !== false));
  return node;
}

// ---------------------------------------------------------------- talking to hive
/** What a request carries goes into a header: hive reads no bodies. */
async function call(method, path, data = null, headers = {}) {
  if (data) headers["X-Hive-Data"] = encodeURIComponent(JSON.stringify(data));
  const res = await fetch(path, { method, headers: { Authorization: "Bearer " + (store.now || store.token || ""), ...headers } });
  const body = await res.json().catch(() => ({}));
  if (!res.ok) throw Object.assign(new Error(body.error || "Hive did not answer."), { status: res.status });
  return body;
}
async function signIn() {
  const code = location.hash.slice(1);
  if (!/^[0-9a-f]{64}$/.test(code)) return;
  history.replaceState(null, "", "/");
  try {
    store.token = (await call("POST", "/api/session", null, { "X-Hive-Code": code })).token;
  } catch (e) {
    if (!store.token) throw e;
  }
}
/** One request that stays open. Hive ends when it is gone, and this page says so when hive ends. */
async function stay() {
  try {
    const res = await fetch("/api/stay", { headers: { Authorization: "Bearer " + (store.now || store.token || "") } });
    if (res.ok) await res.body.getReader().read();
  } catch { /* gone */ }
  if (!byId("gate").hidden || document.hidden) return;
  gate("Hive is not running", "Open Hive Mind again from the Start menu, or run ", el("code", {}, "hive ui"), ".");
}
const SCREENS = ["setup", "agents", "projects", "folders"];
function gate(title, ...text) {
  for (const s of SCREENS) byId("s-" + s).hidden = true;
  byId("nav").hidden = true;
  byId("gate").hidden = false;
  byId("gate-title").textContent = title;
  byId("gate-text").replaceChildren(...text);
  Creature.pose(null);
}

// ---------------------------------------------------------------- words
const NUMBERS = ["No", "One", "Two", "Three", "Four"];
const plural = (n, one, many = one + "s") => `${n.toLocaleString("en")} ${n === 1 ? one : many}`;
/** Whole days since a date such as 2026-12-23 or a ledger time, by this PC's calendar. */
function days(text) {
  const m = /^(\d{4})-(\d\d)-(\d\d)/.exec(text || "");
  if (!m) return null;
  const now = new Date();
  return Math.round((Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()) - Date.UTC(+m[1], m[2] - 1, +m[3])) / 864e5);
}
/** A path that wraps after a backslash, not in the middle of a name. */
const breaks = path => path.split(/(?<=[\\/])/).flatMap((part, i) => (i ? [el("wbr"), part] : [part]));
/** JSON on several lines, short lists on one; anything else as it is. */
const pretty = text => { try { return JSON.stringify(JSON.parse(text), null, 2).replace(/\[\s+([^[\]{}]*?)\s+\]/g, (_, list) => `[${list.replace(/\s+/g, " ")}]`); } catch { return text; } };
const ago = d => (d <= 0 ? "today" : d === 1 ? "yesterday" : `${d} days ago`);
const HOLDS = ["connected", "launcher"];
/** For each state of an agent's entry: the word in the list, then title, text and button beside it. */
const LINKS = {
  connected: ["Connected", a => [`${a.name} is connected`, "It starts Hive by itself and can read your notes."]],
  launcher: ["Connected through Python", a => [`${a.name} uses the older launcher`, "It works, but it needs Python. The program alone is enough.", "Switch to the program"]],
  broken: ["Cannot find Hive", a => [`${a.name} cannot find Hive`, "Its settings name a program that is not there any more.", "Repair"]],
  other: ["Starts something else", a => [`${a.name} starts another program as hive`, `Look at the entry named hive in ~/${a.file} before you replace it.`, "Replace it"]],
  off: ["Not connected", a => [`${a.name} does not have this memory yet`, null, `Connect ${a.name}`]],
  unreadable: ["Settings cannot be read", a => [`The settings of ${a.name} cannot be read`, `Repair ~/${a.file} first. Hive does not touch a file it cannot read.`]],
};
const HOW = {
  file: a => `Hive adds this entry to ~/${a.file}. Everything else in that file stays, and a copy of it is kept.`,
  command: a => `Hive runs the command of ${a.name} for this. Your other settings stay.`,
  copy: a => `Hive cannot do this by itself here. Copy the entry into ~/${a.file}, next to what is there.`,
};

// ---------------------------------------------------------------- agents
let data = null, chosen = null, all = false, note = "", wrong = false, screen = "agents"; // note: what the last click did, and whether it failed
const FEW = 8;

function copyRow(text) {
  const said = el("span", { role: "status" });
  const copy = () => navigator.clipboard.writeText(text()).then(() => { said.textContent = "Copied"; }, () => { said.textContent = "Select the text and copy it"; });
  return el("div", { class: "row" }, el("button", { class: "act quiet", type: "button", onclick: copy }, "Copy entry"), said);
}
function agentList() {
  const list = [...data.agents, { id: "", name: "Another agent", word: "VS Code, Zed, Kiro and more" }];
  if (!list.some(a => a.id === chosen)) chosen = (data.agents.find(a => !HOLDS.includes(a.link)) ?? list[0]).id;
  const box = byId("hosts"), old = [...box.querySelectorAll("label")];
  if (old.length !== list.length || old.some((l, i) => l.dataset.id !== list[i].id)) {
    box.replaceChildren(box.querySelector("legend"), ...list.map(a => el("label", { "data-id": a.id },
      el("input", { type: "radio", name: "agent", value: a.id }), el("span", { class: "word", "data-quiet": "2" }, a.name), el("span", { class: "is", "data-quiet": "2" }))));
  }
  for (const [i, label] of [...box.querySelectorAll("label")].entries()) {
    const a = list[i], d = days(a.seen);
    label.classList.toggle("bad", ["broken", "other", "unreadable"].includes(a.link));
    label.querySelector("input").checked = a.id === chosen;
    label.querySelector(".is").textContent = a.link ? a.word + (HOLDS.includes(a.link) && d != null ? `, last seen ${ago(d)}` : "") : a.word;
  }
  const held = data.agents.filter(a => HOLDS.includes(a.link)).length, n = data.agents.length;
  byId("lead").textContent = !n ? "No known agent on this PC"
    : held === n ? (n === 1 ? "Your agent has this memory" : `All ${NUMBERS[n].toLowerCase()} agents share this memory`)
    : held ? `${NUMBERS[held]} of ${NUMBERS[n].toLowerCase()} agents ${held === 1 ? "has" : "have"} this memory`
    : "No agent has this memory yet";
  byId("everyone").hidden = free().length < 2;
  byId("everyone").textContent = everyoneSays();
  byId("newer").hidden = data.folders.installed;
}
/** Agents that one click can connect. */
const everyoneSays = () => (free().length === 2 ? "Connect both" : `Connect all ${free().length}`);
const free = () => data.agents.filter(a => a.link === "off" && a.how !== "copy");
function detail() {
  const box = byId("detail"), a = data.agents.find(x => x.id === chosen);
  if (!a) {
    const pick = el("select", { "aria-label": "Agent", onchange: () => show() }, data.others.map(o => el("option", { value: o.id }, o.name)));
    const where = el("p"), entry = el("pre", { tabindex: "0", role: "group", "aria-label": "Entry for this agent" });
    const show = () => { const o = data.others.find(x => x.id === pick.value); where.textContent = `The entry goes into: ${o.place}`; entry.textContent = pretty(o.settings); Creature.measure(); };
    box.replaceChildren(el("h2", {}, "Any agent that speaks MCP can join"), pick, where, entry, copyRow(() => entry.textContent));
    show();
    return;
  }
  const [title, text, action] = LINKS[a.link][1](a), act = (kind, label, quiet) => el("button", { class: "act" + (quiet ? " quiet" : ""), type: "button", "data-do": kind }, label);
  const parts = [el("h2", {}, title), text && el("p", {}, text)];
  if (action && a.link !== "off") parts.push(el("p", { class: "dim" }, HOW[a.how](a)));
  if (action && a.link === "off") parts.push(el("p", {}, HOW[a.how](a)));
  if (action || a.link === "unreadable") parts.push(el("pre", { tabindex: "0", role: "group", "aria-label": "What Hive adds" }, a.how === "command" ? a.command : pretty(a.settings)));
  if (a.link === "connected" && !a.seen && !note) parts.push(el("p", {}, `Not used yet. Restart ${a.name} and ask it to call `, el("code", {}, "hive_status"), "."));
  parts.push(note && el("p", wrong ? { class: "wrong", role: "alert" } : {}, note));
  if (action && a.how !== "copy") parts.push(el("div", { class: "row" }, act("connect", action), a.undo && act("undo", "Undo", true)));
  else if (action || a.link === "unreadable") parts.push(copyRow(() => pretty(a.settings)));
  else if (a.how !== "copy") parts.push(el("div", { class: "row" }, a.undo ? act("undo", "Undo", true) : act("disconnect", "Disconnect", true)));
  box.replaceChildren(...parts.filter(Boolean));
}
/** Every arm is an agent that has this memory. */
function hold(strike = null) {
  const word = id => document.querySelector(`#hosts label[data-id="${id}"] .word`);
  Creature.pose(byId("detail"), data.agents.filter(a => HOLDS.includes(a.link)).map(a => [a.id, word(a.id)]), { strike });
}
async function act(button) {
  const kind = button.dataset.do, a = data.agents.find(x => x.id === chosen), before = a.link;
  if (button.getAttribute("aria-disabled")) return;
  button.setAttribute("aria-disabled", "true");
  button.textContent = kind === "connect" ? "Connecting…" : kind === "undo" ? "Undoing…" : "Disconnecting…";
  Creature.busy(true);
  try {
    take(await call("POST", "/api/" + kind, { agent: a.id }));
    const now = data.agents.find(x => x.id === a.id)?.link;
    note = now === "connected" ? `Restart ${a.name}, then ask it to call hive_status.` : "";
    wrong = false;
    agentList();
    detail();
    hold(now === "connected" && before !== "connected" ? a.id : null);
    byId("detail").querySelector("button")?.focus({ focusVisible: false });
  } catch (e) {
    if (!e.status || e.status === 401) { failed(e); return; }
    note = `${e.message} Nothing was changed.`;
    wrong = true;
    detail();
    hold();
  } finally { Creature.busy(false); }
}

/** One after the other, so that each file is changed alone and each arm can be seen. */
async function everyone() {
  const all_ = byId("everyone");
  if (all_.getAttribute("aria-disabled")) return;
  all_.setAttribute("aria-disabled", "true");
  Creature.busy(true);
  note = "";
  const missed = [];
  try {
    for (const a of free()) {
      all_.textContent = `Connecting ${a.name}…`;
      chosen = a.id;
      try { take(await call("POST", "/api/connect", { agent: a.id })); } catch (e) {
        if (!e.status || e.status === 401) { failed(e); return; }
        missed.push(`${a.name}: ${e.message}`);
      }
      note = missed.length ? missed.join(" ") : "Restart your agents, then ask one of them to call hive_status.";
      wrong = missed.length > 0;
      agentList();
      detail();
      hold(data.agents.find(x => x.id === a.id)?.link === "connected" ? a.id : null);
      await new Promise(done => setTimeout(done, calm.matches ? 0 : 520));
    }
  } finally {
    all_.removeAttribute("aria-disabled");
    Creature.busy(false);
    if (byId("gate").hidden) { agentList(); byId("detail").scrollIntoView({ block: "nearest" }); }
  }
}
async function install(button) {
  if (button.getAttribute("aria-disabled")) return;
  button.setAttribute("aria-disabled", "true");
  button.textContent = "Installing…";
  Creature.busy(true);
  try { location.replace((await call("POST", "/api/setup", {})).next); } catch (e) {
    Creature.busy(false);
    button.removeAttribute("aria-disabled");
    button.textContent = "Try again";
    byId("newer-why").textContent = e.message;
  }
}

// ---------------------------------------------------------------- projects and folders
function projects() {
  const h = data.health, stale = data.projects.filter(p => p.graph === "stale").length;
  const rows = [
    ["Notes", h.unreadable.length ? `${plural(h.unreadable.length, "note")} cannot be read` : plural(h.notes, "note")],
    ["Search", h.index_error ? "Not up to date" : "Up to date"],
    ["Code graphs", stale ? `${stale} out of date` : "Up to date"],
    ["Inbox", h.waiting ? `${plural(h.waiting, "note")} to file` : "Nothing waiting"],
  ];
  byId("health").replaceChildren(...rows.map(([name, text]) => el("div", {}, el("dt", {}, name), el("dd", {}, text))));
  byId("trouble").textContent = h.index_error || (h.unreadable.length ? "Not UTF-8 text, so agents cannot find them: " + h.unreadable.join(", ") : "");
  const graphs = { current: "Up to date", stale: "Out of date", missing: "None", unknown: "Unknown" }, list = data.projects;
  const link = p => "obsidian://open?path=" + encodeURIComponent(`${data.vault}/${p.note}`.replaceAll("\\", "/"));
  byId("rows").replaceChildren(...(all ? list : list.slice(0, FEW)).map(p => {
    const d = days(p.updated), age = d == null ? "No date" : d <= 0 ? "Written today" : `${plural(d, "day")} old`;
    return el("tr", {}, el("td", {}, p.slug), el("td", {}, age + (p.newer ? `, ${plural(p.newer, "newer note")}` : "")), el("td", {}, `${graphs[p.graph] ?? "No repository"}`),
      el("td", {}, el("a", { href: link(p), "aria-label": `Open note of ${p.slug} in Obsidian` }, "Open note")));
  }));
  if (!list.length) byId("rows").replaceChildren(el("tr", {}, el("td", { colspan: 4 }, "No project has a memory yet. An agent writes one at the end of its first session.")));
  byId("more").hidden = all || list.length <= FEW;
  byId("more").textContent = `Show all ${list.length}`;
}
function folders() {
  const f = data.folders, local = p => (/^[a-z]:/i.test(p) ? p.replaceAll("/", "\\") : p); // as Windows writes it
  const rows = [["Notes", local(data.vault)], ["Code", local(f.projects)], ["Program", local(f.program)], ["Settings", local(f.config) || "None. Hive uses its defaults."], ["Version", data.version]];
  byId("paths").replaceChildren(...rows.map(([name, text]) => el("div", {}, el("dt", {}, name), el("dd", {}, breaks(text)))));
}

// ---------------------------------------------------------------- moving between screens
function go(name, strike = null) {
  screen = name;
  history.replaceState(null, "", "#" + name); // a reload comes back to it
  for (const s of SCREENS) byId("s-" + s).hidden = s !== name;
  for (const b of byId("nav").children) b.dataset.go === name ? b.setAttribute("aria-current", "page") : b.removeAttribute("aria-current");
  scrollTo(0, 0);
  if (name === "agents") hold(strike); else Creature.pose(null);
}
function take(home) {
  data = home;
  data.agents = data.agents.filter(a => a.link !== "absent").map(a => ({ ...a, word: LINKS[a.link][0] }));
}
async function load() {
  take(await call("GET", "/api/home"));
  byId("gate").hidden = true;
  if (data.broken) {
    byId("nav").hidden = true;
    if (!data.setup) { gate("Hive cannot open your notes", data.broken.replace(/^hive: /, "")); return false; }
    go("setup");
    Setup.show(data.setup, data.broken);
    return false;
  }
  byId("nav").hidden = false;
  agentList();
  detail();
  projects();
  folders();
  return true;
}
function failed(e) {
  if (e.status === 401) gate("This window is not signed in any more", "Open Hive Mind again from the Start menu, or run ", el("code", {}, "hive ui"), ".");
  else if (e.status) gate("Something went wrong", e.message);
  else gate("Hive is not running", "Open Hive Mind again from the Start menu, or run ", el("code", {}, "hive ui"), ".");
}

document.addEventListener("click", e => {
  const button = e.target.closest("button");
  if (button?.dataset.go) go(button.dataset.go);
  if (button?.dataset.do) act(button);
});
byId("hosts").addEventListener("change", e => { chosen = e.target.value; note = ""; wrong = false; detail(); hold(); });
byId("everyone").addEventListener("click", everyone);
byId("install").addEventListener("click", e => install(e.target));
byId("more").addEventListener("click", () => { all = true; projects(); byId("rows").querySelectorAll("a")[FEW]?.focus(); });
byId("quit").addEventListener("click", async () => {
  await call("POST", "/api/quit").catch(() => {});
  gate("Hive is closed", "Your agents keep their memory. You can close this window.");
  close();
});
byId("fx").addEventListener("change", () => { try { localStorage.setItem("hive-calm", byId("fx").checked ? "" : "1"); } catch { /* not remembered */ } Creature.calm(!byId("fx").checked); });
// back from Obsidian or an editor: show what is true now, on the same screen
document.addEventListener("visibilitychange", async () => {
  if (document.hidden || !data || data.broken || !byId("gate").hidden || document.querySelector("[aria-disabled=true]")) return;
  try { if (await load()) go(screen); } catch (e) { failed(e); }
});

(async () => {
  const wanted = location.hash.slice(1);
  let still = calm.matches;
  try { still ||= localStorage.getItem("hive-calm") === "1"; } catch { /* default */ }
  byId("fx").checked = !still;
  Creature.calm(still);
  await document.fonts.ready;
  Creature.pose(null);
  try {
    await signIn();
    stay();
    if (await load()) go(["projects", "folders"].includes(wanted) ? wanted : "agents", data.agents.find(a => HOLDS.includes(a.link))?.id);
  } catch (e) { failed(e); }
})();
