"""Build, validate and smoke-test a native Winc binary ZIP (Python 3.9+)."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import struct
import sys
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
NAME = "copilot-suggestions"
LICENSES = ("LICENSE", "LICENSE-WINC-SDK", "LICENSE-THIRD-PARTY")
TARGETS = {
    "windows-x64": "x86_64-pc-windows-msvc",
    "windows-arm64": "aarch64-pc-windows-msvc",
    "macos-x64": "x86_64-apple-darwin",
    "macos-arm64": "aarch64-apple-darwin",
    "linux-x64": "x86_64-unknown-linux-gnu",
    "linux-arm64": "aarch64-unknown-linux-gnu",
}


def check_machine(data, platform, arch):
    arm = arch == "arm64"
    if platform == "windows":
        pe = struct.unpack_from("<I", data, 0x3C)[0]
        valid = (data.startswith(b"MZ") and data[pe:pe+4] == b"PE\0\0"
                 and struct.unpack_from("<H", data, pe+4)[0] == (0xAA64 if arm else 0x8664))
    elif platform == "macos":
        valid = struct.unpack_from("<II", data) == (0xFEEDFACF, 0x100000C if arm else 0x1000007)
    else:
        valid = (data.startswith(b"\x7fELF\x02\x01")
                 and struct.unpack_from("<H", data, 18)[0] == (183 if arm else 62))
    if not valid:
        raise ValueError(f"Wrong executable format or architecture for {platform}-{arch}")


def verify(archive, key, exe):
    if not 0 < archive.stat().st_size <= 256 * 1024**2:
        raise ValueError("Invalid Winc archive size")
    with zipfile.ZipFile(archive) as z:
        if sorted(z.namelist()) != sorted([exe, *LICENSES]):
            raise ValueError("Unexpected or missing archive members")
        for name in LICENSES:
            if z.read(name) != Path(name).read_bytes().replace(b"\r\n", b"\n"):
                raise ValueError(f"Incorrect license: {name}")
        entry = z.getinfo(exe)
        if entry.file_size > 256 * 1024**2 or entry.external_attr >> 16 != 0o100755:
            raise ValueError("Invalid executable size or permissions")
        binary = z.read(entry)
        check_machine(binary, *key.split("-"))
    return binary


def main():
    os.chdir(ROOT)
    parser = argparse.ArgumentParser()
    parser.add_argument("key", choices=TARGETS)
    parser.add_argument("--target", help="Expected runner Rust target")
    parser.add_argument("--skip-build", action="store_true")
    parser.add_argument("--verify", type=Path, help="Verify an existing archive and checksum only")
    args = parser.parse_args()
    target = TARGETS[args.key]
    if args.target and args.target != target:
        parser.error(f"Expected {target}")
    exe = NAME + (".exe" if args.key.startswith("windows-") else "")
    manifest = json.loads((ROOT / "plugins" / NAME / "plugin.json").read_text(encoding="utf-8"))
    if f'version = "{manifest["version"]}"' not in Path("Cargo.toml").read_text().split("[dependencies]")[0]:
        parser.error("Cargo and plugin versions differ")
    filename = f"{NAME}-{manifest['version']}-{args.key}.zip"
    if args.verify:
        archive = args.verify
        if archive.name != filename:
            parser.error("Unexpected archive version/platform")
        verify(archive, args.key, exe)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        if Path(str(archive)+".sha256").read_text().strip() != f"{digest}  {filename}":
            parser.error("SHA-256 mismatch")
        return
    subprocess.run([sys.executable, str(ROOT / "scripts/notices.py"), "--check"], check=True)
    if not args.skip_build:
        subprocess.run(["cargo", "build", "--release", "--locked", "--target", target], check=True)
    source = Path(os.getenv("CARGO_TARGET_DIR", "target")) / target / "release" / exe
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dist) as tmp:
        archive = Path(tmp) / filename
        with zipfile.ZipFile(archive, "w") as z:
            for path in (source, *map(Path, LICENSES)):
                entry = zipfile.ZipInfo(path.name)
                entry.create_system = 3
                entry.external_attr = (0o100755 if path == source else 0o100644) << 16
                data = path.read_bytes() if path == source else path.read_bytes().replace(b"\r\n", b"\n")
                z.writestr(entry, data, compress_type=zipfile.ZIP_DEFLATED)
        binary = Path(tmp) / exe
        binary.write_bytes(verify(archive, args.key, exe))
        binary.chmod(0o755)
        for suite in ("discovery", "integration", "preview"):
            subprocess.run(["node", f"tests/{suite}.mjs", binary], check=True, timeout=90)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        archive.replace(dist / filename)
        (dist / (filename + ".sha256")).write_text(f"{digest}  {filename}\n", encoding="ascii")
        print(f"{filename} SHA-256 {digest}")


if __name__ == "__main__":
    main()
