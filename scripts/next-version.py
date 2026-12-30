#!/usr/bin/env python3
"""Release decision for .github/workflows/release.yml.

decide         prints release/version/previous/sha as GITHUB_OUTPUT lines
apply VERSION  writes VERSION into Cargo.toml and Cargo.lock
"""
import os
import re
import subprocess
import sys

DEFAULT_EVERY = "10"
NUMBER = r"(0|[1-9]\d*)"
SEMVER = re.compile(rf"{NUMBER}\.{NUMBER}\.{NUMBER}")
RELEASE_COMMIT = re.compile(r"chore\(release\): v\d")


def git(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True, encoding="utf-8").stdout


def fail(message):
    print(f"::error::{message}", file=sys.stderr)
    sys.exit(1)


def summary(message):
    print(message, file=sys.stderr)
    if path := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(path, "a", encoding="utf-8") as file:
            file.write(message + "\n")


def parse(version):
    match = SEMVER.fullmatch(version)
    return tuple(map(int, match.groups())) if match else None


def version_tags(*args):
    """The vX.Y.Z tags, oldest version first."""
    tags = git("tag", "--list", "v*", *args).split()
    return sorted((t for t in tags if parse(t[1:])), key=lambda t: parse(t[1:]))


def cargo_version():
    with open("Cargo.toml", encoding="utf-8") as file:
        match = re.search(r'^version = "([^"]*)"', file.read(), re.M)
    if not match or not parse(match[1]):
        fail("Cargo.toml needs a version of the form X.Y.Z")
    return match[1]


def bump(last, commits):
    """The next version after `last`, from the (parent count, message) of each commit since it."""
    major, minor, patch = parse(last)
    breaking = feature = False
    for parents, message in commits:
        lines = message.strip().splitlines() or [""]
        # A merge commit made by GitHub carries the pull request's title in its body.
        titles = lines[:1]
        if parents > 1:
            titles += [line for line in lines[1:] if line][:1]
        breaking |= any(re.match(r"\w+(\([^)]*\))?!:", t) for t in titles)
        breaking |= any(re.match(r"BREAKING[ -]CHANGE:", line) for line in lines[1:])
        feature |= any(re.match(r"feat(\([^)]*\))?!?:", t) for t in titles)
    if breaking and major > 0:
        return f"{major + 1}.0.0"
    if breaking or feature:
        return f"{major}.{minor + 1}.0"
    return f"{major}.{minor}.{patch + 1}"


def decide():
    manual = os.environ.get("GITHUB_EVENT_NAME") == "workflow_dispatch"
    wanted = os.environ.get("RELEASE_VERSION", "").strip().removeprefix("v")
    merged = version_tags("--merged", "HEAD")
    previous = merged[-1] if merged else ""
    span = f"{previous}..HEAD" if previous else "HEAD"
    # One merged pull request or one direct commit is one change.
    subjects = git("log", "--first-parent", "--format=%s", span).splitlines()
    count = sum(not RELEASE_COMMIT.match(s) for s in subjects)

    release, version = manual, ""
    if not manual:
        every = os.environ.get("RELEASE_EVERY", "").strip() or DEFAULT_EVERY
        if not re.fullmatch(r"[1-9][0-9]*", every):
            fail(f"RELEASE_EVERY must be a positive integer, not {every!r}")
        if not previous:
            summary("No release tag yet: the first release is started by hand (Actions, Release, Run workflow).")
        elif count < int(every):
            summary(f"{count} of {every} changes since {previous}")
        else:
            release = True

    if release:
        everything = version_tags()
        last = everything[-1] if everything else ""
        if wanted:
            if not parse(wanted):
                fail(f"The version must look like 1.2.3, not {wanted!r}")
            version = wanted
        elif previous:
            if not count:
                fail(f"Nothing new since {previous}")
            log = git("log", "-z", "--format=%P%x01%B", span)
            entries = (entry.split("\x01", 1) for entry in log.split("\0") if entry)
            version = bump(previous[1:], [(len(p.split()), message) for p, message in entries])
        else:
            version = cargo_version()
        if f"v{version}" in everything:
            fail(f"The tag v{version} already exists")
        if last and parse(version) <= parse(last[1:]):
            fail(f"{version} is not higher than {last}")
        if not last and parse(version) < parse(cargo_version()):
            fail(f"{version} is lower than the version in Cargo.toml, {cargo_version()}")
        summary(f"Releasing v{version}: {count} changes since {previous or 'the start'}")

    print(f"release={str(release).lower()}")
    print(f"version={version}")
    print(f"previous={previous}")
    print(f"sha={git('rev-parse', 'HEAD').strip()}")


def apply(version):
    if not parse(version):
        fail(f"The version must look like 1.2.3, not {version!r}")
    for path, pattern in (
        ("Cargo.toml", r'(?m)^(version = ")[^"]*'),
        ("Cargo.lock", r'(?m)^(name = "anotio"\r?\nversion = ")[^"]*'),
    ):
        # newline="" keeps CRLF checkouts on Windows as they are.
        with open(path, encoding="utf-8", newline="") as file:
            text, found = re.subn(pattern, rf"\g<1>{version}", file.read(), count=1)
        if not found:
            fail(f"No version of anotio found in {path}")
        with open(path, "w", encoding="utf-8", newline="") as file:
            file.write(text)


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["decide"]:
            decide()
        case ["apply", version]:
            apply(version)
        case _:
            sys.exit(__doc__)
