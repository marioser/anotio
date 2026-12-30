"""Runs next-version.py against throwaway git repositories."""
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().with_name("next-version.py")
# Neither the runner's own variables nor the developer's git settings may reach the tests.
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("GITHUB_", "RELEASE_", "GIT_"))}
ENV.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1", GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t",
           GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@t")


class NextVersion(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.addCleanup(directory.cleanup)
        self.repo = Path(directory.name)
        (self.repo / "Cargo.toml").write_bytes(b'[package]\r\nname = "anotio"\r\nversion = "0.2.0"\r\n')
        (self.repo / "Cargo.lock").write_bytes(
            b'[[package]]\nname = "a"\nversion = "9.9.9"\n\n[[package]]\nname = "anotio"\nversion = "0.2.0"\n')
        self.git("init", "-q", "-b", "main")
        self.git("add", ".")
        self.commit("chore: start")

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.repo, env=ENV, check=True, capture_output=True)

    def commit(self, *paragraphs):
        self.git("commit", "-q", "--allow-empty", *[a for p in paragraphs for a in ("-m", p)])

    def commits(self, count, subject="fix: x"):
        for _ in range(count):
            self.commit(subject)

    def merge(self, inside, *paragraphs):
        self.git("switch", "-q", "-c", "side")
        for subject in inside:
            self.commit(subject)
        self.git("switch", "-q", "main")
        self.git("merge", "-q", "--no-ff", "side", *[a for p in paragraphs for a in ("-m", p)])
        self.git("branch", "-q", "-d", "side")

    def run_script(self, *args, **env):
        return subprocess.run([sys.executable, "-B", str(SCRIPT), *args], cwd=self.repo,
                              env={**ENV, **env}, capture_output=True, encoding="utf-8")

    def decide(self, **env):
        run = self.run_script("decide", **env)
        self.assertEqual(run.returncode, 0, run.stderr)
        return dict(line.split("=", 1) for line in run.stdout.splitlines()), run.stderr

    def refused(self, **env):
        run = self.run_script("decide", **env)
        self.assertEqual(run.returncode, 1, run.stdout)
        self.assertEqual(run.stdout, "")
        return run.stderr

    def manual(self, version=""):
        return {"GITHUB_EVENT_NAME": "workflow_dispatch", "RELEASE_VERSION": version}

    def test_without_a_tag_only_a_manual_run_releases(self):
        self.commits(12)
        out, said = self.decide()
        self.assertEqual((out["release"], out["version"]), ("false", ""))
        self.assertIn("first release is started by hand", said)
        out, _ = self.decide(**self.manual())
        self.assertEqual((out["release"], out["version"], out["previous"]), ("true", "0.2.0", ""))
        self.assertEqual(len(out["sha"]), 40)
        self.assertIn("lower than the version in Cargo.toml", self.refused(**self.manual("0.1.9")))

    def test_the_threshold_is_ten_changes(self):
        self.git("tag", "v0.2.0")
        self.commit("chore(release): v0.2.0")
        self.commits(9)
        out, said = self.decide()
        self.assertEqual(out["release"], "false")
        self.assertIn("9 of 10 changes since v0.2.0", said)
        self.commits(1)
        out, _ = self.decide()
        self.assertEqual((out["release"], out["version"], out["previous"]), ("true", "0.2.1", "v0.2.0"))

    def test_a_merge_with_many_commits_is_one_change(self):
        self.git("tag", "v0.2.0")
        self.merge(["wip", "wip", "wip"], "Merge pull request #1 from x/side", "fix: x")
        _, said = self.decide(RELEASE_EVERY="2")
        self.assertIn("1 of 2 changes", said)

    def test_the_version_follows_the_commits(self):
        self.git("tag", "v0.2.3")
        for commit, expected in (("fix: a", "0.2.4"), ("docs: feat: not a feature", "0.2.4"), ("feat(ui): b", "0.3.0")):
            self.commit(commit)
            self.assertEqual(self.decide(**self.manual())[0]["version"], expected, commit)
        self.git("tag", "v0.3.0")
        self.commit("fix: c", "BREAKING CHANGE: new settings file")
        self.assertEqual(self.decide(**self.manual())[0]["version"], "0.4.0")
        self.git("tag", "v1.0.0")
        self.commit("refactor!: d")
        self.assertEqual(self.decide(**self.manual())[0]["version"], "2.0.0")

    def test_the_title_inside_a_merge_counts_for_the_version(self):
        self.git("tag", "v0.2.0")
        self.merge(["wip"], "Merge pull request #1 from x/side", "feat: pause")
        self.assertEqual(self.decide(**self.manual())[0]["version"], "0.3.0")

    def test_a_bad_threshold_fails(self):
        for bad in ("0", "-1", "ten", "1.5"):
            self.assertIn("positive integer", self.refused(RELEASE_EVERY=bad))
        # It does not block a release started by hand.
        self.decide(**self.manual(), RELEASE_EVERY="ten")

    def test_a_chosen_version_must_be_new_and_higher(self):
        self.git("tag", "v0.2.0")
        self.assertIn("Nothing new", self.refused(**self.manual()))
        self.commits(1)
        self.assertIn("already exists", self.refused(**self.manual("0.2.0")))
        self.assertIn("not higher", self.refused(**self.manual("0.1.0")))
        self.assertIn("1.2.3", self.refused(**self.manual("1.0")))
        self.assertIn("1.2.3", self.refused(**self.manual("1.0.0\nrelease=true")))
        self.assertEqual(self.decide(**self.manual("v1.0.0"))[0]["version"], "1.0.0")

    def test_apply_changes_only_the_apps_version(self):
        self.assertEqual(self.run_script("apply", "0.3.0").returncode, 0)
        self.assertEqual((self.repo / "Cargo.toml").read_bytes(), b'[package]\r\nname = "anotio"\r\nversion = "0.3.0"\r\n')
        lock = (self.repo / "Cargo.lock").read_bytes()
        self.assertIn(b'name = "a"\nversion = "9.9.9"', lock)
        self.assertIn(b'name = "anotio"\nversion = "0.3.0"', lock)
        self.assertEqual(self.run_script("apply", "0.3").returncode, 1)


if __name__ == "__main__":
    unittest.main()
