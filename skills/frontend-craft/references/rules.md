# frontend-craft rules

Four tiers. **Tier 1** never moves. **Tier 2** is a default to avoid: the brief's own words, or real
information the element carries, can earn it back, and then only at its dose cap. **Tier 3** is the polish
floor. **Tier 4** is the system (type, colour, space, motion, copy) that sits above the floor.

`slopcheck.py` ids are in brackets where a rule is checked mechanically.

## Tier 1: hard bans

| Ban | Instead |
|---|---|
| Invented proof: metrics, "trusted by N teams", customer logos, testimonials, ratings, deltas, activity feeds [FC05] | Real numbers from the user, a labelled placeholder ("metric to confirm"), or a different section |
| Fake data in fields and tables: John Doe, Jane Doe, Acme, lorem ipsum, johndoe@ [FC04] | Empty, or honest placeholders: "Your name", "email@example.com" |
| Body text below 4.5:1, large text below 3:1, grey text on coloured grounds | Full ink for running text; tint secondary text from the ground's hue |
| `outline: none` without a visible `:focus-visible` replacement [FC09] | A 2px ring at 3:1 contrast, shown instantly |
| `user-scalable=no`, `maximum-scale=1` [FC13] | Let people zoom |
| Emoji or Unicode glyphs as icons or decoration [FC02] | One real icon set (or authored SVG) in one stroke weight, or no mark |
| Gradient-clipped text [FC01] | Weight, size or colour carries emphasis |
| Eyebrow label or pill badge above a heading that restates it | Put the fact in the heading or the first sentence |
| A styled accent word inside a headline (italic, other colour, serif) [FC08] | One face, one colour; the words carry the emphasis |
| Drawn browser bars, traffic-light terminals, phone frames around invented screens | Real screenshots, or the real interface built in HTML |
| Horizontal scroll at any width; `overflow-x: hidden` on html/body masking it [FC17] | Fix the overflowing element; `overflow-x: clip` only as a last guard |
| Animating `width`, `height`, `top`, `left`, `margin`; `transition: all` [FC03] | `transform`, `opacity`, `filter`, `clip-path`; exact property lists |
| Motion without a `prefers-reduced-motion` fallback [FC10] | Collapse travel to an opacity change of 150ms or less |
| Images without `alt` [FC14] | Meaningful alt, or `alt=""` for decoration |
| Dead navigation, buttons that do nothing, fake payment forms | Real destination, a visible "coming soon", or remove it |

## Tier 2: defaults to avoid (earned only by the brief or real information)

| Default | Why it reads as generated | Dose cap when earned |
|---|---|---|
| Decorative gradients (backgrounds, buttons, blobs, orbs) | Most over-represented treatment in training data | One, with a written reason; a scrim under text on a photo is always fine |
| Glass / backdrop blur [FC07] | Flattens every surface into one frosted layer | 1-2 elements |
| Glow, coloured halos, zero-offset coloured shadows | Attention amplifier applied to everything amplifies nothing | 1-2 focal elements |
| Soft shadow under every card | Everything floats, so elevation means nothing | Only on what truly floats: menus, dialogs, popovers |
| Identical icon-topped feature cards, card grids as page structure, nested cards | The lazy container | Never nested; vary by content weight |
| Bento mosaic | The default "app-like" landing layout | Only when content truly has different sizes |
| Big number + small label + stats + accent hero | The hero-metric template | Only when the number is real and is the point |
| Tracked-out ALL-CAPS labels, monospace for non-code text [FC06] | "Technical" costume | Monospace only for code, data, measurement |
| Numbered markers 01 / 02 / 03 [FC11] | Generated-editorial tell | Only for a real sequence; prefer a real `<ol>` |
| Hairline rules, crop marks, background grids as decoration | Texture without intent | Structural lines are fine: tables, inputs, real dividers |
| `→` / `↗` on every button and link [FC15] | Stops pointing anywhere | The one action that truly benefits from direction |
| Dark theme because "tech", light because "content" | Picked by category, not by use scene | Pick from who uses it, where, under what light |
| Pill shapes everywhere, one radius on everything | Radius as decoration | A small radius set applied by hierarchy |
| Three pricing columns with the middle "Most popular" | Shape forced on any pricing | As many tiers as exist; highlight only with a reason |
| Fade-and-rise on every section, floating/pulsing loops | Motion as wallpaper | One authored moment; loops only for real live state |
| Colored left stripe on cards and callouts | Cheapest "designed" look | Only when it marks a real state |
| More than two font families [FC12] | No typographic decision | Two, clearly distinct |

### Calibration: the defaults models reach for

Check every plan against these clusters. Each is legitimate for some briefs, but they appear regardless of
subject, so on a free axis they are defaults, not choices:

1. Warm cream ground (~#F4F1EA) + high-contrast serif + terracotta/clay accent (~#D97757).
2. Near-black ground + one acid-green, vermilion, violet or indigo accent.
3. Broadsheet: hairline rules, zero radius, dense newspaper columns.
4. SaaS card kit: identical rounded cards, one radius, `rgba(0,0,0,.1)` shadow, gradient washes.
5. Template chrome: eyebrow above every heading, "A · B · C" meta strings, "WORD — fragment" labels,
   #0B0B0B/#111 tinted black, monospace data labels, `→` on links.
6. Default roster fonts without a reason: Inter, Geist, Space Grotesk, Geist Mono, JetBrains Mono.
7. Hero, subtitle, 2 CTAs, screenshot, 3 features, testimonials, FAQ, CTA, 4-column footer, in that order.
8. Dashboard shell: sidebar, top bar, four stat cards with green deltas, a chart, a table.

## Tier 3: polish details

- **Concentric radius:** outer radius = inner radius + padding.
- **Optical alignment** over geometric: nudge play icons, arrows and icon+text buttons by eye.
- **Shadows for elevation, borders for structure;** layered transparent shadows with a real offset.
- **Tabular numbers** (`font-variant-numeric: tabular-nums`) on anything that updates or aligns.
- **Text wrapping:** `text-wrap: balance` on headings, `text-wrap: pretty` on body.
- **Press feedback:** `scale(0.96)` on active, never below 0.95 [FC16].
- **Hit areas:** 44x44px on touch, 40x40px minimum on dense desktop; extend with a pseudo-element.
- **Icons:** `currentColor`, one library, stroke matched to text weight (1.5px beside 400, 2px beside 600),
  outline by default, fill for active.
- **Image edges:** 1px outline at 10% black (light) or 10% white (dark), never a tinted neutral.
- **Browser surfaces themed:** `::selection`, caret, scrollbars, focus ring, underline offset.
- **`will-change`** only for transform/opacity/filter and only after a measured first-frame stutter.
- **Responsive non-negotiables:** grid tracks with images use `minmax(0, 1fr)`; long display words wrap
  with `overflow-wrap: anywhere; min-width: 0`; section heads collapse to one column on phones; body text
  16px+ on mobile; `<meta name="viewport" content="width=device-width, initial-scale=1">`.

## Tier 4: the system

### Type
- Two or three sizes do the visible work; five is the ceiling. Display tracking -0.02 to -0.05em, leading
  0.85-1.05; display no larger than ~6rem unless the brief is poster-like.
- Body 16-20px, leading 1.45-1.6, measure 45-75 characters (serif can run slightly longer with more lead).
- One family is normal, two the limit; if two, make them clearly distinct.
- Headings roman (upright); italic only for emphasis inside running text.
- Self-host or properly load a face that fits the subject; the closest system font is a fallback, not a
  design.

### Colour
- One ground, one ink, one accent; up to two fields. Accent on the action and at most one other thing.
- Declare as tokens; prefer OKLCH for building scales; never improvise raw values mid-file.
- Separate surfaces with a tone step, not a line or shadow. A whole section may change field colour.
- Check contrast on the real pairs, including text on images (use a scrim).

### Space and layout
- One grid, one pair of equal outer margins at every width. Asymmetry lives inside the grid.
- Section gaps clearly larger than any gap inside a section (120-240px desktop for pages).
- Neighbouring sections never share a composition. No near-empty screen; one deliberate rest per page.
- Every section the visitor came for opens with a heading; the first screen has the page's `h1`.

### Motion
- Persuade/Experience: one signature move, staggered entrances (60-90ms, rise 16-32px, once), control
  feedback, optionally one moving picture. Operate/Read: feedback only.
- 150-300ms for UI feedback, exponential ease-out (`cubic-bezier(0.2, 0, 0, 1)`), never browser `ease` or
  bounce on UI state. Interruptible transitions for interaction; keyframes for one-off sequences.
- Content is visible without script and without motion; reduced motion keeps content, drops travel.
- Motion is never the only feedback: every animated state change also has a static cue.

### Copy
- Written from the user's side, plain verbs, sentence case, active voice.
- Buttons name what happens; one action keeps one name through the flow ("Publish" -> "Published").
- Errors say what happened and how to fix it, in the interface's voice, without apology.
- Empty states explain why and give the one action that fills them.
- No filler adjectives (seamless, powerful, revolutionary, unlock, elevate), no em-dash flourish chains.

### App screens (Operate)
- Build around the decision the user makes on this screen; the deciding field comes early.
- Charts carry their question in the title ("Failed jobs per hour, last 24h"); a sentence beats a chart
  that answers nothing.
- Table columns come from the decision, not the component; row menus hold only actions that exist.
- First run, filtered-to-nothing, permission-denied and error are four different states.

### Components
- All 8 states: default, hover, focus-visible, active, disabled, loading, error, success.
- Match the surrounding system's tokens; never introduce a second styling system for one fix.
