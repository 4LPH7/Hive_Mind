"use strict";
// The screens. Everything that comes from the vault or from an agent is set as text, never as markup.

const byId = id => document.getElementById(id);
const KEY = "hive-token", FRESH = ".new"; // FRESH: on the link that setup goes on with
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
/** Trade the code in the address for the token. True: this window comes straight from setup. */
async function signIn() {
  const [, code, fresh] = /^#([0-9a-f]{64})(\.new)?$/.exec(location.hash) ?? [];
  if (!code) return false;
  history.replaceState(null, "", "/");
  try {
    store.token = (await call("POST", "/api/session", null, { "X-Hive-Code": code })).token;
  } catch (e) {
    if (!store.token) throw e;
  }
  return Boolean(fresh);
}
/** One request that stays open. Hive ends when it is gone, and this page says so when hive ends. */
async function stay() {
  try {
    const res = await fetch("/api/stay", { headers: { Authorization: "Bearer " + (store.now || store.token || "") } });
    if (res.ok) await res.body.getReader().read();
  } catch { /* gone */ }
  if (byId("gate").hidden && !document.hidden) ended();
}
const SCREENS = ["setup", "agents", "projects", "folders"];
function gate(title, ...text) {
  for (const s of SCREENS) byId("s-" + s).hidden = true;
  byId("nav").hidden = true;
  byId("gate").hidden = false;
  byId("gate-title").textContent = title;
  byId("gate-text").replaceChildren(...text);
  Scene.busy();
  Scene.pose(null);
}
const again = () => ["Open Hive Mind again from the Start menu, or run ", el("code", {}, "hive ui"), "."];
const ended = () => gate("Hive is not running", ...again());
function failed(e) {
  if (e.status === 401) gate("This window is not signed in any more", ...again());
  else if (e.status) gate("Something went wrong", e.message);
  else ended();
}

// ---------------------------------------------------------------- words
const NUMBERS = ["", "One", "Two", "Three", "Four"];
const number = n => String(n).replace(/\B(?=(\d{3})+$)/g, ","); // toLocaleString takes 100 ms the first time on a slow PC
const plural = (n, one, many = one + "s") => `${number(n)} ${n === 1 ? one : many}`;
const names = list => (list.length < 2 ? list.join("") : `${list.slice(0, -1).join(", ")} and ${list.at(-1)}`);
/** Whole days since a date such as 2026-12-23 or a ledger time, by this PC's calendar. */
function days(text) {
  const m = /^(\d{4})-(\d\d)-(\d\d)/.exec(text || "");
  if (!m) return null;
  const now = new Date();
  return Math.round((Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()) - Date.UTC(+m[1], m[2] - 1, +m[3])) / 864e5);
}
const ago = d => (d <= 0 ? "today" : d === 1 ? "yesterday" : `${d} days ago`);
/** A path that wraps after a backslash, not in the middle of a name. */
const breaks = path => path.split(/(?<=[\\/])/).flatMap((part, i) => (i ? [el("wbr"), part] : [part]));
/** JSON on several lines, short lists on one; anything else as it is. */
const pretty = text => { try { return JSON.stringify(JSON.parse(text), null, 2).replace(/\[\s+([^[\]{}]*?)\s+\]/g, (_, list) => `[${list.replace(/\s+/g, " ")}]`); } catch { return text; } };

const HOLDS = ["connected", "launcher"], WRONG = ["broken", "other", "unreadable"];
/** For each state of an agent's entry: the words in the list, then title, text and button beside it. */
const LINKS = {
  connected: ["Connected", a => [`${a.name} is connected`, "It starts Hive by itself and reads your notes."]],
  launcher: ["Connected through Python", a => [`${a.name} starts Hive through Python`, "That works. It can also start hive.exe directly, without Python.", "Use hive.exe"]],
  broken: ["Its entry points to a missing program", a => [`${a.name} cannot find Hive`, "Its settings name a program that is not there any more.", "Repair"]],
  other: ["Its hive entry starts another program", a => [`${a.name} starts another program as hive`, `Look at the entry named hive in ~/${a.file} before you replace it.`, "Replace it"]],
  off: ["Not connected", a => [`${a.name} does not have this memory yet`, null, `Connect ${a.name}`]],
  unreadable: ["Its settings cannot be read", a => [`Hive cannot read the settings of ${a.name}`, `So it leaves ~/${a.file} alone. ${a.fault ? `The mistake is at ${a.fault}, or just before it.` : ""} Correct the file, then check again.`]],
};
const HOW = {
  file: a => `Hive ${a.link === "off" ? "adds this entry to" : "replaces its entry in"} ~/${a.file}. Everything else in the file stays, and Hive keeps a copy of it.`,
  command: a => `Hive ${a.link === "off" ? "" : "takes the old entry out and "}runs this ${a.name} command for you. Your other settings do not change.`,
  copy: a => `Hive cannot do this by itself here. Copy the entry into ~/${a.file}, next to what is there.`,
};
/** Clients that read their entry from a file with somebody else's name on it. */
const SHARED = { vscode: "VS Code reads it for Copilot, together with GitHub Copilot CLI.", copilot: "VS Code reads the same file." };

// ---------------------------------------------------------------- agents
let data = null, chosen = null, screen = "agents";
let note = "", wrong = false; // what the last click did, and whether it failed
let working = false; // one thing at a time
let running = false, batch = null; // several agents at once: at work, and after it { done, missed }
const agent = id => data.agents.find(a => a.id === id);
/** Agents that one click can connect. */
const free = () => data.agents.filter(a => a.link === "off" && a.how !== "copy");
const row = id => document.querySelector(`#hosts label[data-id="${id}"]`);

function headline() {
  const held = data.agents.filter(a => HOLDS.includes(a.link)).length, n = data.agents.length;
  if (!n) return "No known agent on this PC";
  const hurt = data.agents.filter(a => WRONG.includes(a.link)).length;
  if (!held && hurt) return `${NUMBERS[hurt]} ${hurt === 1 ? "agent needs" : "agents need"} a repair`;
  if (!held) return byId("fresh").hidden ? "No agent has this memory yet" : "Now connect your agents";
  if (held < n) return `${NUMBERS[held]} of ${NUMBERS[n].toLowerCase()} agents ${held === 1 ? "has" : "have"} this memory`;
  return n === 1 ? "Your agent has this memory" : n === 2 ? "Both agents share this memory" : `All ${NUMBERS[n].toLowerCase()} agents share this memory`;
}
function everyoneSays() {
  const open = free();
  if (open.length === 2) return `Connect ${names(open.map(a => a.name))}`;
  return open.length === data.agents.length ? `Connect all ${open.length}` : `Connect the other ${open.length}`;
}
function agentList() {
  const list = [...data.agents, { id: "", name: "Another agent", word: "VS Code, Zed, Kiro and more" }];
  if (!list.some(a => a.id === chosen)) chosen = (data.agents.find(a => !HOLDS.includes(a.link)) ?? list[0]).id;
  const box = byId("hosts"), old = [...box.querySelectorAll("label")];
  if (old.length !== list.length || old.some((l, i) => l.dataset.id !== list[i].id)) {
    box.replaceChildren(box.querySelector("legend"), ...list.map(a => el("label", { "data-id": a.id, "data-glass": "row" },
      el("input", { type: "radio", name: "agent", value: a.id }), el("span", { class: "word" }, a.name), el("span", { class: "is" }))));
  }
  for (const a of list) {
    const label = row(a.id), is = label.querySelector(".is"), d = days(a.seen);
    label.querySelector("input").checked = a.id === chosen && !batch; // what is said about several is about none of them
    is.textContent = a.word + (HOLDS.includes(a.link) && d != null ? `, last seen ${ago(d)}` : "");
    is.className = `is${HOLDS.includes(a.link) ? " yes" : WRONG.includes(a.link) ? " no" : ""}`;
  }
  byId("lead").textContent = headline();
  byId("newer").hidden = data.folders.installed;
  if (running) return;
  byId("everyone").hidden = free().length < 2 || !data.folders.ready;
  if (free().length > 1) byId("everyone").textContent = everyoneSays();
}

const act = (kind, label, quiet = false) => el("button", { class: "act", "data-glass": quiet ? "quiet" : "main", type: "button", "data-do": kind }, label);
const link = (kind, label) => el("button", { class: "link", type: "button", "data-do": kind }, label);
/** The text is selected with a sweep and the button says Copied, so it can be seen what was copied (after "Copy Button" of
 * Nexus UI, (c) Nexus UI Labs, MIT). */
function copyRow(text, { label = "Copy entry", main = false, before = [], after = [] } = {}) {
  const said = el("span", { class: "skip", role: "status" }), button = el("button", { class: "act", "data-glass": main ? "main" : "quiet", type: "button" }, label);
  button.onclick = async () => {
    const pre = byId("detail").querySelector("pre");
    const ok = await navigator.clipboard.writeText(text()).then(() => true, () => false);
    if (!ok) getSelection().selectAllChildren(pre);
    pre.classList.toggle("swept", ok);
    roll(button, ok ? "Copied" : "Press Ctrl+C", ok);
    said.textContent = ok ? "Copied" : "The text is selected. Press Ctrl and C to copy it.";
    setTimeout(() => { pre.classList.remove("swept"); if (button.isConnected) roll(button, label); }, 1900);
  };
  return el("div", { class: "row" }, before, button, after, said);
}
const CHECK = "M3.4 8.4 6.6 11.4 12.8 4.8";
/** The label of a button rolls to the next one; a check is drawn when something worked. */
function roll(button, text, done = false) {
  const span = el("span", { class: "roll" });
  if (done) {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg"), path = document.createElementNS(svg.namespaceURI, "path");
    svg.setAttribute("viewBox", "0 0 16 16");
    svg.setAttribute("aria-hidden", "true");
    path.setAttribute("d", CHECK);
    path.setAttribute("pathLength", "1");
    svg.append(path);
    span.append(svg);
  }
  span.append(text);
  button.replaceChildren(span);
  Scene.measure();
}
/** At work: the button cannot be pressed again, and light runs over it. */
function busy(button, text) {
  button.setAttribute("aria-disabled", "true");
  button.classList.add("busy");
  roll(button, text);
}
const title = text => el("h2", { tabindex: "-1" }, text);
/** Code in lines of its own: one that is too long goes on under itself, a little further in. */
function lines(text) {
  return text.split("\n").map(line => {
    const span = el("span", { class: "line" }, breaks(line)), deep = /^ */.exec(line)[0].length + 2;
    span.style.paddingLeft = `${deep}ch`;
    span.style.textIndent = `-${deep}ch`;
    return span;
  });
}
const entry = (text, label = "What Hive adds") => el("pre", { tabindex: "0", role: "group", "aria-label": label }, lines(text));
/** What to ask an agent that has just been connected: its answer shows that it works. */
const QUESTION = "Call hive_status. What does Hive Mind remember?";
const question = (whom, options) => [el("p", {}, whom), entry(QUESTION, "The question"), copyRow(() => QUESTION, { label: "Copy the question", ...options })];
const newly = new Set(); // connected while this window is open, and perhaps not restarted yet

/** The panel beside the list: any other client, several agents at once, or the one that is chosen. */
function detail() {
  const a = agent(chosen);
  byId("detail").replaceChildren(...(batch ? together(batch) : a ? one(a) : another()).flat().filter(Boolean));
}
function another() {
  const pick = el("select", { "aria-label": "Agent", onchange: () => { show(); Scene.measure(); } }, data.others.map(o => el("option", { value: o.id }, o.name)));
  const where = el("p"), text = entry("", "Entry for this agent");
  const settings = () => pretty(data.others.find(o => o.id === pick.value).settings);
  const show = () => {
    const o = data.others.find(x => x.id === pick.value);
    where.replaceChildren(...(o.id === "stdio" ? ["Hive does not change its settings. Give your agent this command yourself, then restart it."]
      : ["Hive does not change its settings. Copy this entry yourself into ", ...breaks(o.place), `. Then restart ${o.name}. ${SHARED[o.id] ?? ""}`]));
    text.replaceChildren(...lines(settings()));
  };
  show();
  return [title("Any agent that speaks MCP can join"), pick, where, text, copyRow(settings)];
}
function one(a) {
  const [head, text, action] = LINKS[a.link][1](a), quiet = free().length > 1; // then the button for all of them is the main one
  const adds = a.how === "command" ? a.command : pretty(a.settings), back = a.undo && !["off", "connected"].includes(a.undo) && act("undo", "Put back the old entry", true);
  const parts = [title(head), text && el("p", {}, text)];
  if (action) parts.push(el("p", {}, HOW[a.how](a)));
  if (a.link === "unreadable") parts.push(el("p", {}, "The entry that Hive needs in there:"));
  if (action || a.link === "unreadable") parts.push(entry(adds));
  if (note) parts.push(el("p", wrong ? { class: "wrong", role: "alert" } : {}, note));
  if (running) return parts;
  // an agent must not start a file in the download folder
  if (action && !data.folders.ready && a.how !== "copy") return [...parts, el("p", {}, "Install Hive first, so that the agent starts the installed program.")];
  if (a.link === "unreadable") parts.push(copyRow(() => adds, { before: [act("again", "Check again"), el("button", { class: "act", "data-glass": "quiet", type: "button", "data-show": "agent", "data-agent": a.id }, "Open file")] }));
  else if (action && a.how === "copy") parts.push(copyRow(() => adds));
  else if (action) parts.push(el("div", { class: "row" }, act("connect", wrong ? "Try again" : action, quiet), back));
  else {
    const off = a.how !== "copy" && link(a.undo === "off" ? "undo" : "disconnect", "Disconnect"), open = free();
    // what comes next is the main button: the last agent that is left, or the question
    const next = open.length === 1 && data.folders.ready && act("next", `Connect ${open[0].name}`);
    if (newly.has(a.id) || !a.seen) parts.push(question(`Restart ${a.name}, then ask it this:`, { main: !open.length, before: [next], after: [back, off] }));
    else parts.push(el("div", { class: "row" }, next, back, off));
  }
  return parts;
}
function together({ done, missed }) {
  const all = done.length > 2 && done.length === data.agents.length;
  const head = !done.length ? "No agent was connected" : all ? `All ${NUMBERS[done.length].toLowerCase()} agents are connected` : `${names(done.map(id => agent(id).name))} ${done.length > 1 ? "are" : "is"} connected`;
  return [title(head), missed.map(text => el("p", { class: "wrong", role: "alert" }, text)),
    done.length && question(done.length > 1 ? "Restart them, then ask one of them this:" : "Restart it, then ask it this:",
      { main: true, after: [link("part", done.length > 2 ? `Disconnect all ${done.length}` : done.length > 1 ? "Disconnect both" : "Disconnect")] })];
}
/** Every arm is an agent that has this memory. */
const hold = (strike = null) => Scene.pose(byId("detail"), data.agents.filter(a => HOLDS.includes(a.link)).map(a => row(a.id)), { strike: strike && row(strike), wait: running ? .05 : undefined }); // while several are connected, the list stays where it is
/** List and panel as things are now. */
function show(strike = null) {
  agentList();
  detail();
  hold(strike);
}
const ask = (kind, id) => call("POST", "/api/" + kind, { agent: id }).then(take);
const refresh = () => call("GET", "/api/home").then(take);
const look = () => byId("detail").querySelector("h2").focus({ focusVisible: false });
const SAYS = { connect: "Connecting…", undo: "Putting it back…", disconnect: "Disconnecting…", part: "Disconnecting…", again: "Checking…" };

/** The row of an agent that is being connected says so. */
function works(id) {
  const is = row(id).querySelector(".is");
  is.textContent = "Connecting…";
  is.className = "is yes";
  Scene.busy([row(id)]);
}
/** The words about setup are old news once an agent is connected. */
function joined(id) {
  newly.add(id);
  byId("fresh").hidden = true;
}
async function click(button) {
  if (working) return;
  if (button.dataset.do === "next") { // show the other agent first, then connect it
    chosen = free()[0].id;
    [note, wrong] = ["", false];
    show();
    button = byId("detail").querySelector("[data-do=connect]");
    if (!button) return;
  }
  const kind = button.dataset.do, a = agent(chosen);
  working = true;
  byId("everyone").setAttribute("aria-disabled", "true");
  busy(button, kind === "undo" && a.undo === "off" ? SAYS.disconnect : SAYS[kind]);
  if (kind === "connect") works(a.id);
  note = "";
  wrong = false;
  try {
    if (kind === "again") await refresh();
    else if (kind === "part") for (const id of batch.done) await ask(agent(id).undo === "off" ? "undo" : "disconnect", id);
    else await ask(kind, a.id);
    batch = null;
    if (kind === "connect") joined(a.id);
  } catch (e) {
    if (!e.status || e.status === 401) { failed(e); return; }
    try { await refresh(); } catch (gone) { failed(gone); return; }
    batch = null;
    // the panel says by itself that the settings cannot be read, and what to do then
    if (agent(a?.id)?.link !== "unreadable") [note, wrong] = [e.message, true];
  } finally {
    working = false;
    byId("everyone").removeAttribute("aria-disabled");
  }
  Scene.busy();
  show(kind === "connect" && !wrong && a && agent(a.id)?.link === "connected" ? a.id : null);
  look();
}

/** One after the other, so that each file is changed alone and each arm can be seen. */
async function everyone() {
  if (working) return;
  const button = byId("everyone"), open = free(), done = [], missed = [];
  working = running = true;
  note = "";
  wrong = false;
  batch = null;
  try {
    for (const [i, { id, name }] of open.entries()) {
      chosen = id;
      busy(button, `Connecting ${name}, ${i + 1} of ${open.length}…`);
      show();
      works(id);
      try { await ask("connect", id); done.push(id); joined(id); } catch (e) {
        if (!e.status || e.status === 401) throw e;
        missed.push(`${name}: ${e.message}`);
      }
      Scene.busy();
      show(done.includes(id) ? id : null);
      await new Promise(next => setTimeout(next, calm.matches ? 0 : 680));
    }
    if (missed.length) await refresh();
    batch = { done, missed };
  } catch (e) { failed(e); return; } finally {
    working = running = false;
    button.classList.remove("busy");
    button.removeAttribute("aria-disabled");
  }
  show();
  look();
}
async function install(button) {
  if (button.getAttribute("aria-disabled")) return;
  busy(button, "Installing…");
  try { location.replace((await call("POST", "/api/setup", {})).next); } catch (e) {
    button.classList.remove("busy");
    button.removeAttribute("aria-disabled");
    button.textContent = "Try again";
    byId("newer-why").textContent = e.message;
    Scene.measure();
  }
}

// ---------------------------------------------------------------- projects and folders
const FEW = 8;
let all = false; // every project, or the latest few
function projects() {
  const h = data.health, list = data.projects, graphs = list.filter(p => p.graph && p.graph !== "missing"), stale = graphs.filter(p => p.graph === "stale").length;
  const cells = [
    ["Notes", number(h.notes) + (h.unreadable.length ? `, ${h.unreadable.length} cannot be read` : "")],
    ["Search", h.index_error ? "Not up to date" : "Up to date"],
    ["Code graphs", !graphs.length ? "None yet" : `${graphs.length} of ${plural(list.length, "project")}${stale ? `, ${stale} out of date` : ""}`],
    ["Inbox", h.waiting ? `${plural(h.waiting, "note")} to file` : "Nothing waiting"],
  ];
  byId("health").replaceChildren(...cells.map(([name, text]) => el("div", {}, el("dt", {}, name), el("dd", {}, text))));
  byId("trouble").textContent = h.index_error || (h.unreadable.length ? "Not UTF-8 text, so agents cannot find them: " + h.unreadable.join(", ") : "");
  byId("no-graphs").hidden = graphs.length > 0 || !list.some(p => p.graph);
  byId("table").classList.toggle("no-graph", !graphs.length); // a column that says "None yet" in every row says nothing
  const words = { current: "Up to date", stale: "Out of date", missing: "None yet", unknown: "Unknown" };
  const address = p => "obsidian://open?path=" + encodeURIComponent(`${data.vault}/${p.note}`.replaceAll("\\", "/"));
  const open = p => (data.obsidian ? el("a", { href: address(p), "aria-label": `Open note of ${p.slug} in Obsidian` }, "Open note")
    : el("button", { class: "link", type: "button", "data-show": "memory", "data-project": p.slug, "aria-label": `Open note of ${p.slug}` }, "Open note"));
  byId("rows").replaceChildren(...(all ? list : list.slice(0, FEW)).map(p => {
    const d = days(p.updated), age = d == null ? "No date" : d <= 0 ? "Written today" : `${plural(d, "day")} old`;
    return el("tr", {}, el("td", {}, p.slug), el("td", {}, age + (p.newer ? `, ${plural(p.newer, "newer note")}` : "")), el("td", {}, words[p.graph] ?? "No repository"), el("td", {}, open(p)));
  }));
  if (!list.length) byId("rows").replaceChildren(el("tr", {}, el("td", { colspan: 4 }, "No project has a memory yet. An agent writes one at the end of its first session.")));
  byId("more").hidden = all || list.length <= FEW;
  byId("more").textContent = `Show all ${list.length}`;
}
const local = path => (/^[a-z]:/i.test(path) ? path.replaceAll("/", "\\") : path); // as Windows writes it
function folders() {
  const f = data.folders;
  const rows = [["Notes", local(data.vault), "notes"], ["Code", local(f.projects), "code"], ["Settings", local(f.config) || "None. Hive uses its defaults.", f.config && "settings"], ["Program", local(f.program)], ["Version", data.version]];
  byId("paths").replaceChildren(...rows.map(([name, text, place]) => el("div", {}, el("dt", {}, name), el("dd", {}, breaks(text)),
    place && el("dd", {}, el("button", { class: "link", type: "button", "data-show": place, "aria-label": `Open ${name.toLowerCase()}` }, "Open")))));
}
/** A line under the screen for what could not be done there. */
const tell = e => { if (e.status === 409) byId("s-" + screen).querySelector(".tell").textContent = e.message; else failed(e); };

// ---------------------------------------------------------------- moving between screens
function go(name, strike = null) {
  screen = name;
  history.replaceState(null, "", "#" + name); // a reload comes back to it
  for (const s of SCREENS) byId("s-" + s).hidden = s !== name;
  for (const b of byId("nav").children) b.dataset.go === name ? b.setAttribute("aria-current", "page") : b.removeAttribute("aria-current");
  scrollTo(0, 0);
  if (name === "agents") hold(strike); else Scene.pose(null);
}
function take(home) {
  data = home;
  data.agents = data.agents.filter(a => a.link !== "absent").map(a => ({ ...a, word: LINKS[a.link][0] }));
  byId("fx").checked = !(data.calm || calm.matches);
  Scene.calm(data.calm);
}
/** Ask hive for everything and fill the screens. False: there is no memory to show yet. */
async function load() {
  await refresh();
  byId("gate").hidden = true;
  byId("nav").hidden = Boolean(data.broken);
  if (data.setup) { go("setup"); Setup.show(data.setup); return false; }
  if (data.broken) { gate("Hive cannot open your notes", data.broken.replace(/^hive: /, "")); return false; }
  agentList();
  detail();
  projects();
  folders();
  return true;
}

document.addEventListener("click", e => {
  const button = e.target.closest("button");
  if (button?.dataset.go) go(button.dataset.go);
  if (button?.dataset.do) click(button);
  if (button?.dataset.show) call("POST", "/api/open", { place: button.dataset.show, project: button.dataset.project ?? "", agent: button.dataset.agent ?? "" }).catch(tell);
});
byId("hosts").addEventListener("change", e => {
  if (working) { row(chosen).querySelector("input").checked = true; return; }
  [chosen, note, wrong, batch] = [e.target.value, "", false, null];
  detail();
  hold();
});
byId("everyone").addEventListener("click", everyone);
byId("install").addEventListener("click", e => install(e.target));
byId("more").addEventListener("click", () => { all = true; projects(); Scene.pose(null); byId("rows").querySelectorAll("a,button")[FEW]?.focus(); });
byId("quit").addEventListener("click", async () => {
  await call("POST", "/api/quit").catch(() => {});
  gate("Hive is closed", "Your agents keep their memory. You can close this window.");
  close();
});
byId("fx").addEventListener("change", () => {
  Scene.calm(!byId("fx").checked);
  call("POST", "/api/calm", { calm: !byId("fx").checked }).catch(tell);
});
// back from Obsidian or an editor: show what is true now, on the same screen and at the same place
document.addEventListener("visibilitychange", async () => {
  if (document.hidden || working || !data || data.broken || !byId("gate").hidden || document.querySelector("[aria-disabled=true]")) return;
  try { if (await load()) screen === "agents" ? hold() : Scene.measure(); } catch (e) { failed(e); }
});

(async () => {
  const wanted = location.hash.slice(1);
  await document.fonts.ready;
  Scene.pose(null);
  try {
    byId("fresh").hidden = !await signIn();
    stay();
    if (!await load()) return;
    byId("fresh").replaceChildren("Hive Mind is set up. Your notes are in ", ...breaks(local(data.vault)), ".");
    go(["projects", "folders"].includes(wanted) ? wanted : "agents", data.agents.find(a => HOLDS.includes(a.link))?.id);
  } catch (e) { failed(e); }
})();
