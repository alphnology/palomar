#!/usr/bin/env python3
"""Choose full CI conservatively, using the complete event's Git diff."""

import json
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys

ROOT_DOCS = {"README.md", "CONTRIBUTING.md", "CHANGELOG.md", "DESIGN.md", "AGENTS.md"}
VALIDATION_JOBS = ("distribution", "check", "dependencies", "paloma-iac", "ui")


def documentation(path: str) -> bool:
    return path in ROOT_DOCS or (
        path.startswith("docs/") and PurePosixPath(path).suffix == ".md"
    )


def full_validation(event_name: str, event: dict, repository: Path) -> bool:
    if event_name == "pull_request":
        request = event.get("pull_request", {})
        base = request.get("base", {}).get("sha", "")
        head = request.get("head", {}).get("sha", "")
        comparison = f"{base}...{head}"
    elif event_name == "push":
        base, head = event.get("before", ""), event.get("after", "")
        comparison = f"{base}..{head}"
    else:
        return True
    if not all(re.fullmatch(r"[0-9a-f]{40}", sha) and int(sha, 16) for sha in (base, head)):
        return True
    try:
        diff = subprocess.run(
            ["git", "diff", "--name-only", "--no-renames", "-z", comparison, "--"],
            cwd=repository,
            capture_output=True,
            check=True,
        )
    except (OSError, subprocess.CalledProcessError):
        # Missing history must request full validation, never silently skip it.
        return True
    paths = [path for path in os.fsdecode(diff.stdout).split("\0") if path]
    return not paths or any(not documentation(path) for path in paths)


def successful(needs: dict) -> bool:
    scope = needs.get("changes", {})
    full = scope.get("outputs", {}).get("full")
    if scope.get("result") != "success" or full not in ("true", "false"):
        return False
    expected = "success" if full == "true" else "skipped"
    return set(VALIDATION_JOBS).issubset(needs) and all(
        job.get("result") == expected for name, job in needs.items() if name != "changes"
    )


def main() -> int:
    if sys.argv[1:] == ["result"]:
        if not successful(json.loads(os.environ["CI_NEEDS"])):
            print("CI failed or required validation did not complete.", file=sys.stderr)
            return 1
        print("CI passed (including intentional documentation-only skips).")
        return 0
    if sys.argv[1:]:
        raise SystemExit("usage: ci-scope.py [result]")
    try:
        event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
        full = full_validation(os.environ.get("GITHUB_EVENT_NAME", ""), event, Path.cwd())
    except (OSError, KeyError, TypeError, AttributeError, ValueError):
        full = True
    output = f"full={str(full).lower()}\n"
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as destination:
        destination.write(output)
    print("Full validation required." if full else "Documentation-only change: full validation skipped.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
