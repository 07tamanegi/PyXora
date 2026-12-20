"""Fail if the version numbers that must agree do not (run in CI and before a release).

    python tools/check_versions.py [--tag v0.9.0]

Checks: Cargo.toml == pyproject.toml == the top CHANGELOG entry == README status line, and, with
``--tag``, that a release tag matches them. Uses only the standard library.
"""
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def main() -> int:
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    py = tomllib.loads((ROOT / "pyproject.toml").read_text())["project"]["version"]
    log = re.search(r"^## (\d+\.\d+\.\d+)", (ROOT / "CHANGELOG.md").read_text(), re.M)
    readme = re.search(r"\*\*Status: v(\d+\.\d+)", (ROOT / "README.md").read_text())
    found = {"Cargo.toml": cargo, "pyproject.toml": py, "CHANGELOG.md (top entry)": log.group(1) if log else None,
             "README.md status line": (readme.group(1) + ".x") if readme else None}
    problems = []
    if cargo != py:
        problems.append(f"Cargo.toml ({cargo}) != pyproject.toml ({py})")
    if log is None or log.group(1) != cargo:
        problems.append(f"top CHANGELOG entry ({found['CHANGELOG.md (top entry)']}) != {cargo}")
    if readme is None or not cargo.startswith(readme.group(1) + "."):
        problems.append(f"README status line ({found['README.md status line']}) does not match {cargo}")
    if "--tag" in sys.argv:
        tag = sys.argv[sys.argv.index("--tag") + 1]
        if tag.lstrip("v") != cargo:
            problems.append(f"release tag {tag!r} != version {cargo}")
    for name, value in found.items():
        print(f"  {name:28s} {value}")
    if problems:
        print("\nVERSION MISMATCH:\n  " + "\n  ".join(problems))
        return 1
    print("\nall versions agree")
    return 0


if __name__ == "__main__":
    sys.exit(main())
