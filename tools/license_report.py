"""List the licenses of every Rust crate Pyxora links (normal + build dependencies) for the
current platform. Run before publishing (spec §16):

    python tools/license_report.py [--no-default-features]
"""
import json
import subprocess
import sys
from collections import defaultdict


def main():
    cmd = ["cargo", "metadata", "--format-version", "1"]
    if "--no-default-features" in sys.argv:
        cmd.append("--no-default-features")
    meta = json.loads(subprocess.run(cmd, check=True, capture_output=True, text=True).stdout)
    resolve = {n["id"]: n for n in meta["resolve"]["nodes"]}
    pkgs = {p["id"]: p for p in meta["packages"]}
    root = meta["resolve"]["root"]
    # Walk only normal/build dependencies actually used on this platform.
    seen, stack = set(), [root]
    while stack:
        i = stack.pop()
        if i in seen:
            continue
        seen.add(i)
        for d in resolve[i]["deps"]:
            if any(k["kind"] in (None, "build") for k in d["dep_kinds"]):
                stack.append(d["pkg"])
    by_license = defaultdict(list)
    for i in seen:
        p = pkgs[i]
        if p["name"] == "pyxora":
            continue
        by_license[p["license"] or "UNKNOWN"].append(f'{p["name"]} {p["version"]}')
    print(f"{len(seen) - 1} crates\n")
    for lic, names in sorted(by_license.items(), key=lambda kv: -len(kv[1])):
        print(f"{len(names):4d}  {lic}")
    print("\nCrates needing attention (weak copyleft or unknown):")
    for lic, names in sorted(by_license.items()):
        if "MPL" in lic or "LGPL" in lic or "GPL" in lic and "LGPL" not in lic or lic == "UNKNOWN":
            for n in sorted(names):
                print(f"  [{lic}] {n}")


if __name__ == "__main__":
    main()
