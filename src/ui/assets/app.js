"use strict";
// The screens. Everything that comes from the vault or from an agent is set as text, never as markup.

const KEY = "hive-token";
const store = {
  get token() { try { return sessionStorage.getItem(KEY); } catch { return null; } },
  set token(t) { try { sessionStorage.setItem(KEY, t); } catch { /* this tab works until it is reloaded */ } this.now = t; },
};

/** An element: `el("p", {class: "x"}, "text", child)`. */
function el(tag, attributes = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attributes)) {
    if (k === "onclick") node.addEventListener("click", v);
    else if (v !== false && v != null) node.setAttribute(k, v === true ? "" : v);
  }
  node.append(...children.filter(c => c != null));
  return node;
}
function icon(name) {
  const svg = document.createElementNS(SVG, "svg"), use = document.createElementNS(SVG, "use");
  svg.setAttribute("aria-hidden", "true");
  use.setAttribute("href", "#i-" + name);
  svg.append(use);
  return svg;
}
const state = (tone, text, tag = "span") => el(tag, { class: `state ${tone === "off" ? "mute" : tone}` }, icon(tone), text);

// ---------------------------------------------------------------- talking to hive
async function call(method, path, headers = {}) {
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
    store.token = (await call("POST", "/api/session", { "X-Hive-Code": code })).token;
  } catch (e) {
    if (!store.token) throw e;
  }
}
function gate(title, ...text) {
  for (const id of ["s-home", "s-agents", "end"]) byId(id).hidden = true;
  byId("nav").hidden = true;
  byId("gate").hidden = false;
  byId("gate-title").textContent = title;
  byId("gate-text").replaceChildren(...text);
}

// ---------------------------------------------------------------- words
const LINKS = {
  connected: ["ok", "Connected"],
  launcher: ["warn", "Older launcher"],
  broken: ["bad", "Hive is not where it looks"],
  other: ["warn", "Runs something else"],
  off: ["off", "Not connected"],
  unreadable: ["bad", "Settings cannot be read"],
};
const NUMBERS = ["None", "One", "Two", "Three", "Four"];
const plural = (n, one, many = one + "s") => `${n} ${n === 1 ? one : many}`;
/** Whole days since a date such as 2026-12-23 or a ledger time, by this PC's calendar. */
function days(text) {
  const m = /^(\d{4})-(\d\d)-(\d\d)/.exec(text || "");
  if (!m) return null;
  const now = new Date();
  return Math.round((Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()) - Date.UTC(+m[1], m[2] - 1, +m[3])) / 864e5);
}
const ago = d => d <= 0 ? "today" : d === 1 ? "yesterday" : `${d} days ago`;

// ---------------------------------------------------------------- screens
let data = null, chosen = null, all = false;
const FEW = 8;

function agentCards(agents) {
  const whole = agents.filter(a => a.tone === "ok" || a.link === "launcher").length, n = agents.length;
  byId("lead").textContent = !n ? "No coding agent found on this PC"
    : whole === n ? (n === 1 ? "Your agent uses this memory" : `All ${NUMBERS[n].toLowerCase()} agents share this memory`)
    : `${NUMBERS[whole]} of ${NUMBERS[n].toLowerCase()} agents ${whole === 1 ? "uses" : "use"} this memory`;
  byId("cards").replaceChildren(...agents.map(a => {
    const d = days(a.seen), seen = d == null ? "Not seen yet" : `Last seen ${ago(d)}`;
    return el("li", { class: "agent", id: "card-" + a.id }, el("h2", {}, a.name),
      el("p", {}, state(a.tone, a.word), " ", el("span", { class: "mute small" }, seen)),
      el("button", { class: "btn" + (a.tone === "ok" ? "" : " main"), "data-open": a.id, "aria-label": `Details of ${a.name}` }, "Details"));
  }));
}
function healthRow(h, projects) {
  const stale = projects.filter(p => p.graph === "stale").length;
  const rows = [
    ["Vault", "ok", plural(h.notes, "note")],
    ["Search index", h.index_error ? "bad" : "ok", h.index_error ? "Not up to date" : "Up to date"],
    ["Code graphs", stale ? "warn" : "ok", stale ? `${stale} out of date` : "Up to date"],
    ["Inbox", h.waiting ? "warn" : "ok", h.waiting ? `${plural(h.waiting, "note")} to file` : "Nothing waiting"],
  ];
  if (h.unreadable.length) rows[0] = ["Vault", "warn", `${plural(h.unreadable.length, "note")} cannot be read`];
  byId("health").replaceChildren(...rows.map(([name, tone, text]) => el("div", {}, el("dt", {}, name), state(tone, text, "dd"))));
  byId("say").textContent = h.index_error ? h.index_error
    : h.unreadable.length ? "Not UTF-8 text, so agents cannot find them: " + h.unreadable.join(", ")
    : `Hive ${data.version}`;
}
function projectRows() {
  const graphs = { current: ["", "Up to date"], stale: ["warn", "Out of date"], missing: ["mute", "None"], unknown: ["mute", "Unknown"] };
  const list = data.projects, shown = all ? list : list.slice(0, FEW);
  const note = p => "obsidian://open?path=" + encodeURIComponent(`${data.vault}/${p.note}`.replaceAll("\\", "/"));
  byId("projects").replaceChildren(...shown.map(p => {
    const d = days(p.updated), [tone, graph] = graphs[p.graph] || ["mute", "No repository"];
    const memory = (d == null ? "No date" : d <= 0 ? "Today" : plural(d, "day") + " old") + (p.newer ? `, ${plural(p.newer, "newer note")}` : "");
    return el("tr", {}, el("td", {}, p.slug), el("td", {}, memory), el("td", { class: tone }, graph),
      el("td", {}, el("a", { class: "btn", href: note(p), "aria-label": `Open the memory of ${p.slug} in Obsidian` }, "Open note")));
  }));
  if (!list.length) byId("projects").replaceChildren(el("tr", {}, el("td", { colspan: 4 }, "No project has a memory yet. An agent writes one at the end of its first session.")));
  byId("more").hidden = all || list.length <= FEW;
  byId("more").textContent = `Show all ${list.length}`;
}
function agentDetail() {
  const agents = data.agents;
  if (!agents.length) {
    byId("detail").replaceChildren(el("p", {}, "Install Claude Code, Codex, Antigravity or Cursor, then open Hive again."));
    return;
  }
  const a = agents.find(x => x.id === chosen) || agents[0];
  chosen = a.id;
  byId("pick").replaceChildren(...agents.map(x => el("button", { "aria-pressed": String(x === a), "data-pick": x.id }, x.name,
    el("span", { class: `state ${x.tone === "off" ? "mute" : x.tone}` }, icon(x.tone), el("span", { class: "skip" }, x.word)))));
  const what = {
    connected: `${a.name} starts Hive and can read your vault.`,
    launcher: `${a.name} starts Hive through the older Python launcher. It works. The entry below starts the program directly.`,
    broken: `The entry in ${a.name}'s settings names a program that is not there. Replace it with the one below.`,
    other: `${a.name} has an entry named hive that starts another program. Check it before you replace it.`,
    off: `${a.name} is on this PC and does not use Hive yet. Add this entry to its settings, next to what is there.`,
    unreadable: `Hive cannot read ${a.name}'s settings file. Repair it first, then add this entry.`,
  }[a.link];
  const parts = [el("div", { class: "row" }, el("h2", {}, a.name), state(a.tone, a.word)), el("p", {}, what)];
  if (a.link !== "connected") {
    const said = el("span", { role: "status", class: "small mute" });
    const copy = () => navigator.clipboard.writeText(a.settings).then(() => { said.textContent = "Copied"; }, () => { said.textContent = "Select the text and copy it"; });
    parts.push(el("pre", { class: "diff", tabindex: "0" }, a.settings),
      el("div", { class: "row" }, el("button", { class: "btn main", onclick: copy }, "Copy entry"), said),
      el("p", { class: "mute small" }, `Goes into ~/${a.file}. Restart ${a.name} afterwards.`));
  }
  byId("detail").replaceChildren(...parts);
}
function go(name) {
  for (const s of ["home", "agents"]) byId("s-" + s).hidden = s !== name;
  for (const b of byId("nav").children) b.dataset.go === name ? b.setAttribute("aria-current", "page") : b.removeAttribute("aria-current");
  scrollTo(0, 0);
  if (name === "home") Nest.draw(data.agents); else { Nest.rest(); agentDetail(); }
}

async function load() {
  data = await call("GET", "/api/home");
  if (data.broken) {
    gate("Hive has no vault yet", data.broken.replace(/^hive: /, ""), el("br"), el("br"), "Close this page, run ", el("code", {}, "hive setup"), " and choose your folders.");
    byId("end").hidden = false;
    return;
  }
  data.agents = data.agents.filter(a => a.link !== "absent").map(a => ({ ...a, tone: LINKS[a.link][0], word: LINKS[a.link][1] }));
  byId("gate").hidden = true;
  byId("nav").hidden = byId("end").hidden = false;
  agentCards(data.agents);
  healthRow(data.health, data.projects);
  projectRows();
}

document.addEventListener("click", e => {
  const d = e.target.closest("button")?.dataset;
  if (d?.go) go(d.go);
  if (d?.open) { chosen = d.open; go("agents"); byId("detail").scrollIntoView({ block: "nearest" }); }
  if (d?.pick) { chosen = d.pick; agentDetail(); document.querySelector(`[data-pick="${chosen}"]`).focus(); }
});
byId("more").addEventListener("click", () => { all = true; projectRows(); });
byId("quit").addEventListener("click", async () => {
  await call("POST", "/api/quit").catch(() => {});
  gate("Hive is closed", "You can close this tab. Your agents keep their memory.");
});
byId("fx").addEventListener("change", () => { try { localStorage.setItem("hive-calm", byId("fx").checked ? "" : "1"); } catch { /* not remembered */ } Nest.rest(); });
// back from Obsidian or an editor: show what is true now, on the same screen
document.addEventListener("visibilitychange", async () => {
  if (document.hidden || !data || data.broken || !byId("gate").hidden) return;
  try {
    await load();
    go(byId("s-home").hidden ? "agents" : "home");
  } catch (e) { failed(e); }
});
function failed(e) {
  const again = ["Run ", el("code", {}, "hive ui"), " to open it again."];
  if (e.status === 401) gate("This link does not work any more", ...again);
  else if (e.status) gate("Something went wrong", e.message);
  else gate("Hive is not running", ...again);
}

(async () => {
  let still = calm.matches;
  try { still ||= localStorage.getItem("hive-calm") === "1"; } catch { /* default */ }
  byId("fx").checked = !still;
  byId("nav").hidden = true;
  Nest.drip();
  try {
    await signIn();
    await load();
    if (data.broken) return;
    go("home");
    data.agents.filter(a => a.tone === "ok").forEach((a, i) => setTimeout(() => Nest.strike(a.id, 14), 250 + i * 380));
  } catch (e) { failed(e); }
})();
