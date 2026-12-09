"""polish slopcheck: deterministic checks for generated-UI tells and floor violations.

Usage:
    python -I slopcheck.py <file-or-folder> [...] [--json] [--strict]

Scans HTML, CSS/SCSS, JS/TS/JSX/TSX, Vue, Svelte and Astro files (skipping node_modules, .git, dist,
build, .next, coverage). Exit 0 when there are no errors, 1 when errors are found (or warnings with
--strict), 2 on usage errors. Stdlib only; reads files, never writes or fetches anything.
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from dataclasses import asdict, dataclass
from pathlib import Path

EXTS = {".html", ".htm", ".css", ".scss", ".sass", ".less", ".js", ".mjs", ".ts", ".jsx", ".tsx",
        ".vue", ".svelte", ".astro"}
MARKUP = EXTS - {".css", ".scss", ".sass", ".less"}
SKIP_DIRS = {"node_modules", ".git", "dist", "build", ".next", "coverage", ".svelte-kit", ".astro",
             ".polish", ".frontend-craft", ".taste-skill", "vendor"}
GENERIC_FONTS = {"serif", "sans-serif", "monospace", "cursive", "fantasy", "system-ui", "ui-sans-serif",
                 "ui-serif", "ui-monospace", "ui-rounded", "-apple-system", "blinkmacsystemfont",
                 "inherit", "initial", "unset", "emoji", "math", "fangsong", "segoe ui", "helvetica neue",
                 "helvetica", "arial", "roboto", "apple color emoji", "segoe ui emoji", "noto color emoji"}

# Unslop: marketing phrasing models default to; visible copy only, never code or attributes.
AI_PHRASES = re.compile(
    r"\b(unlock\w*|seamless(?:ly)?|elevate[sd]?|supercharg\w*|game[- ]chang\w*|revolutioni[sz]\w*|delve\w*|"
    r"leverag\w*|empower\w*|cutting[- ]edge|next[- ]level|effortless(?:ly)?|world[- ]class|unleash\w*|"
    r"harness the power|in today's fast[- ]paced|streamlin\w*|synerg\w*|transform your)\b", re.I)
VISIBLE_TEXT = re.compile(r">([^<>{}]+)<")
GRID_OF_3 = re.compile(r"\b(?:\w+:)?grid-cols-3\b|repeat\(\s*3\s*,")
CARD_CLASS = re.compile(r"""(?:class|className)\s*=\s*["'`{][^"'`]*\bcard\b""")
EMOJI = re.compile("[\U0001F300-\U0001FAFF\U00002600-\U000026FF\U00002700-\U000027BF\U0001F000-\U0001F2FF]")
CSS_BLOCK = re.compile(r"([^{}]+)\{([^{}]*)\}")


@dataclass
class Finding:
    rule: str
    severity: str  # ERROR | WARN
    path: str
    line: int
    message: str


def line_of(text: str, pos: int) -> int:
    return text.count("\n", 0, pos) + 1


def scan_file(path: Path, text: str) -> list[Finding]:
    out: list[Finding] = []
    ext = path.suffix.lower()
    p = str(path)

    def add(rule: str, sev: str, pos: int, msg: str) -> None:
        out.append(Finding(rule, sev, p, line_of(text, pos), msg))

    for m in re.finditer(r"(-webkit-)?background-clip\s*:\s*text|\bbg-clip-text\b", text):
        add("FC01", "ERROR", m.start(), "gradient-clipped text; use weight, size or a solid colour")

    if ext in MARKUP:
        # Blank style/script blocks to same-length spaces so positions (and line numbers) match `text`.
        body = re.sub(r"<style\b.*?</style>|<script\b.*?</script>", lambda m: re.sub(r"[^\n]", " ", m.group()),
                      text, flags=re.S | re.I) if ext in {".html", ".htm"} else text
        for m in EMOJI.finditer(body):
            add("FC02", "ERROR", m.start(), f"emoji/glyph {m.group()!r} used in UI; use a real icon or none")

    for m in re.finditer(r"transition\s*:\s*all\b|\btransition-all\b", text):
        add("FC03", "ERROR", m.start(), "transition: all; list the exact properties")

    for m in re.finditer(r"\b(?:John|Jane) Doe\b|lorem ipsum|\bAcme (?:Inc|Corp|Co)\b|\b(?:john|jane)doe@",
                         text, re.I):
        add("FC04", "ERROR", m.start(), f"fake placeholder data {m.group()!r}; leave empty or use an honest placeholder")

    for m in re.finditer(r"trusted by\s+[\d,.]+|\b[\d,.]+\s*[kKmM]?\+\s*(?:teams|users|customers|companies|"
                         r"developers|businesses|brands)\b|\b\d+(?:\.\d+)?x faster\b|"
                         r"\b\d{2,3}%\s+(?:faster|more|less|increase|growth|boost)\b", text, re.I):
        add("FC05", "WARN", m.start(), f"proof claim {m.group()!r}; must be real and supplied by the user")

    for m in CSS_BLOCK.finditer(text):
        sel, decl = m.group(1), m.group(2)
        if re.search(r"text-transform\s*:\s*uppercase", decl):
            ls = re.search(r"letter-spacing\s*:\s*(\d*\.?\d+)(em|rem)", decl)
            if ls and float(ls.group(1)) >= 0.08:
                add("FC06", "WARN", m.start(2), "tracked-out uppercase label; sentence case at a readable size")
        if re.search(r"(^|[\s,>])(html|body)\b", sel) and re.search(r"overflow-x\s*:\s*hidden", decl):
            add("FC17", "WARN", m.start(2), "overflow-x: hidden on html/body hides overflow bugs; fix the element")
        if re.search(r":active", sel):
            sc = re.search(r"scale\(\s*(0?\.\d+)\s*\)", decl)
            if sc and float(sc.group(1)) < 0.95:
                add("FC16", "WARN", m.start(2), f"press scale {sc.group(1)} < 0.95; use 0.96")
    for m in re.finditer(r"""(?:class|className)\s*=\s*["'`{][^"'`]*""", text):
        cls = m.group()
        if re.search(r"\buppercase\b", cls) and re.search(r"\btracking-(?:wide|wider|widest|\[)", cls):
            add("FC06", "WARN", m.start(), "tracked-out uppercase label; sentence case at a readable size")
        sc = re.search(r"\bactive:scale-(\d+)\b", cls)
        if sc and int(sc.group(1)) < 95:
            add("FC16", "WARN", m.start(), f"press scale {sc.group(1)} < 95; use 96")

    if ext in MARKUP:
        for m in re.finditer(r"<h[1-6]\b[^>]*>[^<]{0,120}<(?:em|i)\b", text, re.I):
            add("FC08", "WARN", m.start(), "styled accent word inside a heading; let the words carry emphasis")

    if re.search(r"outline\s*:\s*(?:none|0)\b|\boutline-none\b", text) and not re.search(
            r":focus-visible|focus-visible:", text):
        m = re.search(r"outline\s*:\s*(?:none|0)\b|\boutline-none\b", text)
        add("FC09", "ERROR", m.start(), "focus outline removed with no :focus-visible replacement")

    if ext in MARKUP:
        nums = list(re.finditer(r">\s*\(?0[1-9]\)?\s*(?:[<./·]|&middot;)", text))
        if len(nums) >= 3:
            add("FC11", "WARN", nums[0].start(), f"{len(nums)} index markers (01/02/03); only for a real sequence")

    for m in re.finditer(r"user-scalable\s*=\s*(?:no|0)|maximum-scale\s*=\s*1(?:\.0)?\b", text, re.I):
        add("FC13", "ERROR", m.start(), "zoom disabled in viewport meta")

    if ext in MARKUP:
        for m in re.finditer(r"<(?:img|Image)\b(?![^>]*\balt\s*=)[^>]*>", text):
            add("FC14", "ERROR", m.start(), "image without alt")
        arrows = list(re.finditer(r"→|↗|&rarr;|&nearr;", text))
        if len(arrows) >= 3:
            add("FC15", "WARN", arrows[0].start(), f"{len(arrows)} decorative arrows; keep one where direction matters")
        phrases = [(seg.start(1) + m.start(), m.group().lower())
                   for seg in VISIBLE_TEXT.finditer(body) for m in AI_PHRASES.finditer(seg.group(1))]
        if phrases:
            words = ", ".join(dict.fromkeys(w for _, w in phrases))
            add("FC18", "WARN", phrases[0][0], f"AI marketing phrasing ({words}); say what it does in plain words")
        cards = list(CARD_CLASS.finditer(text))
        if len(cards) >= 3 and GRID_OF_3.search(text):
            add("FC19", "WARN", cards[0].start(), f"{len(cards)} cards in a 3-column grid; the stock feature row, "
                "give each claim its own composition")
    return out


def scan_global(files: dict[Path, str]) -> list[Finding]:
    out: list[Finding] = []
    joined = "\n".join(files.values())
    glass = [(p, m) for p, t in files.items() for m in re.finditer(r"backdrop-filter\s*:|\bbackdrop-blur", t)]
    if len(glass) > 2:
        p, m = glass[0]
        out.append(Finding("FC07", "WARN", str(p), line_of(files[p], m.start()),
                           f"glass/backdrop blur used {len(glass)} times; cap at 1-2 elements"))
    moves = [(p, m) for p, t in files.items()
             for m in re.finditer(r"@keyframes|animation\s*:|transition\s*:|\banimate-[a-z]", t)]
    if moves and not re.search(r"prefers-reduced-motion|motion-reduce:|motion-safe:", joined):
        p, m = moves[0]
        out.append(Finding("FC10", "ERROR", str(p), line_of(files[p], m.start()),
                           "motion with no prefers-reduced-motion fallback anywhere"))
    fams: dict[str, tuple[Path, int]] = {}
    for p, t in files.items():
        for m in re.finditer(r"font-family\s*:\s*([^;}\n]+)", t):
            first = m.group(1).split(",")[0].strip().strip("'\"").lower()
            if first and not first.startswith("var(") and first not in GENERIC_FONTS:
                fams.setdefault(first, (p, m.start()))
    if len(fams) > 2:
        p, pos = next(iter(fams.values()))
        out.append(Finding("FC12", "WARN", str(p), line_of(files[p], pos),
                           f"{len(fams)} font families ({', '.join(sorted(fams))}); two is the limit"))
    return out


def collect(targets: list[str]) -> dict[Path, str]:
    files: dict[Path, str] = {}
    for t in targets:
        root = Path(t)
        paths = [root] if root.is_file() else [
            f for f in root.rglob("*") if f.is_file() and not (set(f.parts) & SKIP_DIRS)]
        for f in paths:
            if f.suffix.lower() in EXTS:
                try:
                    files[f] = f.read_text(encoding="utf-8", errors="replace")
                except OSError as e:
                    print(f"slopcheck: cannot read {f}: {e}", file=sys.stderr)
    return files


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="polish deterministic UI checks")
    ap.add_argument("targets", nargs="+")
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--strict", action="store_true", help="exit 1 on warnings too")
    a = ap.parse_args(argv)
    files = collect(a.targets)
    if not files:
        print("slopcheck: no UI files found under the given paths", file=sys.stderr)
        return 2
    raw = [f for p, t in files.items() for f in scan_file(p, t)] + scan_global(files)
    findings = list({(f.rule, f.path, f.line): f for f in raw}.values())  # one row per rule per line
    findings.sort(key=lambda f: (f.severity != "ERROR", f.path, f.line))
    errors = sum(f.severity == "ERROR" for f in findings)
    warns = len(findings) - errors
    if a.json:
        print(json.dumps({"files": len(files), "errors": errors, "warnings": warns,
                          "findings": [asdict(f) for f in findings]}, indent=2))
    else:
        for f in findings:
            print(f"{f.severity:5} {f.rule}  {f.path}:{f.line}  {f.message}")
        print(f"slopcheck: {len(files)} files, {errors} errors, {warns} warnings")
    return 1 if errors or (a.strict and warns) else 0


if __name__ == "__main__":
    sys.exit(main())
