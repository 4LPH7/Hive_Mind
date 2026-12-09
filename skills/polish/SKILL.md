---
name: polish
description: >-
  One combined frontend skill for building, redesigning, polishing and reviewing any UI so it reads as
  designed, not generated: landing pages, marketing sites, portfolios, app screens, dashboards, settings,
  forms, components, emails rendered as HTML, README art. Merges Impeccable (modes, craft floor, refine vs
  redesign), Anthropic frontend-design (subject-grounded plan, generic-default check), tasteskill v2
  (inventory, argument, idea sentence, look-and-fix loop), Hallmark (pre-flight scan, 8 component states,
  honest content, pre-emit critique), antislop-ui and UI UX Pro Max (tells, a11y, touch) and
  make-interfaces-feel-better (polish details, review format), and queries the installed ui-ux-pro-max data
  (palettes, font pairings, styles, UX guidelines, 22 stacks) through scripts/uiux.py. Use whenever you write or change HTML, CSS,
  JSX/TSX, Vue, Svelte or Astro UI, or the user says a page looks generic, AI-made, off, bland, cluttered, or
  asks to make it look good, premium, polished, or to critique/audit a UI. Also triggers when the user says
  just "polish" or "/polish": run this skill's full workflow on the UI in scope (formerly frontend-craft).
---

# polish

A model's default page is the average of every page it has seen: centred headline, a label above it, three
icon cards, a soft gradient, a monospace caption. Nothing in it is wrong and nothing in it was decided. This
skill replaces defaults with decisions, then proves the result by looking at it.

Three ideas carry the whole skill:

1. **The brief wins, the subject decides.** Every visual choice comes from this product's own world (its
   name, material, place, output, audience) or from an explicit brief. A choice you would make for any
   similar page is a default, not a decision.
2. **Floor, then ambition.** A mechanical quality floor (contrast, states, responsive, focus, honest content)
   is non-negotiable and checked by `scripts/slopcheck.py` plus a real render. Above the floor, spend
   boldness in one place.
3. **You are not done until you have looked.** Render at the widths it ships at, critique the pictures, fix
   the top problems, look again. Judge pictures, not code.

Files: [references/rules.md](references/rules.md) (every rule, by tier) ·
[references/workflow.md](references/workflow.md) (step detail, examples) ·
[references/review.md](references/review.md) (critique rubric and report format) ·
`scripts/slopcheck.py` (deterministic gate, stdlib Python, no install) ·
`scripts/uiux.py` (stack detection and ui-ux-pro-max data lookups; finds that skill in any agent's folder).

## 0. Route the request (always first)

Decide scope and mode in one line before anything else, and say it: *"Scope: page. Mode: Persuade."*

| Scope | Signals | Run |
|---|---|---|
| **New page** | landing, site, portfolio, one-pager, "build me a page" | Full run, steps 1-10 |
| **App screen** | dashboard, admin, settings, inbox, editor, table views | Full run with Operate rules (see Modes) |
| **Component** | one element: button, card, modal, input, nav, a single section | Steps 1, 3, 6, 7, 8 only; all 8 states required |
| **Refine** | polish, fix spacing, make bolder/quieter, distill (cut to what carries a claim), feels off | Refinement rules below, then 7-8 |
| **Redesign** | restyle, redo, "looks generic" on existing UI | Record before, then full run inside existing stack |
| **Review / audit** | critique, audit, review this UI | Steps 1, 7, 8 only; **do not edit**; report per review.md |

**Modes** (pick from the surface, not the product; a tool's landing page is Persuade):

- **Persuade** (landing, pricing, campaign): design is the product. Full commitment, one strong idea, real
  imagery, one signature motion moment.
- **Operate** (app UI, dashboards, tools): the user finishes a task. Scanability, density, native
  conventions and the real decision on the screen outrank expression. Quiet borders, repeated panels and
  small labels are normal here; gradients, glows, invented numbers and decorative charts are not.
- **Read** (docs, articles, changelogs): comprehension first, then a reading experience worth staying in.
- **Experience** (portfolio, gallery, showcase): the work leads from the first viewport; chrome recedes.

## The run

### 1. Pre-flight and brief

Read the project before asking anything: existing `DESIGN.md` / `PRODUCT.md` / `tokens.css` / Tailwind
theme / `:root` tokens, font loading, motion libraries in `package.json`, framework, and what imagery truly
exists. **An existing design system or brand wins over everything in this skill** except the bans. Report
findings in 3-6 lines with file citations, and what you will preserve. Detect the stack with
`python -I <skill>/scripts/uiux.py --detect-stack <project root>`; on `unknown`, name the stack from the
files or ask, never assume one.

Then settle three facts: **audience**, **the one action** the surface must drive, **tone** as an extreme
(editorial, brutalist, soft, utilitarian, luxury, playful, technical, austere; "clean and modern" is not a
tone). If the user gave them, use them. If not, infer and state them in one sentence so they can redirect;
ask only when a missing fact blocks the work (no product name, no content at all).

### 2. Inventory and argument (pages)

Write 8-12 things that belong to this subject and no competitor: its name and what it means, its place,
numbers, constraint, materials, rituals, printed artefacts, real output. This list is where the idea and
the imagery come from.

Then write the page as **claims with proof**, one line per section. Sections exist only to carry a claim;
delete any section without one. This kills the stock hero-logos-3 features-testimonial-pricing-CTA order.

### 3. Plan the system (before code)

**Pull candidates from data first** (new pages, redesigns, app screens), with 2-5 terms from the inventory
and tone, never private project data:

```bash
python -I <skill>/scripts/uiux.py "<product> <industry> <tone>" --design-system --project-name "<Name>"
python -I <skill>/scripts/uiux.py "<tone> <material>" --domain color     # or typography, style
```

Treat the output as a shortlist, not the answer: it returns category-typical picks (the average this skill
exists to beat), so each palette, font pair and style still passes step 4's generic-default and competitor
tests, and its landing-section order never replaces step 2's argument. Keep its anti-patterns and contrast
notes. An existing design system or `design-system/*/MASTER.md` wins; persist only with the user's yes
(`--persist --output-dir <root>`); `--force` is refused. Spell flags long (`--project-name`, not `-p`): shell guards read `python ... -p` as
inline code. If uiux.py exits 2 (not installed), continue and
say so in the report.

A compact token plan, written down:

- **Colour:** 4-6 named values (OKLCH or hex) as roles: one ground, one ink, one accent, at most one or two
  fields. Accent on the action and at most one other place.
- **Type:** at most two families with roles and a scale of 3-5 sizes (display, heading, body, small). Pick
  faces for this subject, not the default roster.
- **Layout:** one-sentence concept plus an ASCII wireframe of the hero and each section; alignment decided
  (left by default, centre at most one moment).
- **Principles:** 2-3 sentences on what makes this surface unmistakably this subject's.

**Save the context (Impeccable `init`)** so the next run and every other agent start from decisions, not
defaults: when the project has no `PRODUCT.md` / `DESIGN.md`, write them at its root (`PRODUCT.md`:
audience, the one action, tone, inventory, argument, sample content still to replace; `DESIGN.md`: the
token plan, type scale, layout concept, principles, idea sentence, rejected defaults). Update them on a
redesign; on refine, read them and keep to them. Never overwrite one you did not write without saying so.

### 4. Generic-default check and the idea

Hold the plan against [the calibration list](references/rules.md#calibration-the-defaults-models-reach-for).
If any part matches a default you would produce for any similar brief, revise it and say what changed.

For pages, fill this sentence from the inventory before building:

> On this page, **[something only this subject has]** becomes **[the device the layout uses]**.

**Competitor test:** put the nearest real competitor in the sentence. If it still works, the idea belongs to
the category; find another. Optionally give the page **one live thing** made from the idea (a calculator on
the real price, a picker that changes the real product), keyboard-usable, with a no-script fallback.

### 5. Write the words first

Write the copy deck before markup. Headline at most 2 lines at every width (~32 chars is safe at a
confident size). One plain supporting sentence directly under it. One primary action named for what it
does ("Save changes", not "Submit"). Every section the visitor came for delivers full content. Sample
details are allowed where the brief has gaps and must be listed for replacement; **proof is never
invented**: no metrics, customers, logos, quotes or reviews the user did not supply.

### 6. Build it still

Motion off in your head; a page that needs animation to look finished is not finished.

1. **Tokens first** as CSS custom properties (or the project's existing system). Every colour, font,
   space, radius, easing and duration references a token; no raw values mid-file.
2. **Hero exactly as planned**, at desktop and phone width.
3. **Each section from its plan**, neighbours with different compositions, the idea carried into pricing,
   FAQ and footer too.
4. **Imagery** in order: the project's own; generated if a tool exists; real, credited pictures of the
   subject's world; drawn in code from the subject; type and colour alone. Never a placeholder icon, stock
   blob or fake product shot presented as real.
5. **States and semantics:** real links and buttons, every interactive element in all 8 states (default,
   hover, focus-visible, active, disabled, loading, error, success), empty/loading/error states that name
   the cause and the next action, alt text, labels, keyboard order matching visual order.
6. **Polish details** from [rules.md § Polish](references/rules.md#tier-3-polish-details): concentric
   radii, tabular numbers, `text-wrap: balance`, press scale 0.96, exact transition properties, 44px hit
   areas, themed selection/focus/scrollbars.
7. **Look it up, don't guess:** for each tricky component or interaction, query the outcome first, then the
   stack: `uiux.py "error summary validation" --domain ux`, then `uiux.py "<component> <issue>" --stack
   <detected>`. One intent and 2-5 terms per query; retry once narrower; on a miss say no match was found.

**Refine** keeps the incumbent identity, copy, behaviour and everything outside scope. **Redesign** keeps
product truth, content, function and the stack, and replaces the look; never polish a look you were asked
to replace. Never delete files, routes or components without an explicit file list the user approved.

### 7. Gate

```bash
python -I <skill>/scripts/slopcheck.py <files or folder>          # exit 1 = errors to fix
python -I <skill>/scripts/slopcheck.py <path> --json              # machine-readable
```

It covers 19 rules, including FC18 (AI marketing phrasing such as "unlock", "seamless", "elevate" in visible
copy: rewrite it as what the thing does) and FC19 (three cards in a 3-column grid). Fix every `ERROR`.
Treat each `WARN` as wrong unless you can defend it to a designer in one sentence (the
brief asked for it, or it carries real information). Then render the real page in a browser at **1440, 768
and 390 px** (and 320 for components) and check: no horizontal scroll, headlines within 2 lines, body text
16px+ at full ink, contrast 4.5:1 body / 3:1 large, focus visible, nothing overlapping a headline.

### 8. Look and critique

Open the screenshots. Score with [review.md](references/review.md) (hierarchy, specificity, execution,
restraint, states, accessibility, 1-5 each); anything under 3 forces a fix. Fix the top three problems,
render again, look again. Three rounds at most. **If a problem is visible in a screenshot it is real,
whatever the code says.** For app screens and native/mobile UI, also walk ui-ux-pro-max's
`references/pro-rules.md` pre-delivery checklist (path from `uiux.py --where`).

### 9. Motion last

- **Persuade / Experience:** one signature moment, staggered section entrances (60-90ms, 16-32px rise,
  once), feedback on every control.
- **Operate / Read:** feedback on controls and state changes only; no decorative loops.

Transform and opacity (plus filter, clip-path) only; exponential ease-out; 150-300ms for UI feedback;
interruptible transitions for interaction, keyframes for one-off sequences; content visible without
script; every move collapses under `prefers-reduced-motion: reduce`. Render once more after adding it.

### 10. Report

Before saying done, all of these must be true: slopcheck shows 0 errors on the final files; you looked at
every width after the last change; the critique of the last round is written down. Then tell the user in a
few lines: scope and mode, the idea sentence, palette and type picked and why, scores from the last round
and what still falls short, sample content to replace, credits for found images, the data lookups you ran
(or that ui-ux-pro-max was missing), and **any check you did not run, named as not run**.

## Hard bans (no brief earns these back)

- Invented proof: metrics, customer counts, logos, testimonials, activity feeds, "John Doe" data.
- Text that fails contrast; focus outlines removed without a visible replacement; `user-scalable=no`.
- Emoji or Unicode glyphs standing in for icons; gradient-clipped text; eyebrow labels and pill badges
  above headings that repeat the headline; a styled accent word inside a headline.
- Fake chrome: drawn browser bars, traffic-light terminal windows, phone frames around invented screens.
- Horizontal scroll at any width; clickable text wrapping to two lines; layout-property animation.
- Dead navigation and controls that do nothing.

Everything else (gradients, glass, glow, dark themes, cards, bento, monospace, numbered steps) is a
**default to avoid**, allowed only when the brief asks for it or it carries real information, and then
dosed (rules.md gives each dose cap).

## Interop

Deeper single-purpose skills remain available and agree with this one: `impeccable` sub-commands
(`critique`, `audit`, `polish`, `bolder`, `quieter`, `animate`) for a focused pass, `design-taste-frontend`
when its Node scripts are available for direction dealing and the browser inspector, and
`make-interfaces-feel-better` for a detail review, and `ui-ux-pro-max` only through `scripts/uiux.py`
(its own SKILL.md paths break outside a plugin install). Use them as tools inside this run, not as a second
run.
