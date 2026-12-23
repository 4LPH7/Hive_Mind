"use strict";
// The living part of the page: wet hive cells whose strands reach every agent that uses this memory, and the lightning on
// them. A whole strand is a working connection, a frayed one needs a look, a stub has none. Draws only; knows no data.

const SVG = "http://www.w3.org/2000/svg";
const byId = id => document.getElementById(id);
const calm = matchMedia("(prefers-reduced-motion: reduce)");

const Nest = (() => {
  let strands = {}, bolts = [], frame = 0, agents = [];

  const live = () => byId("fx").checked && !document.hidden;
  // the same shape at every start
  function seeded(a) {
    return () => {
      a = (a + 0x6D2B79F5) | 0;
      let t = Math.imul(a ^ (a >>> 15), 1 | a);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }
  function add(parent, tag, attributes) {
    const el = document.createElementNS(SVG, tag);
    for (const [k, v] of Object.entries(attributes)) el.setAttribute(k, v);
    parent.append(el);
    return el;
  }
  function hex(cx, cy, r) {
    let d = "";
    for (let i = 0; i < 6; i++) {
      const a = Math.PI / 3 * i + Math.PI / 6;
      d += `${i ? "L" : "M"}${(cx + r * Math.cos(a)).toFixed(1)} ${(cy + r * Math.sin(a)).toFixed(1)}`;
    }
    return d + "Z";
  }

  function strand(g, a, i, box, core, random) {
    const { cx, cy, R, small } = core;
    const card = byId("card-" + a.id).getBoundingClientRect();
    const x = card.left - box.left + 4, y = card.top - box.top + card.height / 2;
    const sx = cx + R * 1.7, sy = cy + (i - (agents.length - 1) / 2) * R * .72;
    const d = small
      ? `M${cx - R} ${cy + R}C8 ${cy + R * 3} ${6 + i * 3} ${y - 70} ${10 + i * 2} ${y - 20}Q14 ${y} ${x} ${y}`
      : `M${sx} ${sy}C${sx + (x - sx) * .55} ${sy} ${x - (x - sx) * .42} ${y} ${x} ${y}`;
    const path = document.createElementNS(SVG, "path");
    path.setAttribute("d", d);
    const length = path.getTotalLength();
    const whole = a.tone === "ok", reach = whole ? 1 : a.tone === "off" ? .26 : .8;
    const steps = Math.round(length * reach / 5);
    for (let k = 0; k <= steps; k++) {
      const t = k / steps * reach, q = path.getPointAtLength(length * t);
      let w = small ? 6.5 : 11 * (1 - t) ** 1.6 + 6.2;
      if (!whole) w *= 1 - .42 * (k / steps);
      else if (t > .93) w += (t - .93) * 130;
      add(g, "circle", { cx: q.x, cy: q.y, r: w, stroke: "none" });
    }
    const limb = (d, width) => add(g, "path", { d, fill: "none", "stroke-width": width, "stroke-linecap": "round" });
    if (whole) for (const s of [-1, 1]) limb(`M${x - 4} ${y}Q${x + 2} ${y + s * 20} ${x + 3} ${y + s * (26 + random() * 12)}`, 9);
    if (!whole && a.tone !== "off") {
      const q = path.getPointAtLength(length * (reach - .02));
      for (let f = -1; f < 2; f++) limb(`M${q.x} ${q.y}l${small ? 6 : 20 + random() * 16} ${f * (small ? 9 : 15)}`, 6.5);
    }
    return { path, length, reach };
  }

  function draw(list = agents) {
    agents = list;
    rest(); // lightning on its way belongs to the old places
    const box = byId("nest").getBoundingClientRect(), svg = byId("body");
    if (!box.width) return;
    svg.replaceChildren();
    svg.setAttribute("viewBox", `0 0 ${box.width} ${box.height}`);
    const c = byId("corebox").getBoundingClientRect(), small = innerWidth <= 860, R = small ? 27 : 40;
    const cx = small ? R * 3.1 : c.left - box.left + c.width * .44, cy = c.top - box.top + c.height * .52;
    const g = add(svg, "g", { filter: "url(#skin)", fill: "#120a20", stroke: "#120a20" });
    const random = seeded(11), ring = R * 1.74;
    const cells = [-1, 0, 1, 2, 3, 4, 5].map(i => {
      const a = Math.PI / 3 * i;
      return { x: i < 0 ? cx : cx + ring * Math.cos(a), y: i < 0 ? cy : cy + ring * Math.sin(a), middle: i < 0 };
    });
    for (const p of cells) add(g, "path", { d: hex(p.x, p.y, R * (p.middle ? 1.02 : .8 + random() * .24)), stroke: "none" });
    for (let i = 0; i < 9; i++) {
      const a = random() * 6.28, l = R * (2.7 + random() * 1.1);
      const at = (r, turn) => `${cx + r * Math.cos(a + turn)} ${cy + r * Math.sin(a + turn)}`;
      add(g, "path", { d: `M${at(R * 1.6, 0)}Q${at(l * .8, .25)} ${at(l, .1)}`, fill: "none", "stroke-width": 7 + random() * 7, "stroke-linecap": "round" });
    }
    strands = {};
    agents.forEach((a, i) => { strands[a.id] = strand(g, a, i, box, { cx, cy, R, small }, random); });
    const seams = add(svg, "g", { fill: "#6a25d8" }), plates = add(svg, "g", { filter: "url(#cell)", fill: "#07040d" }), wobble = seeded(5);
    for (const p of cells) {
      const r = R * (p.middle ? .98 : .82 + wobble() * .14);
      add(seams, "path", { d: hex(p.x, p.y, r * 1.02), opacity: .55 });
      add(plates, "path", { d: hex(p.x, p.y, r * .93) });
    }
    const canvas = byId("bolts"), k = Math.min(devicePixelRatio || 1, 2);
    canvas.width = box.width * k;
    canvas.height = box.height * k;
    canvas.getContext("2d").setTransform(k, 0, 0, k, 0, 0);
  }

  // ---- lightning: thin lines near a strand, half a second each, never a flash of the page
  function route(s, amp) {
    const n = Math.max(14, Math.round(s.length * s.reach / 13)), points = [];
    for (let i = 0; i <= n; i++) {
      const l = s.length * s.reach * i / n, a = s.path.getPointAtLength(l), b = s.path.getPointAtLength(Math.min(s.length, l + 1));
      const len = Math.hypot(b.x - a.x, b.y - a.y) || 1, off = (Math.random() - .5) * amp * 2 * Math.sin(Math.PI * (.12 + .76 * i / n));
      points.push([a.x - (b.y - a.y) / len * off, a.y + (b.x - a.x) / len * off]);
    }
    return points;
  }
  function forks(points) {
    return [0, 1, 2].map(() => {
      let [x, y] = points[3 + Math.floor(Math.random() * (points.length - 6))], a = Math.random() * 6.28;
      const line = [[x, y]];
      for (let s = 0; s < 5; s++) {
        a += (Math.random() - .5) * 1.3;
        x += Math.cos(a) * 10;
        y += Math.sin(a) * 10;
        line.push([x, y]);
      }
      return line;
    });
  }
  function stroke(ctx, points, alpha, width = 1) {
    ctx.shadowColor = "#8b3dff";
    for (const [colour, w, blur, o] of [["#8b3dff", 5, 20, .55], ["#c9a6ff", 2.2, 8, .9], ["#fff", 1, 0, 1]]) {
      Object.assign(ctx, { globalAlpha: alpha * o, strokeStyle: colour, shadowBlur: blur, lineWidth: w * width });
      ctx.beginPath();
      points.forEach((p, i) => i ? ctx.lineTo(...p) : ctx.moveTo(...p));
      ctx.stroke();
    }
  }
  function clear() {
    const canvas = byId("bolts");
    canvas.getContext("2d").clearRect(0, 0, canvas.width, canvas.height);
  }
  const LIFE = 520;
  function tick(now) {
    clear();
    const ctx = byId("bolts").getContext("2d");
    bolts = bolts.filter(b => now - b.start < LIFE);
    for (const b of bolts) {
      const age = Math.max(0, (now - b.start) / LIFE), head = Math.min(1, age * 5), alpha = age < .3 ? 1 : 1 - (age - .3) / .7;
      stroke(ctx, b.points.slice(0, Math.max(2, Math.ceil(b.points.length * head))), alpha);
      if (head === 1) for (const f of b.forks) stroke(ctx, f, alpha * .7, .6);
    }
    frame = bolts.length ? requestAnimationFrame(tick) : 0;
  }
  function strike(id, amp = 12) {
    if (!live() || !strands[id] || byId("s-home").hidden) return;
    const points = route(strands[id], amp);
    bolts.push({ points, forks: forks(points), start: performance.now() });
    if (!frame) frame = requestAnimationFrame(tick);
  }
  function rest() { bolts = []; clear(); }

  function spark(button) {
    if (!live() || button.disabled) return;
    button.querySelector(".spark")?.remove();
    const w = button.offsetWidth, h = button.offsetHeight;
    const svg = add(button, "svg", { class: "spark", viewBox: `0 0 ${w} ${h}`, "aria-hidden": "true" });
    for (const [y, side] of [[1, 1], [h - 1, -1]]) {
      let d = `M0 ${y}`;
      for (let x = 8; x <= w; x += 9) d += `L${x} ${(y + side * Math.random() * 8).toFixed(1)}`;
      for (const [colour, width] of [["#8b3dff", 3], ["#f3eaff", 1.1]]) {
        const p = add(svg, "path", { d, fill: "none", stroke: colour, "stroke-width": width, pathLength: 1, "stroke-dasharray": "1 1", "stroke-dashoffset": 1 });
        p.animate([{ strokeDashoffset: 1, opacity: 1 }, { strokeDashoffset: 0, opacity: 1, offset: .45 }, { strokeDashoffset: 0, opacity: 0 }], { duration: 420, easing: "ease-out", fill: "forwards" });
      }
    }
    setTimeout(() => svg.remove(), 450);
  }

  function drip() {
    const svg = byId("drip"), w = svg.clientWidth, random = seeded(23);
    svg.replaceChildren();
    svg.setAttribute("viewBox", `0 0 ${w} 46`);
    const g = add(svg, "g", { filter: "url(#skin)", fill: "#0d0916" });
    add(g, "rect", { x: -20, y: -22, width: w + 40, height: 26 });
    for (let x = 10; x < w; x += 34 + random() * 88) {
      const h = 5 + random() ** 2.4 * 30;
      for (let y = 0; y <= h; y += 3) add(g, "circle", { cx: x, cy: y, r: 9 * (1 - y / (h + 14)) + 3.4 });
    }
  }

  setInterval(() => {
    const whole = agents.filter(a => a.tone === "ok");
    if (whole.length) strike(whole[Math.floor(Math.random() * whole.length)].id, 10);
  }, 4200);
  let wait = 0;
  addEventListener("resize", () => { clearTimeout(wait); wait = setTimeout(() => { drip(); draw(); }, 80); });
  document.addEventListener("pointerover", e => {
    const button = e.target.closest?.(".btn");
    if (button && !button.contains(e.relatedTarget)) spark(button);
  });
  return { draw, drip, strike, rest };
})();
