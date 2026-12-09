"""Tests for uiux.py. Run: python -I -m unittest discover -s skills/polish/tests"""
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import uiux  # noqa: E402


def _project(files: dict) -> Path:
    root = Path(tempfile.mkdtemp(prefix="uiux-"))
    for rel, text in files.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
    return root


def _pkg(**deps) -> str:
    return json.dumps({"dependencies": deps})


class DetectStackTest(unittest.TestCase):
    def test_framework_wins_over_its_base_library(self):
        self.assertEqual(uiux.detect_stack(_project({"package.json": _pkg(react="19", next="16")})), "nextjs")
        self.assertEqual(uiux.detect_stack(_project({"package.json": _pkg(vue="3", nuxt="4")})), "nuxtjs")
        self.assertEqual(
            uiux.detect_stack(_project({"package.json": _pkg(nuxt="4", **{"@nuxt/ui": "3"})})), "nuxt-ui"
        )
        self.assertEqual(
            uiux.detect_stack(_project({"package.json": _pkg(react="19", **{"react-native": "0.80"})})),
            "react-native",
        )

    def test_dev_dependencies_count(self):
        pkg = json.dumps({"devDependencies": {"@sveltejs/kit": "2"}})
        self.assertEqual(uiux.detect_stack(_project({"package.json": pkg})), "svelte")

    def test_plain_tailwind_is_html_tailwind(self):
        self.assertEqual(uiux.detect_stack(_project({"package.json": _pkg(tailwindcss="4")})), "html-tailwind")

    def test_native_markers(self):
        self.assertEqual(uiux.detect_stack(_project({"pubspec.yaml": "name: app"})), "flutter")
        self.assertEqual(uiux.detect_stack(_project({"Package.swift": "// swift"})), "swiftui")
        self.assertEqual(
            uiux.detect_stack(_project({"composer.json": '{"require": {"laravel/framework": "^12"}}'})), "laravel"
        )
        self.assertEqual(
            uiux.detect_stack(_project({"app/build.gradle.kts": "buildFeatures { compose = true }"})),
            "jetpack-compose",
        )
        self.assertEqual(
            uiux.detect_stack(_project({"App.csproj": '<PackageReference Include="Avalonia" />'})), "avalonia"
        )

    def test_unknown_and_broken_package_json(self):
        self.assertIsNone(uiux.detect_stack(_project({"README.md": "# hi"})))
        self.assertIsNone(uiux.detect_stack(_project({"package.json": "{not json"})))


class LocateAndRunTest(unittest.TestCase):
    def setUp(self):
        self.home = Path(tempfile.mkdtemp(prefix="uiux-home-"))
        env = {k: v for k, v in os.environ.items() if k != uiux.ENV_DIR}
        patcher = mock.patch.dict(os.environ, env, clear=True)
        patcher.start()
        self.addCleanup(patcher.stop)

    def _install(self, root: str) -> Path:
        skill = self.home / root / uiux.SKILL
        (skill / "scripts").mkdir(parents=True)
        (skill / "scripts" / "search.py").write_text("", encoding="utf-8")
        return skill

    def test_missing_install_returns_2_and_runs_nothing(self):
        calls = []
        self.assertEqual(uiux.run(["bakery"], home=self.home, runner=calls.append), 2)
        self.assertEqual(calls, [])

    def test_finds_install_in_any_agent_folder(self):
        skill = self._install(".gemini/antigravity/skills")
        self.assertEqual(uiux.locate(self.home), skill)

    def test_claude_folder_preferred_over_others(self):
        self._install(".agents/skills")
        claude = self._install(".claude/skills")
        self.assertEqual(uiux.locate(self.home), claude)

    def test_env_override_wins(self):
        self._install(".claude/skills")
        custom = Path(tempfile.mkdtemp(prefix="uiux-env-"))
        (custom / "scripts").mkdir()
        (custom / "scripts" / "search.py").write_text("", encoding="utf-8")
        with mock.patch.dict(os.environ, {uiux.ENV_DIR: str(custom)}):
            self.assertEqual(uiux.locate(self.home), custom)

    def test_run_forwards_arguments_without_isolation_flag(self):
        skill = self._install(".claude/skills")
        seen = []
        code = uiux.run(["bakery editorial", "--design-system"], home=self.home, runner=lambda a: seen.append(a) or 0)
        self.assertEqual(code, 0)
        self.assertEqual(seen, [[sys.executable, str(skill / "scripts" / "search.py"), "bakery editorial", "--design-system"]])

    def test_force_is_refused_before_anything_runs(self):
        self._install(".claude/skills")
        calls = []
        self.assertEqual(uiux.run(["x", "--persist", "--force"], home=self.home, runner=calls.append), 2)
        self.assertEqual(calls, [])


if __name__ == "__main__":
    unittest.main()
