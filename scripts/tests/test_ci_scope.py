"""scripts/ci-scope.py のテスト。実行: python3 -m unittest discover -s scripts/tests"""
import contextlib
import importlib.util
import io
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("ci_scope", HERE.parent / "ci-scope.py")
cs = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(cs)

ALL, SPEC_ONLY, NONE = (True, True), (False, True), (False, False)


class Classify(unittest.TestCase):
    def test_each_file(self):
        for expected, files in {
            ALL: ["src/main.rs", "Cargo.toml", "assets/params.json", "assets/credits.md", ".claude/project.env",
                  ".github/workflows/ci.yml", "scripts/spec-lint.py", "docs/ui/design.json", "docs/ui/html/note.md",
                  "docs/ui/pending.json", "docs/data.csv"],
            SPEC_ONLY: ["docs/spec.md", "docs/milestones.md", "docs/test-plans/M1.md", "docs/test-plans/M1.tsv",
                        "docs/changes/CR-001-jump.md", "docs/ui/README.md"],
            NONE: ["README.md", "CLAUDE.md", "docs/PROCESS.md", "docs/releases.md", "docs/decisions/0001-stack.md",
                   ".claude/skills/resume/SKILL.md", "docs/日本語.md"],
        }.items():
            for f in files:
                with self.subTest(f):
                    self.assertEqual(cs.classify([f]), expected)

    def test_strongest_wins(self):
        self.assertEqual(cs.classify(["README.md", "docs/spec.md"]), SPEC_ONLY)
        self.assertEqual(cs.classify(["README.md", "docs/spec.md", "src/a.rs"]), ALL)

    def test_no_change_runs_all(self):
        self.assertEqual(cs.classify([]), ALL)


class Git(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(tmp.name)
        self.git("init", "-q", "-b", "main")
        Path("src").mkdir()
        Path("src/note.md").write_text("メモ\n" * 20, encoding="utf-8")
        self.commit()
        self.git("checkout", "-qb", "work")

    def git(self, *args):
        subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *args], check=True, capture_output=True)

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-qm", "x")

    def out(self, base):
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf), contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(cs.main([base]), 0)
        return buf.getvalue()

    def test_doc_only_ignores_changes_on_base(self):
        Path("日本語 メモ.md").write_text("a", encoding="utf-8")
        self.commit()
        self.git("checkout", "-q", "main")
        Path("src/a.py").write_text("a", encoding="utf-8")
        self.commit()
        self.git("checkout", "-q", "work")
        self.assertEqual(self.out("main"), "tests=false\nspec=false\n")

    def test_code_moved_to_docs(self):
        Path("docs").mkdir()
        self.git("mv", "src/note.md", "docs/note.md")
        self.commit()
        self.assertEqual(self.out("main"), "tests=true\nspec=true\n")

    def test_unknown_base_runs_all(self):
        for base in ("0" * 40, "", "origin/none"):
            with self.subTest(base):
                self.assertEqual(self.out(base), "tests=true\nspec=true\n")


if __name__ == "__main__":
    unittest.main()
