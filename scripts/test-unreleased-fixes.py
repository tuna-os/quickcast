#!/usr/bin/env python3
"""Test what .github/workflows/unreleased-fixes.yml counts as a waiting fix.

The test takes the command and the checker's pinned commit out of the workflow
file, so it always tests what the schedule runs. It runs that command in
scratch repositories whose commits have set dates. A local server answers the
checker's GitHub query. The test needs git and network access to GitHub (to
fetch the checker), and only the Python standard library.
"""

import json
import os
import re
import subprocess
import tempfile
import textwrap
import threading
import time
import unittest
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

WORKFLOW = Path(__file__).resolve().parent.parent / ".github/workflows/unreleased-fixes.yml"
CHECKER = "tools/release/check_unreleased_security_fixes.py"
DAY = 24 * 60 * 60
SECURITY = "fix(security): close the hole"


def only_match(pattern: str, text: str) -> str:
    """The one match of pattern; a second one would make the test ambiguous."""
    found = re.findall(pattern, text, re.MULTILINE)
    if len(found) != 1:
        raise AssertionError(f"{WORKFLOW.name}: expected one match of {pattern!r}, found {len(found)}")
    return found[0]


def git(repo: Path, *args: str, days_old: float = 0) -> str:
    # Drop the caller's git settings (a hook sets GIT_DIR, for example).
    env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    date = f"{int(time.time() - days_old * DAY)} +0000"
    env.update(
        GIT_CONFIG_GLOBAL=os.devnull,
        GIT_CONFIG_NOSYSTEM="1",
        GIT_AUTHOR_NAME="Test",
        GIT_AUTHOR_EMAIL="test@example.com",
        GIT_COMMITTER_NAME="Test",
        GIT_COMMITTER_EMAIL="test@example.com",
        GIT_AUTHOR_DATE=date,
        GIT_COMMITTER_DATE=date,
    )
    result = subprocess.run(
        ["git", *args], cwd=repo, env=env, capture_output=True, text=True, timeout=120, check=False
    )
    if result.returncode != 0:
        raise AssertionError(f"git {' '.join(args)}: {result.stderr}")
    return result.stdout


class FakeGitHub(BaseHTTPRequestHandler):
    """Answers the checker's query with the server's merged pull requests."""

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.queries.append((self.headers["Authorization"], body["variables"]))
        pulls = {"pageInfo": {"hasNextPage": False, "endCursor": None}, "nodes": self.server.pulls}
        answer = json.dumps({"data": {"repository": {"pullRequests": pulls}}}).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(answer)))
        self.end_headers()
        self.wfile.write(answer)

    def log_message(self, format, *args):
        pass


def labels(*names: str) -> dict:
    return {"nodes": [{"name": name} for name in names]}


class UnreleasedFixes(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.workflow = WORKFLOW.read_text(encoding="utf-8")
        cls.command = textwrap.dedent(only_match(r"^ {8}run: \|\n((?: {10}.*\n?)+)", cls.workflow))
        repository = only_match(r"^ {10}repository: (\S+)$", cls.workflow)
        pin = only_match(r"^ {10}ref: ([0-9a-f]{40})$", cls.workflow)

        # One file at the pinned commit; a git fetch would bring the whole tree.
        url = f"https://raw.githubusercontent.com/{repository}/{pin}/{CHECKER}"
        with urllib.request.urlopen(url, timeout=60) as response:
            cls.checker = response.read().decode("utf-8")

        cls.github = ThreadingHTTPServer(("127.0.0.1", 0), FakeGitHub)
        cls.addClassCleanup(cls.github.server_close)
        threading.Thread(target=cls.github.serve_forever, daemon=True).start()
        cls.addClassCleanup(cls.github.shutdown)

    def setUp(self):
        self.github.pulls = []
        self.github.queries = []
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.scratch = Path(scratch.name)
        self.repo = self.scratch / "repo"
        self.repo.mkdir()
        git(self.repo, "init", "--quiet")
        self.commit("feat: first release", "src/main.rs", days_old=60)
        git(self.repo, "tag", "v0.1.0")

    def commit(self, title: str, *paths: str, days_old: float):
        for path in paths:
            file = self.repo / path
            file.parent.mkdir(parents=True, exist_ok=True)
            with file.open("a", encoding="utf-8") as out:
                out.write(f"{title}\n")
        git(self.repo, "add", "--", *paths)
        git(self.repo, "commit", "--quiet", "-m", title, days_old=days_old)

    def merged_pull(self, label: str, *, on_issue: bool = False):
        """Report HEAD as the merge commit of a pull request with the label."""
        issue = {"labels": labels(label)}
        self.github.pulls.append(
            {
                "updatedAt": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
                "mergeCommit": {"oid": git(self.repo, "rev-parse", "HEAD").strip()},
                "labels": labels() if on_issue else labels(label),
                "closingIssuesReferences": {"nodes": [issue] if on_issue else []},
            }
        )

    def check(self, repo: Path | None = None) -> subprocess.CompletedProcess:
        """Run the workflow's command as Actions does, with the checker in place."""
        repo = repo or self.repo
        checker = repo / ".release-check" / CHECKER
        checker.parent.mkdir(parents=True)
        checker.write_text(self.checker, encoding="utf-8")
        env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
        # Never the caller's token or API address.
        env.update(
            GH_TOKEN="test-token",
            GITHUB_GRAPHQL_URL=f"http://127.0.0.1:{self.github.server_port}/graphql",
            GITHUB_REPOSITORY="example/scratch",
            no_proxy="127.0.0.1",
        )
        return subprocess.run(
            ["bash", "-e", "-c", self.command],
            cwd=repo,
            env=env,
            capture_output=True,
            text=True,
            timeout=120,
            check=False,
        )

    def assert_exit(self, code: int, result: subprocess.CompletedProcess):
        self.assertEqual(result.returncode, code, result.stdout + result.stderr)

    def assert_due(self, title: str):
        result = self.check()
        self.assert_exit(1, result)
        self.assertIn(title, result.stdout)

    def assert_not_counted(self):
        result = self.check()
        self.assert_exit(0, result)
        self.assertIn("no security fix is waiting for a release after v0.1.0", result.stdout)

    def test_nothing_waits_right_after_a_release(self):
        self.assert_not_counted()

    def test_fix_is_due_after_seven_days(self):
        self.commit(SECURITY, "src/main.rs", days_old=8)
        self.assert_due(SECURITY)

    def test_younger_fix_is_listed_but_not_due(self):
        self.commit(SECURITY, "src/main.rs", days_old=6)
        result = self.check()
        self.assert_exit(0, result)
        self.assertIn(SECURITY, result.stdout)

    def test_release_tag_clears_the_fix(self):
        self.commit(SECURITY, "src/main.rs", days_old=8)
        self.commit("chore: release", "Cargo.toml", days_old=1)
        git(self.repo, "tag", "v0.1.1")
        result = self.check()
        self.assert_exit(0, result)
        self.assertIn("after v0.1.1", result.stdout)

    def test_other_tag_does_not_clear_the_fix(self):
        self.commit(SECURITY, "src/main.rs", days_old=8)
        git(self.repo, "tag", "nightly")
        self.assert_due(SECURITY)

    def test_security_label_counts(self):
        for on_issue in (False, True):
            with self.subTest(on_issue=on_issue):
                self.setUp()
                self.commit("fix: quiet title", "src/main.rs", days_old=8)
                self.merged_pull("security", on_issue=on_issue)
                self.assert_due("fix: quiet title")
                self.assertEqual(
                    self.github.queries,
                    [("bearer test-token", {"owner": "example", "name": "scratch", "after": None})],
                )

    def test_other_label_does_not_count(self):
        self.commit("fix: quiet title", "src/main.rs", days_old=8)
        self.merged_pull("bug")
        self.assert_not_counted()

    def test_security_label_does_not_override_the_paths(self):
        self.commit("fix: quiet title", "docs/example.json", days_old=8)
        self.merged_pull("security")
        self.assert_not_counted()

    def test_titles_that_count(self):
        for title in (
            "fix: replace proc-macro-error (RUSTSEC-2024-0370)",
            "fix(deps): bump a crate for GHSA-abcd-1234-efgh",
            "deps: bump a crate for CVE-2026-0001",
            "build: bump a module for CVE-2026-0001",
        ):
            with self.subTest(title=title):
                self.setUp()
                self.commit(title, "Cargo.lock", days_old=8)
                self.assert_due(title)

    def test_titles_that_do_not_count(self):
        for title in (
            "fix(log): keep a value out of the log",
            "docs: explain RUSTSEC-2024-0370",
            "chore(deps): bump a crate for CVE-2026-0001",
            "feat: mention fix(security)",
        ):
            with self.subTest(title=title):
                self.setUp()
                self.commit(title, "src/main.rs", days_old=30)
                self.assert_not_counted()

    def test_shipped_paths_count(self):
        for path in ("extension/extension.js", "org.tunaos.Quickcast.json", "data/icon.svg"):
            with self.subTest(path=path):
                self.setUp()
                self.commit(SECURITY, path, days_old=8)
                self.assert_due(SECURITY)

    def test_paths_that_never_ship_do_not_count(self):
        for path in (".github/workflows/ci.yml", "docs/example.json", "README.md", "extension/README.md"):
            with self.subTest(path=path):
                self.setUp()
                self.commit(SECURITY, path, days_old=30)
                self.assert_not_counted()

    def test_fix_that_also_changes_documentation_counts(self):
        self.commit(SECURITY, "README.md", "src/main.rs", days_old=8)
        self.assert_due(SECURITY)

    def test_shallow_clone_fails_so_the_checkout_is_full(self):
        self.commit(SECURITY, "src/main.rs", days_old=8)
        shallow = self.scratch / "shallow"
        git(self.scratch, "clone", "--quiet", "--depth=1", self.repo.as_uri(), str(shallow))
        result = self.check(shallow)
        self.assert_exit(2, result)
        self.assertIn("shallow clone", result.stderr)
        # The first checkout is this repository; the second one names another.
        first_checkout = self.workflow.split("- uses: actions/checkout@")[1].split("- name:")[0]
        self.assertRegex(first_checkout, r"(?m)^ {10}fetch-depth: 0$")

    def test_runs_daily_with_read_access_only(self):
        triggers = only_match(r"^on:\n((?: +.*\n)+)", self.workflow)
        self.assertRegex(triggers, r'^  schedule:\n    - cron: "\d+ \d+ \* \* \*"\n  workflow_dispatch:\n$')
        self.assertRegex(self.workflow, r"(?m)^permissions: \{\}$")
        self.assertEqual(
            only_match(r"^ {4}permissions:\n((?: {6}.*\n)+)", self.workflow),
            "      contents: read\n      pull-requests: read\n      issues: read\n",
        )
        self.assertEqual(only_match(r"^ +GH_TOKEN: (.+)$", self.workflow), "${{ github.token }}")


if __name__ == "__main__":
    unittest.main()
