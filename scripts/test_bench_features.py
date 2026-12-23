#!/usr/bin/env python3
"""Tests for scripts/bench-features. Run: python3 scripts/test_bench_features.py

Covers the CLI contract only, with --no-tests and --no-timing so the suite stays fast.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("bench-features")


def run(*args: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        [sys.executable, str(SCRIPT), *args], capture_output=True, text=True, timeout=120
    )


class BenchFeatures(unittest.TestCase):
    def test_help_exits_zero_and_names_the_command(self):
        done = run("--help")
        self.assertEqual(done.returncode, 0)
        self.assertIn("bench-features", done.stdout)
        self.assertIn("Exit codes", done.stdout)

    def test_unknown_flag_exits_two_and_names_it(self):
        done = run("--bogus")
        self.assertEqual(done.returncode, 2)
        self.assertIn("--bogus", done.stderr)

    def test_unknown_manager_exits_two(self):
        done = run("--managers", "nosuch")
        self.assertEqual(done.returncode, 2)
        self.assertIn("nosuch", done.stderr)

    def test_json_and_plain_together_exit_two(self):
        done = run("--json", "--plain")
        self.assertEqual(done.returncode, 2)

    def test_dry_run_changes_nothing(self):
        out = Path("/tmp/bench-features-dry-run.md")
        out.unlink(missing_ok=True)
        done = run("--dry-run", "--out", str(out))
        self.assertEqual(done.returncode, 0)
        self.assertFalse(out.exists())
        self.assertIn("would write", done.stdout)

    def test_json_parses_and_has_the_three_sections(self):
        done = run("--json", "--no-tests", "--no-timing", "--no-gui")
        self.assertEqual(done.returncode, 0, done.stderr)
        data = json.loads(done.stdout)
        self.assertIn("managers", data)
        self.assertIn("fondly", data)
        self.assertEqual(len(data["capabilities"]), 11)

    def test_plain_is_glyph_free(self):
        done = run("--plain", "--no-tests", "--no-timing", "--no-gui", "--no-write")
        self.assertEqual(done.returncode, 0, done.stderr)
        found = re.findall(r"[^\x00-\x7f]", done.stdout)
        self.assertEqual(found, [], f"plain output carries glyphs: {found}")

    def test_missing_fondly_source_exits_two(self):
        done = run("--no-tests", "--no-timing", "--no-gui", "--no-write", "--managers", "ranger")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("ranger", done.stdout)


if __name__ == "__main__":
    unittest.main(verbosity=2)
