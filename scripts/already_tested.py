#!/usr/bin/env python3
"""Say whether a commit on main has the contents a pull request's macOS tests already passed on.

Run by .github/workflows/ci.yml on main. Macs are scarce, and a pull request brought up to
date and then merged leaves main with exactly what was tested, so testing it again finds
nothing new. The macOS tests are skipped on main only when all of these hold:

- the run comes from a merge: a push, or the auto-merge job's dispatch. The nightly run and
  one started by hand always test;
- the commit is a merge of two parents, main and the pull request's head;
- its files are the head's, byte for byte (the same tree);
- the head had all of main in it. A pull request's run tests its head merged with main, so
  otherwise what it tested may not be what main has now;
- GitHub Actions' newest `Test (macos-latest)` on the head passed.

Anything else, an error included, means test. Writes `tested=<head sha>` to GITHUB_OUTPUT, or
`tested=` when the tests should run. Needs GH_TOKEN with contents and checks read.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys

CHECK = "Test (macos-latest)"
BOT = "github-actions[bot]"


def from_a_merge(event: str, actor: str) -> bool:
    """Whether a run on main was started by a merge."""
    return event == "push" or (event == "workflow_dispatch" and actor == BOT)


def same_contents(commit: dict, head: dict, behind_by: int) -> bool:
    """Whether `commit` is a merge that added nothing to `head`, which had all of main."""
    parents = [p["sha"] for p in commit["parents"]]
    return (len(parents) == 2 and parents[1] == head["sha"] and behind_by == 0
            and commit["commit"]["tree"]["sha"] == head["commit"]["tree"]["sha"])


def passed(check_runs: list[dict]) -> bool:
    """Whether GitHub Actions' newest run of the macOS tests passed."""
    ours = [c for c in check_runs
            if c.get("name") == CHECK and (c.get("app") or {}).get("slug") == "github-actions"]
    return bool(ours) and max(ours, key=lambda c: c["id"]).get("conclusion") == "success"


def api(path: str) -> dict:
    return json.loads(subprocess.check_output(["gh", "api", path], text=True))


def tested_head(repo: str, sha: str) -> str:
    """The pull request head whose passing macOS tests stand for `sha`, or an empty string."""
    commit = api(f"repos/{repo}/commits/{sha}")
    if len(commit["parents"]) != 2:
        return ""
    main, head_sha = (p["sha"] for p in commit["parents"])
    head = api(f"repos/{repo}/commits/{head_sha}")
    behind_by = api(f"repos/{repo}/compare/{main}...{head_sha}")["behind_by"]
    if not same_contents(commit, head, behind_by):
        return ""
    runs = api(f"repos/{repo}/commits/{head_sha}/check-runs?check_name=Test%20(macos-latest)")
    return head_sha if passed(runs["check_runs"]) else ""


def main() -> int:
    tested = ""
    if from_a_merge(os.environ["GITHUB_EVENT_NAME"], os.environ["GITHUB_ACTOR"]):
        try:
            tested = tested_head(os.environ["GITHUB_REPOSITORY"], os.environ["GITHUB_SHA"])
        except (subprocess.CalledProcessError, OSError, ValueError, KeyError, TypeError) as e:
            print(f"could not tell, so the macOS tests run: {e}")
    print(f"macOS tests passed on {tested}, the same contents" if tested else "macOS tests: run")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as f:
        f.write(f"tested={tested}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
