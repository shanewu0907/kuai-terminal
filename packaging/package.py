"""Build a portable archive and Linux Debian packages using Python 3.11+."""
import argparse
import gzip
import hashlib
import io
import re
import struct
import tarfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VERSION = tomllib.loads((ROOT / "crates/kuai-terminal/Cargo.toml").read_text())["package"]["version"]
TARGETS = {
    "linux-x86_64": "x86_64-unknown-linux-musl",
    "linux-arm64": "aarch64-unknown-linux-musl",
    "macos-x86_64": "x86_64-apple-darwin",
    "macos-arm64": "aarch64-apple-darwin",
}


def check_binary(binary, platform):
    if re.search(rb"(?:[A-Za-z]:[\\/]Users[\\/]|/(?:home|Users)/)[^/\\\0]+[/\\]\.cargo[/\\]", binary, re.I):
        raise ValueError("Cargo home path embedded in binary. Rebuild with --remap-path-prefix")
    arm = platform.endswith("arm64")
    if platform.startswith("linux"):
        if binary[:6] != b"\x7fELF\x02\x01" or struct.unpack_from("<H", binary, 18)[0] != (183 if arm else 62):
            raise ValueError("wrong Linux architecture")
        offset, = struct.unpack_from("<Q", binary, 32)
        stride, count = struct.unpack_from("<HH", binary, 54)
        for i in range(count):
            if struct.unpack_from("<I", binary, offset + i * stride)[0] == 3:
                raise ValueError("ELF has a dynamic interpreter")
    elif struct.unpack_from("<II", binary) != (0xfeedfacf, 0x100000c if arm else 0x1000007):
        raise ValueError("wrong Mach-O architecture")


def archive(files, directories=()):
    buf = io.BytesIO()
    with gzip.GzipFile(fileobj=buf, mode="wb", mtime=0, compresslevel=1) as gz:
        with tarfile.open(fileobj=gz, mode="w|") as tar:
            for directory in directories:
                entry = tarfile.TarInfo(directory)
                entry.type, entry.mode = tarfile.DIRTYPE, 0o755
                tar.addfile(entry)
            for name, data, mode in files:
                entry = tarfile.TarInfo(name)
                entry.size, entry.mode = len(data), mode
                tar.addfile(entry, io.BytesIO(data))
    return buf.getvalue()


def ar_member(name, data):
    header = f"{name:<16}{0:<12}{0:<6}{0:<6}{'100644':<8}{len(data):<10}" + chr(96) + "\n"
    return header.encode() + data + b"\n" * (len(data) % 2)


def deb(binary, license_text, arch, version):
    control = f"""Package: kuai
Version: {version}
Architecture: {arch}
Section: utils
Priority: optional
Maintainer: shanewu0907 <shanewu0907@users.noreply.github.com>
Homepage: https://github.com/shanewu0907/kuai-terminal
Installed-Size: {(len(binary) + len(license_text) + 1023) // 1024}
Description: Animated Kuai Kuai for the terminal
"""
    return (b"!<arch>\n" + ar_member("debian-binary", b"2.0\n")
            + ar_member("control.tar.gz", archive([("./control", control.encode(), 0o644)]))
            + ar_member("data.tar.gz", archive([
                ("./usr/bin/kuai", binary, 0o755),
                ("./usr/share/doc/kuai/copyright", license_text, 0o644)], directories=("./usr/", "./usr/bin/", "./usr/share/",
                    "./usr/share/doc/", "./usr/share/doc/kuai/"))))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("platform", choices=TARGETS)
    parser.add_argument("--output-dir", type=Path, required=True)
    parser.add_argument("--binary", type=Path)
    args = parser.parse_args()
    if not re.fullmatch(r"\d+\.\d+\.\d+(-(alpha|beta)\.\d+)?", VERSION):
        parser.error("use X.Y.Z or X.Y.Z-alpha.N or X.Y.Z-beta.N")
    binary = (args.binary or ROOT / "target" / TARGETS[args.platform] / "release/kuai").read_bytes()
    check_binary(binary, args.platform)
    license_text = (ROOT / "LICENSE").read_bytes()
    basename = f"kuai-terminal-{VERSION}-{args.platform}"
    files = {
        basename + ".tar.gz": archive([
            (basename + "/kuai", binary, 0o755),
            (basename + "/install.sh", (ROOT / "packaging/install.sh").read_text().encode(), 0o755),
            (basename + "/README.md", (ROOT / "README.md").read_bytes(), 0o644),
            (basename + "/README.zh-TW.md", (ROOT / "README.zh-TW.md").read_bytes(), 0o644),
            (basename + "/docs/media/rotation.gif", (ROOT / "docs/media/rotation.gif").read_bytes(), 0o644),
            (basename + "/docs/media/colors.png", (ROOT / "docs/media/colors.png").read_bytes(), 0o644),
            (basename + "/docs/RELEASE.md", (ROOT / "docs/RELEASE.md").read_bytes(), 0o644),
            (basename + "/packaging/apt-repo/README.md", (ROOT / "packaging/apt-repo/README.md").read_bytes(), 0o644),
            (basename + "/LICENSE", license_text, 0o644),
        ])
    }
    if args.platform.startswith("linux"):
        arch = "amd64" if args.platform.endswith("x86_64") else "arm64"
        version = VERSION.replace("-", "~", 1)
        files[f"kuai_{VERSION}_{arch}.deb"] = deb(binary, license_text, arch, version)
    files["SHA256SUMS"] = "".join(f"{hashlib.sha256(data).hexdigest()}  {name}\n"
                                 for name, data in sorted(files.items())).encode()
    args.output_dir.mkdir(parents=True, exist_ok=True)
    if any((args.output_dir / name).exists() for name in files):
        parser.error("choose a fresh output directory")
    for name, data in files.items():
        (args.output_dir / name).write_bytes(data)


if __name__ == "__main__":
    main()
