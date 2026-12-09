"""Tests for slopcheck.py. Run: python -I -m unittest discover -s skills/polish/tests"""
import json
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import slopcheck  # noqa: E402

SLOP_HTML = """<!doctype html><html><head>
<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1">
<style>
h1 { background: linear-gradient(red, blue); -webkit-background-clip: text; }
.eyebrow { text-transform: uppercase; letter-spacing: 0.2em; }
.card { transition: all .3s; backdrop-filter: blur(8px); }
.nav { backdrop-filter: blur(8px); } .modal { backdrop-filter: blur(4px); }
button:focus { outline: none; }
button:active { transform: scale(0.9); }
body { overflow-x: hidden; font-family: Inter, sans-serif; }
h2 { font-family: 'Space Grotesk'; } code { font-family: 'JetBrains Mono'; }
@keyframes float { to { transform: translateY(-4px); } }
</style></head><body>
<h1>Build <em>faster</em> with AI 🚀</h1>
<p>Trusted by 50,000+ teams. 10x faster.</p>
<img src="hero.png">
<span>01.</span><span>02.</span><span>03.</span>
<a>Start →</a><a>Docs →</a><a>More →</a>
<p>John Doe, Acme Inc</p>
</body></html>"""

CLEAN_HTML = """<!doctype html><html><head>
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>
:root { --ink: oklch(22% 0.02 60); }
h1 { font-family: Fraunces, serif; color: var(--ink); text-wrap: balance; }
button { transition: transform 150ms cubic-bezier(.2,0,0,1); }
button:focus-visible { outline: 2px solid var(--ink); }
button:active { transform: scale(0.96); }
@media (prefers-reduced-motion: reduce) { button { transition: none; } }
</style></head><body>
<h1>We bake 40 loaves a day. Then we close.</h1>
<img src="oven.jpg" alt="The oven at 5am">
<button>Book a tasting</button>
</body></html>"""


def run(text: str, name: str = "page.html", *extra: str):
    with tempfile.TemporaryDirectory() as d:
        f = Path(d) / name
        f.write_text(text, encoding="utf-8")
        buf = StringIO()
        with redirect_stdout(buf):
            code = slopcheck.main([str(f), "--json", *extra])
        return code, json.loads(buf.getvalue())


class SlopcheckTests(unittest.TestCase):
    def test_slop_page_trips_every_expected_rule(self):
        code, rep = run(SLOP_HTML)
        rules = {f["rule"] for f in rep["findings"]}
        expected = {"FC01", "FC02", "FC03", "FC04", "FC05", "FC06", "FC07", "FC08", "FC09", "FC10",
                    "FC11", "FC12", "FC13", "FC14", "FC15", "FC16", "FC17"}
        self.assertEqual(expected - rules, set(), f"missing rules: {expected - rules}")
        self.assertEqual(code, 1)

    def test_clean_page_passes(self):
        code, rep = run(CLEAN_HTML)
        self.assertEqual(rep["errors"], 0, rep["findings"])
        self.assertEqual(rep["warnings"], 0, rep["findings"])
        self.assertEqual(code, 0)

    def test_tailwind_classes(self):
        tsx = ('export const B = () => <button className="transition-all outline-none uppercase '
               'tracking-widest active:scale-90 bg-clip-text">Go</button>;')
        _, rep = run(tsx, "B.tsx")
        rules = {f["rule"] for f in rep["findings"]}
        self.assertTrue({"FC01", "FC03", "FC06", "FC09", "FC16"} <= rules, rules)

    def test_strict_fails_on_warnings_only(self):
        warn_only = CLEAN_HTML.replace("Then we close.", "Trusted by 200 bakers.")
        self.assertEqual(run(warn_only)[0], 0)
        self.assertEqual(run(warn_only, "page.html", "--strict")[0], 1)

    def test_ai_phrasing_in_visible_copy_is_flagged(self):
        page = CLEAN_HTML.replace(
            "<button>Book a tasting</button>",
            "<p>Unlock seamless workflows and elevate your team.</p><button>Book a tasting</button>",
        )
        _, rep = run(page)
        hits = [f for f in rep["findings"] if f["rule"] == "FC18"]
        self.assertEqual(len(hits), 1, rep["findings"])
        for word in ("unlock", "seamless", "elevate"):
            self.assertIn(word, hits[0]["message"])

    def test_markup_findings_report_the_real_line_after_a_style_block(self):
        page = ("<html><head>\n<style>\nh1 { color: red; }\np { margin: 0; }\n</style>\n</head><body>\n"
                "<p>plain</p>\n<p>Unlock it ✨</p>\n</body></html>")
        _, rep = run(page)
        lines = {f["rule"]: f["line"] for f in rep["findings"] if f["rule"] in ("FC02", "FC18")}
        self.assertEqual(lines, {"FC02": 8, "FC18": 8})

    def test_ai_phrasing_ignores_code_and_attributes(self):
        tsx = 'const seamless = 1; export const A = () => <a className="elevate" href="/unlock">Read the menu</a>;'
        _, rep = run(tsx, "A.tsx")
        self.assertNotIn("FC18", {f["rule"] for f in rep["findings"]})

    def test_three_card_feature_grid_is_flagged(self):
        grid = ('<div class="grid grid-cols-3"><div class="card">A</div><div class="card">B</div>'
                '<div class="card">C</div></div>')
        _, rep = run(CLEAN_HTML.replace("<button>", grid + "<button>"))
        self.assertIn("FC19", {f["rule"] for f in rep["findings"]})
        _, rep = run(CLEAN_HTML.replace("<button>", '<div class="card">Only one</div><button>'))
        self.assertNotIn("FC19", {f["rule"] for f in rep["findings"]})

    def test_no_ui_files_is_usage_error(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "notes.txt").write_text("hi", encoding="utf-8")
            self.assertEqual(slopcheck.main([d]), 2)


if __name__ == "__main__":
    unittest.main()
