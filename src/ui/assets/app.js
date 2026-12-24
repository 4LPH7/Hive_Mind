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
const ended = () => gate("This window lost its connection to Hive", "Your agents keep their memory. ", ...again());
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
  broken: ["Its hive entry names a missing program", a => [`${a.name} cannot find Hive`, "The hive entry in its settings names a program that is not there any more.", "Repair"]],
  other: ["Its hive entry starts another program", a => [`${a.name} starts another program as hive`, `Look at the entry named hive in ~/${a.file} before you replace it.`, "Replace it"]],
  off: ["Not connected", a => [`${a.name} does not have this memory yet`, null, `Connect ${a.name}`]],
  unreadable: ["Its settings cannot be read", a => [`Hive cannot read the settings of ${a.name}`, `So it leaves ~/${a.file} alone. ${a.fault ? `The mistake is at ${a.fault}, or just before it.` : ""} Correct the file, then check again.`]],
};
const HOW = {
  file: a => `Hive ${a.link === "off" ? "adds only this entry to" : "replaces only the hive entry in"} ~/${a.file}, and keeps a copy of the old file in ~/.local/state/hive/backups.`,
  command: a => `Hive ${a.link === "off" ? "" : "takes the old entry out and "}runs the command below for you. Your other settings do not change.`,
  copy: a => `Hive cannot do this by itself here. Copy the entry into ~/${a.file}, next to what is there.`,
};
/** Clients that read their entry from a file with somebody else's name on it. */
const BOTH = "Copilot in VS Code and GitHub Copilot CLI both read this file.", SHARED = { vscode: BOTH, copilot: BOTH };

// ---------------------------------------------------------------- agents
let data = null, chosen = null, screen = "agents";
let note = "", wrong = false; // what the last click did, and whether it failed
let working = false; // one thing at a time
let running = false, batch = null; // several agents at once: at work, and after it { done, missed }
const agent = id => data.agents.find(a => a.id === id);
/** Agents that one click can connect. */
const free = () => data.agents.filter(a => a.link === "off" && a.how !== "copy");
/** It is connected, but nobody has seen it use hive yet. */
const untried = a => a.link === "connected" && (newly.has(a.id) || !a.seen);
/** The panel holds the next step, so its button is the filled one: only one is, on every screen. */
const steps = () => Boolean(batch) || (agent(chosen) && (WRONG.includes(agent(chosen).link) || untried(agent(chosen))));
/** The button above the list has something to do that the open panel does not already offer. */
const offered = () => data.folders.ready && (free().length > 1 || (free().length === 1 && (batch || chosen !== free()[0].id)));
const row = id => document.querySelector(`#hosts label[data-id="${id}"]`);

function headline() {
  const held = data.agents.filter(a => HOLDS.includes(a.link)).length, n = data.agents.length;
  if (!n) return "No known agent on this PC";
  const hurt = data.agents.filter(a => WRONG.includes(a.link));
  if (hurt.length) return hurt.length === 1 ? `${hurt[0].name} needs a repair` : `${NUMBERS[hurt.length]} agents need a repair`;
  if (!held) return byId("fresh").hidden ? "No agent has this memory yet" : "Now connect your agents";
  if (held < n) return `${NUMBERS[held]} of ${NUMBERS[n].toLowerCase()} agents ${held === 1 ? "has" : "have"} this memory`;
  return n === 1 ? "Your agent has this memory" : n === 2 ? "Both agents share this memory" : `All ${NUMBERS[n].toLowerCase()} agents share this memory`;
}
function everyoneSays() {
  const open = free();
  if (open.length < 3) return `Connect ${names(open.map(a => a.name))}`;
  return open.length === data.agents.length ? `Connect all ${open.length}` : `Connect the other ${open.length}`;
}
function agentList() {
  const list = [...data.agents, { id: "", name: data.agents.length ? "Another agent" : "Your agent", word: "VS Code, Zed, Kiro and more" }];
  if (!list.some(a => a.id === chosen)) chosen = (data.agents.find(a => !HOLDS.includes(a.link)) ?? list[0]).id;
  const box = byId("hosts"), old = [...box.querySelectorAll("label")];
  if (old.length !== list.length || old.some((l, i) => l.dataset.id !== list[i].id)) {
    byId("s-agents").append(byId("detail")); // it can be inside the list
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
  byId("none").hidden = data.agents.length > 0;
  newer();
  if (running) return;
  byId("everyone").hidden = !offered();
  byId("everyone").dataset.glass = steps() ? "quiet" : "main";
  if (offered()) byId("everyone").textContent = everyoneSays();
}

const act = (kind, label, quiet = false) => el("button", { class: "act", "data-glass": quiet ? "quiet" : "main", type: "button", "data-do": kind }, label);
const link = (kind, label) => el("button", { class: "link", type: "button", "data-do": kind }, label);
/** The text is selected with a sweep and the button says Copied, so it can be seen what was copied (after "Copy Button" of
 * Nexus UI, (c) Nexus UI Labs, MIT). */
function copyRow(text, { label = "Copy entry", main = false, before = [], after = [] } = {}) {
  const said = el("span", { class: "skip", role: "status" }), button = el("button", { class: "act", "data-glass": main ? "main" : "quiet", type: "button" }, label);
  button.onclick = async () => {
    const pre = byId("detail").querySelector("pre");
    button.style.minWidth = `${button.offsetWidth}px`;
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
  Scene.measure(button);
}
/** At work: the button cannot be pressed again, and light runs over it. */
function busy(button, text) {
  button.setAttribute("aria-disabled", "true");
  button.classList.add("busy");
  button.dataset.was ??= button.dataset.glass;
  button.dataset.glass = "quiet"; // it cannot be pressed now
  if (!button.style.minWidth) button.style.minWidth = `${button.offsetWidth}px`; // it keeps its size while its words change
  roll(button, text);
}
function rested(button) {
  button.removeAttribute("aria-disabled");
  button.classList.remove("busy");
  if (button.dataset.was) button.dataset.glass = button.dataset.was;
  delete button.dataset.was;
  button.style.minWidth = "";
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
/** The code that a panel is about, with a line above it that says what it is. */
const named = (text, label) => [el("p", { class: "what" }, label), entry(text, label)];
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
let other = ""; // the one that is picked there; it stays when the window changes its shape
function another() {
  const pick = el("select", { "aria-label": "Agent", onchange: () => { other = pick.value; show(); Scene.measure(); } }, el("option", { value: "" }, "Choose your agent"), data.others.map(o => el("option", { value: o.id }, o.name)));
  pick.value = other;
  const where = el("p"), text = entry("", "Entry for this agent");
  const settings = () => pretty(data.others.find(o => o.id === pick.value).settings);
  const copy = copyRow(settings, { main: !offered() });
  const show = () => {
    const o = data.others.find(x => x.id === pick.value);
    for (const part of [where, copy, text]) part.hidden = !o;
    if (!o) return;
    where.replaceChildren(...(o.id === "stdio" ? ["Give your agent this command yourself, then restart it."]
      : ["Copy this entry into ", ...breaks(o.place), ` yourself, then restart ${o.name}. ${SHARED[o.id] ?? ""}`]));
    text.replaceChildren(...lines(settings()));
  };
  show();
  return [title("Any agent that speaks MCP can join"), pick, where, copy, text];
}
function one(a) {
  const [head, text, action] = LINKS[a.link][1](a), quiet = offered() && !steps(); // then the button above the list is the main one
  const adds = a.how === "command" ? a.command : pretty(a.settings), back = a.undo && !["off", "connected"].includes(a.undo) && act("undo", "Put back the old entry", true);
  const fresh = !running && untried(a), code = () => named(adds, a.how === "command" ? "The command" : "The new entry");
  const parts = [title(head), text && !fresh && el("p", {}, text)];
  if (action) parts.push(el("p", {}, HOW[a.how](a)));
  if (note) parts.push(el("p", wrong ? { class: "wrong", role: "alert" } : {}, note));
  if (running) return [...parts, ...code()];
  // an agent must not start a file in the download folder
  if (action && !data.folders.ready && a.how !== "copy") return [...parts, el("p", {}, "Install Hive first, so that the agent starts the installed program."), ...code()];
  if (a.link === "unreadable") parts.push(copyRow(() => adds, { before: [el("button", { class: "act", "data-glass": "main", type: "button", "data-show": "agent", "data-agent": a.id }, "Open file"), act("again", "Check again", true)] }), ...named(adds, "The entry that Hive needs in there"));
  else if (action && a.how === "copy") parts.push(copyRow(() => adds, { main: !quiet }), ...code());
  else if (action) parts.push(el("div", { class: "row" }, act("connect", wrong ? "Try again" : action, quiet), back, a.link === "launcher" && link("disconnect", "Disconnect")), ...code());
  else {
    const off = a.how !== "copy" && link(a.undo === "off" ? "undo" : "disconnect", "Disconnect");
    if (fresh) parts.push(question(`Restart ${a.name}. From then on it starts Hive by itself and reads your notes. To test it, ask:`, { main: true, after: [back, off] }));
    else parts.push(el("div", { class: "row" }, back, off));
  }
  return parts;
}
function together({ done, missed }) {
  const all = done.length > 2 && done.length === data.agents.length;
  const head = !done.length ? "No agent was connected" : all ? "Now restart your agents" : `${names(done.map(id => agent(id).name))} ${done.length > 1 ? "are" : "is"} connected`;
  return [title(head), missed.map(text => el("p", { class: "wrong", role: "alert" }, text)),
    done.length && question(all ? "From then on they start Hive by themselves. To test it, ask one of them:" : done.length > 1 ? "Restart them, then ask one of them this:" : "Restart it, then ask it this:",
      { main: true })];
}
/** Every arm is an agent that has this memory. */
const hold = (strike = null) => Scene.pose(byId("detail"), data.agents.filter(a => HOLDS.includes(a.link)).map(a => row(a.id)), { strike: strike && row(strike), wait: running ? .05 : undefined }); // while several are connected, the list stays where it is
/** In a narrow window the panel opens under the row it belongs to. */
const panel = byId("detail"), narrow = matchMedia("(max-width: 860px)");
function place() {
  const under = narrow.matches && !batch && row(chosen);
  if (under) { if (under.nextElementSibling !== panel) under.after(panel); } else if (panel.parentElement !== byId("s-agents")) byId("s-agents").append(panel);
}
/** List and panel as things are now. */
function show(strike = null) {
  agentList();
  detail();
  place();
  hold(strike);
}
const ask = (kind, id) => call("POST", "/api/" + kind, { agent: id }).then(take);
const refresh = () => call("GET", "/api/home").then(take);
const look = () => byId("detail").querySelector("h2").focus({ focusVisible: false });
const SAYS = { connect: "Connecting…", undo: "Putting it back…", disconnect: "Disconnecting…", again: "Checking…" };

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
  const kind = button.dataset.do, a = agent(chosen);
  working = true;
  byId("everyone").setAttribute("aria-disabled", "true");
  busy(button, kind === "undo" && a.undo === "off" ? SAYS.disconnect : SAYS[kind]);
  if (kind === "connect") works(a.id);
  note = "";
  wrong = false;
  try {
    if (kind === "again") await refresh();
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
  button.dataset.glass = "quiet"; // now it tells, and does nothing
  byId("detail").style.minHeight = `${byId("detail").offsetHeight}px`; // only the light moves while they are connected
  note = "";
  wrong = false;
  batch = null;
  try {
    for (const [i, { id, name }] of open.entries()) {
      chosen = id;
      const count = open.length > 1 ? `, ${i + 1} of ${open.length}` : "";
      busy(button, `Connecting ${name}${count}…`);
      show();
      works(id);
      try { await ask("connect", id); done.push(id); joined(id); } catch (e) {
        if (!e.status || e.status === 401) throw e;
        missed.push(`${name}: ${e.message}`);
      }
      Scene.busy();
      if (done.includes(id)) roll(button, `${name} connected${count}`);
      show(done.includes(id) ? id : null);
      await new Promise(next => setTimeout(next, calm.matches ? 0 : i < open.length - 1 ? 680 : 1300));
    }
    if (missed.length) await refresh();
    batch = open.length > 1 ? { done, missed } : null;
    if (!batch && missed.length) [note, wrong] = [missed[0], true];
  } catch (e) { failed(e); return; } finally {
    working = running = false;
    byId("detail").style.minHeight = "";
    rested(button);
  }
  show();
  look();
}
async function install(button) {
  if (button.getAttribute("aria-disabled")) return;
  busy(button, "Installing…");
  try { location.replace((await call("POST", "/api/setup", {})).next); } catch (e) {
    rested(button);
    button.textContent = "Try again";
    byId("newer-why").textContent = e.message;
    Scene.measure();
  }
}

// ---------------------------------------------------------------- a newer hive
const getIt = u => (u.ready ? `Open Hive ${u.version}` : `Install Hive ${u.version}`);
function newer() {
  const u = data.update;
  byId("update").hidden = !u?.version;
  if (!u?.version) return;
  byId("update-says").className = "";
  byId("update-says").textContent = u.ready ? `Hive ${u.version} is installed. Restart your agents to use it there.` : `Hive ${u.version} is available.`;
  byId("update").querySelector("button").textContent = getIt(u);
}
const WHAT = {
  auto: "Hive asks GitHub once a day. It installs a new version by itself, except one that needs a step from you. Agents use it after a restart.",
  notify: "Hive asks GitHub once a day and tells you here and through your agents.",
  off: "Hive never goes online by itself.",
};
function choice() {
  const u = data.update;
  for (const id of ["updates", "choice-says"]) byId(id).hidden = !u;
  if (!u) return;
  byId("choice").value = u.choice;
  byId("choice-says").textContent = WHAT[u.choice];
}
/** Look for a newer version, or install it and go on in it. */
async function update(button) {
  if (working || button.getAttribute("aria-disabled")) return;
  const look = button.dataset.update === "look", said = button.textContent;
  working = true;
  const plain = button.classList.contains("link"), says = look ? "Looking…" : data.update.ready ? "Opening…" : "Installing…";
  // a link has no glass that could show that it works
  if (plain) { button.setAttribute("aria-disabled", "true"); button.textContent = says; } else busy(button, says);
  const rest = () => { if (plain) button.removeAttribute("aria-disabled"); else rested(button); };
  try {
    if (look) {
      take(await call("POST", "/api/look-newer"));
      working = false;
      agentList();
      folders();
      byId("s-folders").querySelector(".tell").textContent = "";
      const next = byId("paths").querySelector("[data-update]");
      if (!data.update?.version) next.textContent = "This is the newest version";
      Scene.measure();
      next.focus();
      return;
    }
    const { next } = await call("POST", "/api/update");
    if (next) { location.replace(next); return; }
    rest();
    working = false;
    await load();
  } catch (e) {
    working = false;
    rest();
    button.textContent = said;
    if (e.status !== 409 || screen !== "agents") { tell(e); return; }
    byId("update-says").className = "wrong";
    byId("update-says").textContent = e.message;
    Scene.measure();
  }
}

// ---------------------------------------------------------------- projects and folders
const FEW = 8, REST = 4; // a button for less than that would take more room than the rows
let all = false; // every project, or the latest few
function projects() {
  const h = data.health, list = data.projects, graphs = list.filter(p => p.graph && p.graph !== "missing"), stale = graphs.filter(p => p.graph === "stale").length;
  const cells = [
    ["Notes", number(h.notes) + (h.unreadable.length ? `, ${h.unreadable.length} cannot be read` : "")],
    ["Search", h.index_error ? "Not up to date" : "Up to date"],
    ["Code graphs", !graphs.length ? "None yet" : `${graphs.length} of ${plural(list.length, "project")}${stale ? `, ${stale} out of date` : ""}`],
    ["Inbox", h.waiting ? `${plural(h.waiting, "note")} to file` : "Empty"],
  ];
  byId("health").replaceChildren(...cells.map(([name, text]) => el("div", {}, el("dt", {}, name), el("dd", {}, text))));
  byId("trouble").textContent = h.index_error || (h.unreadable.length ? "Not UTF-8 text, so agents cannot find them: " + h.unreadable.join(", ") : "");
  byId("no-graphs").hidden = graphs.length > 0 || !list.some(p => p.graph);
  byId("table").classList.toggle("no-graph", !graphs.length); // a column that says "None yet" in every row says nothing
  const words = { current: "Up to date", stale: "Out of date", missing: "None yet", unknown: "Unknown" };
  const address = p => "obsidian://open?path=" + encodeURIComponent(`${data.vault}/${p.note}`.replaceAll("\\", "/"));
  const open = p => (data.obsidian ? el("a", { href: address(p), "aria-label": `Open note of ${p.slug} in Obsidian` }, "Open note")
    : el("button", { class: "link", type: "button", "data-show": "memory", "data-project": p.slug, "aria-label": `Open note of ${p.slug}` }, "Open note"));
  const cut = !all && list.length > FEW + REST;
  byId("rows").replaceChildren(...(cut ? list.slice(0, FEW) : list).map(p => {
    const d = days(p.updated), age = d == null ? "No date" : `Updated ${ago(d)}`;
    return el("tr", {}, el("td", {}, p.slug), el("td", {}, el("span", {}, age + (p.newer ? "," : "")), p.newer > 0 && [" ", el("span", {}, `${plural(p.newer, "note")} added since`)]), el("td", {}, words[p.graph] ?? "No repository"), el("td", {}, open(p)));
  }));
  if (!list.length) byId("rows").replaceChildren(el("tr", {}, el("td", { colspan: 4 }, "No project has a memory yet. An agent writes one at the end of its first session.")));
  byId("more").hidden = !cut;
  byId("more").textContent = `Show all ${list.length}`;
}
const local = path => (/^[a-z]:/i.test(path) ? path.replaceAll("/", "\\") : path); // as Windows writes it
function folders() {
  const f = data.folders;
  const rows = [["Notes", local(data.vault), "notes"], ["Code", local(f.projects), "code"], ["Config file", local(f.config) || "None. Hive uses its defaults.", f.config && "settings"], ["Program", local(f.program)], ["Version", data.version]];
  byId("paths").replaceChildren(...rows.map(([name, text, place]) => el("div", {}, el("dt", {}, name), el("dd", {}, breaks(text)),
    place && el("dd", {}, el("button", { class: "link", type: "button", "data-show": place, "aria-label": `Open ${name.toLowerCase()}` }, "Open")))));
  const u = data.update;
  if (u) byId("paths").lastElementChild.append(el("dd", {}, el("button", { class: "link", type: "button", "data-update": u.version ? "install" : "look" }, u.version ? getIt(u) : "Look for a new one")));
  choice();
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
  place();
  projects();
  folders();
  return true;
}

document.addEventListener("click", e => {
  const button = e.target.closest("button");
  if (button?.dataset.go) go(button.dataset.go);
  if (button?.dataset.do) click(button);
  if (button?.dataset.update) update(button);
  if (button?.dataset.show) call("POST", "/api/open", { place: button.dataset.show, project: button.dataset.project ?? "", agent: button.dataset.agent ?? "" }).catch(tell);
});
narrow.addEventListener("change", () => { if (data && !data.setup && screen === "agents") show(); });
byId("hosts").addEventListener("change", e => {
  if (e.target.name !== "agent") return; // the panel can stand in the list and has fields of its own
  if (working) { row(chosen).querySelector("input").checked = true; return; }
  [chosen, note, wrong, batch] = [e.target.value, "", false, null];
  show();
});
byId("everyone").addEventListener("click", everyone);
byId("install").addEventListener("click", e => install(e.target));
byId("more").addEventListener("click", () => { all = true; projects(); Scene.pose(null); byId("rows").querySelectorAll("a,button")[FEW]?.focus(); });
byId("fx").addEventListener("change", () => {
  Scene.calm(!byId("fx").checked);
  call("POST", "/api/calm", { calm: !byId("fx").checked }).catch(tell);
});
byId("choice").addEventListener("change", async () => {
  try { take(await call("POST", "/api/updates", { update: byId("choice").value })); } catch (e) { tell(e); }
  choice();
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
