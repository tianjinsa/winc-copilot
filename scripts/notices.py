"""Reproduce the bundled third-party notices from the Cargo.lock dependency graph.

Usage: python scripts/notices.py [--check] [--offline]
Includes all locked Rust dependencies (including build-time dependencies) and
all license/copyright/notice texts supplied in their package roots.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
PLUGIN = ROOT / "plugins" / "copilot-suggestions"
OUTPUT = "LICENSE-THIRD-PARTY"
PREFIXES = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE")


def normalized(path):
    return path.read_bytes().replace(b"\r\n", b"\n")


def generate(offline=False):
    cmd = ["cargo", "metadata", "--locked", "--format-version", "1"]
    if offline:
        cmd.append("--offline")
    meta = json.loads(subprocess.check_output(cmd, cwd=ROOT))
    dep_ids = {node["id"] for node in meta["resolve"]["nodes"]}
    packages = sorted((p for p in meta["packages"] if p["id"] in dep_ids
                       and p["id"] != meta["resolve"]["root"]),
                      key=lambda p: (p["name"], p["version"], p["source"] or ""))
    texts = {}
    lines = [
        "Copilot Suggestions - Third-party license notices",
        "",
        "The following notices are reproduced from the exact Cargo.lock dependency",
        "graph, including build-time dependencies. For dual-licensed packages,",
        "the original alternative licenses are preserved. The Winc SDK license",
        "is additionally distributed separately as LICENSE-WINC-SDK.",
        "",
        "Dependency index:",
    ]
    for package in packages:
        directory = Path(package["manifest_path"]).parent
        license_id = package["license"]
        if package["name"] == "winc-plugin":
            # This git dependency inherits the license from its repository root.
            source = package["source"] or ""
            if not source.startswith("git+https://github.com/DEEIX-AI/winc-plugins.git?"):
                raise ValueError("Unrecognized SDK source")
            directory = Path(subprocess.check_output(
                ["git", "-C", str(directory), "rev-parse", "--show-toplevel"],
                text=True).strip())
            license_id = "MIT (repository LICENSE)"
            if normalized(directory / "LICENSE") != normalized(ROOT / "LICENSE-WINC-SDK"):
                raise ValueError("Winc SDK license changed; update LICENSE-WINC-SDK")
        if not license_id:
            raise ValueError("Missing license metadata: " + package["name"])
        paths = {f for f in directory.iterdir() if f.is_file()
                 and f.name.upper().startswith(PREFIXES)}
        if package["license_file"]:
            paths.add(directory / package["license_file"])
        if not paths:
            raise ValueError("Missing license text: " + package["name"])
        lines.append(f"\n{package['name']} {package['version']} — {license_id}")
        for path in sorted(paths, key=lambda f: f.name):
            text = normalized(path)
            if not text:
                raise ValueError(f"Empty notice: {package['name']} {path.name}")
            digest = hashlib.sha256(text).hexdigest()
            key = digest
            texts.setdefault(key, text.decode("utf-8-sig"))
            lines.append(f"  {path.name}: SHA-256 {digest}")
    lines.extend(["", "License and copyright texts", ""])
    for digest, text in sorted(texts.items()):
        lines.extend(["=" * 72, f"SHA-256 {digest}", "=" * 72, text, ""])
    return ("\n".join(lines).rstrip() + "\n").encode("utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args()
    expected = generate(args.offline)
    for folder in (ROOT, PLUGIN):
        path = folder / OUTPUT
        if args.check:
            if not path.is_file() or normalized(path) != expected:
                raise SystemExit(f"{path} is stale; run python scripts/notices.py")
        else:
            path.write_bytes(expected)
    for name in ("LICENSE", "LICENSE-WINC-SDK"):
        if normalized(ROOT / name) != normalized(PLUGIN / name):
            raise SystemExit(f"Plugin directory has inconsistent {name}")
    print(f"Third-party notices {'verified' if args.check else 'generated'} ({len(expected):,} bytes)")


if __name__ == "__main__":
    main()
