"use strict";
// Headlines further down are dark until somebody scrolls to them; then light passes over the words, once.
if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {
  const lit = new IntersectionObserver(all => {
    for (const { isIntersecting, target: h } of all) {
      if (!isIntersecting) continue;
      lit.unobserve(h);
      h.classList.add("lighting");
      h.addEventListener("transitionend", () => h.classList.remove("unlit", "lighting"), { once: true });
    }
  }, { rootMargin: "0px 0px -9%" });
  const words = [...document.querySelectorAll("h2")].filter(h => h.getBoundingClientRect().top > innerHeight * .9);
  for (const h of words) { h.classList.add("unlit"); lit.observe(h); }
  addEventListener("beforeprint", () => { for (const h of words) h.classList.remove("unlit", "lighting"); });
}
/** The bar floats over the page, so it has to bend letters, not only light. Chromium can do that with an SVG filter whose map
 * says how far each pixel moves; other browsers show frosted glass. */
{
  const bar = document.querySelector(".bar"), EDGE = 16;
  // over a page that has moved, the ground behind the bar gets dark
  const moved = () => document.documentElement.classList.toggle("moved", scrollY > 24);
  addEventListener("scroll", moved, { passive: true });
  moved();
  // its edge catches the light of the pointer like the other glass
  if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {
    addEventListener("pointermove", e => {
      if (e.pointerType !== "mouse") return;
      const r = bar.getBoundingClientRect();
      bar.style.setProperty("--px", `${(e.clientX - r.left).toFixed(0)}px`);
      bar.style.setProperty("--py", `${(e.clientY - r.top).toFixed(0)}px`);
    }, { passive: true });
  }
  const draw = () => {
    const { width: w, height: h } = bar.getBoundingClientRect(), c = Object.assign(document.createElement("canvas"), { width: Math.round(w), height: Math.round(h) }), g = c.getContext("2d"), px = g.createImageData(c.width, c.height), R = h / 2;
    for (let y = 0; y < c.height; y++) for (let x = 0; x < c.width; x++) {
      const dx = x < R ? x - R : x > w - R ? x - w + R : 0, dy = y - R, far = Math.hypot(dx, dy) || 1, u = Math.max(0, 1 - Math.max(0, R - far) / EDGE), bend = 1 - Math.sqrt(Math.max(0, 1 - u * u)), i = (y * c.width + x) * 4;
      px.data.set([128 - dx / far * bend * 127, 128 - dy / far * bend * 127, 128, 255], i);
    }
    g.putImageData(px, 0, 0);
    const make = (name, attributes, ...inside) => { const n = document.createElementNS("http://www.w3.org/2000/svg", name); for (const [k, v] of Object.entries(attributes)) n.setAttribute(k, v); n.append(...inside); return n; };
    document.getElementById("bend")?.closest("svg").remove();
    document.body.append(make("svg", { width: 0, height: 0, "aria-hidden": "true", style: "position:absolute" }, make("filter", { id: "bend", x: 0, y: 0, width: "100%", height: "100%", "color-interpolation-filters": "sRGB" },
      make("feImage", { href: c.toDataURL(), x: 0, y: 0, width: c.width, height: c.height, result: "map", preserveAspectRatio: "none" }), make("feGaussianBlur", { in: "SourceGraphic", stdDeviation: 7, result: "soft" }), make("feDisplacementMap", { in: "soft", in2: "map", scale: 46, xChannelSelector: "R", yChannelSelector: "G" }))));
  };
  if (navigator.userAgentData && CSS.supports("backdrop-filter", "url(#bend)")) {
    document.fonts.ready.then(() => { draw(); bar.classList.add("bends"); });
    new ResizeObserver(() => { if (bar.classList.contains("bends")) draw(); }).observe(bar);
  }
}
