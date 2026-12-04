# frontend-craft workflow detail

Templates for each step of the run. Copy the shape, fill it with the real project.

## Step 0-1: route and pre-flight

```text
Scope: page · Mode: Persuade
Pre-flight:
· Framework: Next.js 15 app router (package.json L12)
· Tokens: Tailwind v4 @theme in app/globals.css L3-41 (8 colours, 2 fonts)
· Fonts: Fraunces + Inter via next/font (app/layout.tsx L4)
· Motion: framer-motion 11 installed, used in 2 components
· Imagery: 6 product photos in public/img; no team photos
Preserving: tokens, fonts, motion library. Introducing: section plan, states, polish.
Brief: audience = small bakery owners · action = book a tasting · tone = warm editorial (inferred, redirect me if wrong)
```

## Step 2: inventory and argument

```text
Inventory: name "Seven Doors" = the 7 doors of Rua das Flores · oven lit at 5am · 40 loaves a day,
then closed · stone-milled rye from one farm · blue azulejo tiles on the shop front · paper bag stamp ·
Saturday queue round the corner · 1931 building

Argument:
hero      | We bake 40 loaves a day, then close     | the oven at 5am, the queue
bread     | Rye milled on stone from one farm       | the farm, the mill, 4 loaves with prices
visit     | Find the seventh door on Rua das Flores | map, hours, the queue rule
footer    | (name returns, address, hours)
```

## Step 3: the plan

```text
Colour: ground oklch(96% 0.01 85) "flour" · ink oklch(22% 0.02 60) "crust" ·
        accent oklch(55% 0.12 250) "azulejo" · field oklch(88% 0.04 250) "tile wash"
Type:   Fraunces (display, 2 sizes) + Source Serif 4 (body 18px/1.55); scale 72 / 40 / 18 / 14
Layout: left-aligned; hero = headline over a full-bleed oven photo cropped to the fire;
        bread = 4 loaves as a price list set like the paper bag stamp, not cards
  +-------------------------------+
  | Seven Doors        Visit  Bread|
  | WE BAKE 40 LOAVES             |
  | [ oven photo, full bleed ]    |
  +-------------------------------+
Principles: the tile blue is the only colour that is not bread; numbers are the real counts.
```

## Step 4: the idea sentence

Good: "On this page, **the seven doors of Rua das Flores** become **the navigation: each section is a door**."
Fails the competitor test: "On this page, **a loaf of bread** becomes **the hero image**." (any bakery)

## Step 5: copy deck

```text
H1 (2 lines max): We bake 40 loaves a day. Then we close.
Support: Stone-milled rye from one farm in Alentejo, baked from 5am at the seventh door on Rua das Flores.
Primary action: Book a tasting
Sample content to confirm: loaf prices (4), opening hours, tasting slots
```

## Step 7: gate commands

```bash
python -I <skill>/scripts/slopcheck.py src/ --json > .frontend-craft/slop.json
python -I <skill>/scripts/slopcheck.py src/app/page.tsx      # human table
```

Then render 1440 / 768 / 390 in the browser tool available (built-in browser pane, Playwright, Chrome)
and save screenshots to `.frontend-craft/shots/`.

## Step 10: report template

```text
Scope page · Mode Persuade · Idea: the seven doors become the navigation
Palette: flour / crust / azulejo (from the shop's tiles) · Type: Fraunces + Source Serif 4
Last critique: H4 S5 E4 R4 St4 A5 · Still short: map section is thin on phones
slopcheck: 0 errors, 1 warn (FC06 uppercase hours label, kept: it copies the shop's painted sign)
Rendered: 1440, 768, 390 after last change · States walked: nav, booking form (8 states)
Replace before launch: loaf prices, hours, tasting slots
Not verified: Safari rendering (no Safari available)
```

## Redesign: before and after

1. Render and screenshot the current UI into `.frontend-craft/before/`; run slopcheck and keep the counts.
2. Keep stack, routes, data, forms, brand assets. Order of change: type -> colour -> frame and rhythm ->
   states -> stock components replaced.
3. Render into `.frontend-craft/after/`; report both sets of numbers side by side and click through every
   link and form that worked before.
