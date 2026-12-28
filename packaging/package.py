"""Build portable archives and native Linux packages using Python 3.11+."""
import argparse
import gzip
import hashlib
import io
import re
import shutil
import struct
import subprocess
import tarfile
import tempfile
import tomllib
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VERSION = tomllib.loads((ROOT / "crates/kuai-terminal/Cargo.toml").read_text())["package"]["version"]
TARGETS = {
    "linux-x86_64": "x86_64-unknown-linux-musl",
    "linux-arm64": "aarch64-unknown-linux-musl",
    "macos-x86_64": "x86_64-apple-darwin",
    "macos-arm64": "aarch64-apple-darwin",
    "windows-x86_64": "x86_64-pc-windows-msvc",
    "windows-arm64": "aarch64-pc-windows-msvc",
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
    elif platform.startswith("windows"):
        if len(binary) < 64 or binary[:2] != b"MZ":
            raise ValueError("expected a PE executable")
        offset, = struct.unpack_from("<I", binary, 60)
        if offset + 26 > len(binary) or binary[offset:offset + 4] != b"PE\0\0":
            raise ValueError("expected a PE executable")
        machine, = struct.unpack_from("<H", binary, offset + 4)
        optional_header, = struct.unpack_from("<H", binary, offset + 24)
        if machine != (0xAA64 if arm else 0x8664) or optional_header != 0x20B:
            raise ValueError("wrong Windows architecture")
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


def portable_zip(entries):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=1) as package:
        for name, data, mode in entries:
            info = zipfile.ZipInfo(name)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = (0o100000 | mode) << 16
            package.writestr(info, data, compresslevel=1)
    return buf.getvalue()


def rpm(binary, license_text, arch, output):
    version = VERSION.replace("-", "~", 1)
    with tempfile.TemporaryDirectory(prefix=".rpmbuild-", dir=output.resolve()) as temp:
        top = Path(temp)
        sources = top / "SOURCES"
        sources.mkdir()
        (sources / "kuai").write_bytes(binary)
        (sources / "LICENSE").write_bytes(license_text)
        subprocess.run([
            "rpmbuild", "-bb", "--target", f"{arch}-linux",
            "--define", f"_topdir {top}", "--define", f"kuai_version {version}",
            str(ROOT / "packaging/kuai.spec"),
        ], check=True)
        packages = list((top / "RPMS" / arch).glob(f"kuai-{version}-1.{arch}.rpm"))
        if len(packages) != 1:
            raise ValueError("rpmbuild did not produce the expected package")
        return packages[0].read_bytes()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("platform", choices=TARGETS)
    parser.add_argument("--output-dir", type=Path, required=True)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--skip-rpm", action="store_true",
                        help="build only the tarball and Debian package on Linux")
    args = parser.parse_args()
    if not re.fullmatch(r"\d+\.\d+\.\d+(-(alpha|beta)\.\d+)?", VERSION):
        parser.error("use X.Y.Z or X.Y.Z-alpha.N or X.Y.Z-beta.N")
    windows = args.platform.startswith("windows")
    linux = args.platform.startswith("linux")
    executable = "kuai.exe" if windows else "kuai"
    arm = args.platform.endswith("arm64")
    if linux and not args.skip_rpm and not shutil.which("rpmbuild"):
        parser.error("install rpmbuild or pass --skip-rpm")
    binary = (args.binary or ROOT / "target" / TARGETS[args.platform] / "release" / executable).read_bytes()
    check_binary(binary, args.platform)
    license_text = (ROOT / "LICENSE").read_bytes()
    basename = f"kuai-terminal-{VERSION}-{args.platform}"
    args.output_dir.mkdir(parents=True, exist_ok=True)
    if any(args.output_dir.iterdir()):
        parser.error("choose a fresh output directory")
    entries = [
        (executable, binary, 0o755),
        ("LICENSE", license_text, 0o644),
    ]
    installer = "install.ps1" if windows else "packaging/install.sh"
    archive_entries = entries + [
        (Path(installer).name, (ROOT / installer).read_bytes(), 0o755)
    ]
    for name in [
        "README.md", "README.zh-TW.md", "docs/media/rotation.gif", "docs/media/colors.png",
        "docs/RELEASE.md", "docs/packaging.md", "packaging/apt-repo/README.md",
    ]:
        archive_entries.append((name, (ROOT / name).read_bytes(), 0o644))
    files = {
        f"{basename}.tar.gz": archive(
            [(f"{basename}/{name}", data, mode) for name, data, mode in archive_entries]
        )
    }
    if windows:
        files[f"{basename}.zip"] = portable_zip(entries)
    if linux:
        deb_arch = "arm64" if arm else "amd64"
        version = VERSION.replace("-", "~", 1)
        files[f"kuai_{VERSION}_{deb_arch}.deb"] = deb(binary, license_text, deb_arch, version)
        if not args.skip_rpm:
            rpm_arch = "aarch64" if arm else "x86_64"
            files[f"kuai-{version}-1.{rpm_arch}.rpm"] = rpm(binary, license_text, rpm_arch, args.output_dir)
    files["SHA256SUMS"] = "".join(f"{hashlib.sha256(data).hexdigest()}  {name}\n"
                                 for name, data in sorted(files.items())).encode()
    for name, data in files.items():
        with (args.output_dir / name).open("xb") as output:
            output.write(data)


if __name__ == "__main__":
    main()
