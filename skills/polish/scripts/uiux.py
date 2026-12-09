"""Bridge from polish to an installed ui-ux-pro-max skill (searchable palettes, font pairings, styles,
UX guidelines and stack rules). Stdlib only.

Usage:
  python -I uiux.py --where                  print the ui-ux-pro-max folder in use
  python -I uiux.py --detect-stack [DIR]     print the stack slug for DIR (default: current folder)
  python -I uiux.py <search.py arguments>    run its search, e.g. "bakery editorial" --design-system

Exit 2 when ui-ux-pro-max is not installed, or when --force is passed: overwriting a persisted
MASTER.md needs the user's explicit go-ahead, so run its search.py directly after they give it.
"""
from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

ENV_DIR = "UIUX_PRO_MAX_DIR"
SKILL = "ui-ux-pro-max"
# Every agent's global skills folder that `gh skill install` and `npx skills add` write to.
ROOTS = (
    ".claude/skills",
    ".agents/skills",
    ".codex/skills",
    ".gemini/skills",
    ".gemini/antigravity/skills",
    ".copilot/skills",
    ".qwen/skills",
)
REFUSED = ("--force",)
# First match wins: frameworks before the libraries they are built on.
JS_STACKS = (
    ("react-native", "react-native"),
    ("@nuxt/ui", "nuxt-ui"),
    ("nuxt", "nuxtjs"),
    ("next", "nextjs"),
    ("astro", "astro"),
    ("@sveltejs/kit", "svelte"),
    ("svelte", "svelte"),
    ("@angular/core", "angular"),
    ("vue", "vue"),
    ("react", "react"),
    ("tailwindcss", "html-tailwind"),
)
DOTNET_STACKS = (("Avalonia", "avalonia"), ("Uno.", "uno"), ("WinUI", "winui"), ("UseWPF", "wpf"))


def locate(home: Path | None = None) -> Path | None:
    """The first installed ui-ux-pro-max folder that has its search script, or None."""
    home = Path(home) if home else Path.home()
    env = os.environ.get(ENV_DIR)
    candidates = ([Path(env)] if env else []) + [home / root / SKILL for root in ROOTS]
    for cand in candidates:
        if (cand / "scripts" / "search.py").is_file():
            return cand
    return None


def _js_deps(folder: Path) -> set[str]:
    try:
        pkg = json.loads((folder / "package.json").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return set()
    deps: set[str] = set()
    for key in ("dependencies", "devDependencies", "peerDependencies"):
        section = pkg.get(key)
        if isinstance(section, dict):
            deps.update(section)
    return deps


def _read(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8", errors="ignore")
    except OSError:
        return ""


def detect_stack(folder: Path) -> str | None:
    """ui-ux-pro-max stack slug for a project folder, or None when nothing is detectable."""
    folder = Path(folder)
    deps = _js_deps(folder)
    for dep, slug in JS_STACKS:
        if dep in deps:
            return slug
    if (folder / "pubspec.yaml").is_file():
        return "flutter"
    if (folder / "Package.swift").is_file() or any(folder.glob("*.xcodeproj")):
        return "swiftui"
    if "laravel/framework" in _read(folder / "composer.json"):
        return "laravel"
    gradle = _read(folder / "app" / "build.gradle.kts") + _read(folder / "build.gradle.kts")
    if "compose" in gradle.lower():
        return "jetpack-compose"
    for proj in folder.glob("*.csproj"):
        text = _read(proj)
        for marker, slug in DOTNET_STACKS:
            if marker in text:
                return slug
    return None


def run(args: list[str], home: Path | None = None, runner=subprocess.call) -> int:
    """Run ui-ux-pro-max's search.py with args; returns its exit code (2 when absent or refused)."""
    refused = [a for a in args if a in REFUSED]
    if refused:
        sys.stderr.write(
            f"uiux: {refused[0]} overwrites a persisted design system; get the user's explicit go-ahead, "
            "then run ui-ux-pro-max's search.py directly\n"
        )
        return 2
    skill = locate(home)
    if skill is None:
        sys.stderr.write(
            f"uiux: {SKILL} is not installed (looked in {ENV_DIR} and ~/" + ", ~/".join(ROOTS) + "). "
            "Install: gh skill install nextlevelbuilder/ui-ux-pro-max-skill .claude/skills/ui-ux-pro-max. "
            "Continue polish without data lookups and say so in the report.\n"
        )
        return 2
    # No -I here: search.py imports its sibling core.py from its own folder.
    return runner([sys.executable, str(skill / "scripts" / "search.py"), *args])


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv[1:] if argv is None else argv)
    if not args or args[0] in ("-h", "--help"):
        print(__doc__)
        return 0 if args else 2
    if args[0] == "--where":
        skill = locate()
        print(skill if skill else f"{SKILL} not installed")
        return 0 if skill else 2
    if args[0] == "--detect-stack":
        stack = detect_stack(Path(args[1]) if len(args) > 1 else Path.cwd())
        print(stack or "unknown")
        return 0
    return run(args)


if __name__ == "__main__":
    sys.exit(main())
