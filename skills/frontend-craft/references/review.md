# frontend-craft review

Use for step 8 (self-critique) and for review/audit requests. A review **does not edit**.

## 1. Look properly

- Render the real surface at 1440, 768 and 390 px (320 for components). Screenshot every width.
- Walk every state: hover, focus (keyboard only), active, disabled, loading, empty, error, success.
- Replay motion slowly (browser Animations panel at 10%); what feels off slowed down is wrong at speed.
- Read the copy as a stranger for five seconds: can you say what this is and what to do?
- Run `python -I <skill>/scripts/slopcheck.py <path>` and include its counts.

## 2. Score (1-5 each; under 3 forces a fix before shipping)

| Axis | 5 looks like | 1 looks like |
|---|---|---|
| **Hierarchy** | One dominant thing per screen; the eye path is obvious | Everything the same weight |
| **Specificity** | Could only be this subject; passes the competitor test | Swap the logo and it is any product |
| **Execution** | Tokens, spacing rhythm, type scale and radii are consistent | Values drift, cancelled CSS, misaligned edges |
| **Restraint** | Boldness spent in one place; nothing decorative survives without a reason | Glow, gradient, cards and motion everywhere |
| **States** | Every control has all its states; empty/error states direct the user | Only the happy path exists |
| **Accessibility** | Contrast, focus, keyboard, labels, reduced motion, zoom all pass | Fails any Tier 1 a11y ban |

Stamp the six scores in your report: `H4 S3 E5 R4 St3 A5`.

## 3. Findings format

Group by principle. One table per group; consolidate a systemic issue into one row listing every location.

| Severity | Location | Before | After | Why |
|---|---|---|---|---|
| HIGH | `src/Hero.tsx:24` | `background-clip: text` on h1 | Solid ink, weight 700 | Gradient text is a Tier 1 ban and fails contrast at the light end |

- **HIGH:** inaccessible, misleading, unreadable, broken, or a Tier 1 ban.
- **MEDIUM:** noticeable usability or consistency problem, or an unearned Tier 2 default.
- **LOW:** isolated polish (Tier 3); only in full reviews.

Cite `path:line` when source exists, else the screen and element. Never pad to a count.

## 4. Considered but rejected

List 2-5 real candidates you chose not to change and why (e.g. "card shadow kept: it matches the shared
surface token; changing one card breaks consistency"). Do not invent filler.

## 5. Verification and verdict

- List exactly what you ran and saw (widths rendered, states walked, slopcheck counts).
- Name every check you did not run as **Not verified**, with what remains.
- Verdict: **Block** if any HIGH remains · **Needs changes** if only MEDIUM/LOW · **Approve** when nothing
  actionable remains.

## 6. Self-critique loop (when building)

Score, fix the top three problems, render again, look again. At most three rounds. Write the last round's
scores and remaining shortfalls into the final report.
