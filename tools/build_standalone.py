"""Build native Linux/macOS standalone releases and matching source archives."""
from __future__ import annotations

import argparse
import hashlib
import importlib.metadata
import importlib.util
import os
import platform
import re
import shutil
import subprocess
import sys
import sysconfig
import tarfile
import tempfile
from pathlib import Path

SOURCE_FILES = ("README.md", "LICENSE", "pyproject.toml")
SOURCE_DIRS = ("kuai_terminal", "tests", "tools")
EXCLUDED_DIR_NAMES = {"__pycache__"}
EXCLUDED_SUFFIXES = (".pyc", ".pyo")
DEFAULT_ARCH = "linux-x86_64"


def build_platform(system=None, machine=None):
    system = sys.platform if system is None else system
    machine = platform.machine() if machine is None else machine
    targets = {
        ("linux", "x86_64"): ("linux-x86_64", "Linux", "x86_64"),
        ("darwin", "arm64"): ("macos-arm64", "Darwin", "arm64"),
        ("darwin", "x86_64"): ("macos-x86_64", "Darwin", "x86_64"),
    }
    try:
        return targets[system, machine]
    except KeyError:
        raise RuntimeError(f"Unsupported standalone build platform: {system} {machine}") from None


def read_project_version(pyproject_path: Path) -> str:
    """Read [project].version from pyproject.toml using only the stdlib."""
    text = pyproject_path.read_text(encoding="utf-8")
    try:
        import tomllib

        data = tomllib.loads(text)
        version = data["project"]["version"]
        if isinstance(version, str) and version.strip():
            return version.strip()
    except ModuleNotFoundError:
        pass

    in_project = False
    for raw_line in text.splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("[") and line.endswith("]"):
            in_project = line == "[project]"
            continue
        if in_project:
            match = re.match(r'^version\s*=\s*["\']([^"\']+)["\']', line)
            if match:
                return match.group(1).strip()
    raise ValueError(f"Could not find [project].version in {pyproject_path}")


def detect_build_glibc() -> str:
    """Return the build host glibc version from `getconf GNU_LIBC_VERSION`."""
    try:
        output = subprocess.check_output(
            ["getconf", "GNU_LIBC_VERSION"], text=True, stderr=subprocess.PIPE
        ).strip()
    except (OSError, subprocess.CalledProcessError) as exc:
        raise RuntimeError(f"Failed to run `getconf GNU_LIBC_VERSION`: {exc}") from exc
    if not output.startswith("glibc "):
        raise RuntimeError(f"Unexpected `getconf GNU_LIBC_VERSION` output: {output!r}")
    version = output[len("glibc "):].strip()
    if not re.fullmatch(r"\d+(?:\.\d+)+", version):
        raise RuntimeError(f"Invalid glibc version parsed from {output!r}")
    return version


def render_install_script(template_path: Path, min_glibc: str, system="Linux", machine="x86_64", min_macos="") -> str:
    """Bake platform and minimum runtime versions into each bundle installer."""
    text = template_path.read_text(encoding="utf-8").replace("\r\n", "\n")
    marker = 'MIN_GLIBC="${KUAI_MIN_GLIBC:-}"'
    if marker not in text:
        raise ValueError(f"Expected {marker!r} placeholder in {template_path}")
    text = text.replace(marker, f'MIN_GLIBC="${{KUAI_MIN_GLIBC:-{min_glibc}}}"', 1)
    return (text.replace('REQUIRED_OS="Linux"', f'REQUIRED_OS="{system}"', 1)
            .replace('REQUIRED_ARCH="x86_64"', f'REQUIRED_ARCH="{machine}"', 1)
            .replace('MIN_MACOS=""', f'MIN_MACOS="{min_macos}"', 1))


def compute_sha256sums(bundle_root: Path) -> str:
    """Return sha256sum-formatted lines for all regular files except SHA256SUMS."""
    entries: list[str] = []
    for path in sorted(bundle_root.rglob("*"), key=lambda p: p.relative_to(bundle_root).as_posix()):
        if path.is_symlink() or not path.is_file():
            continue
        rel = path.relative_to(bundle_root).as_posix()
        if rel == "SHA256SUMS":
            continue
        digest = hashlib.sha256()
        with path.open("rb") as stream:
            for chunk in iter(lambda: stream.read(65536), b""):
                digest.update(chunk)
        entries.append(f"{digest.hexdigest()}  {rel}")
    return "\n".join(entries) + "\n"


def _collect_python_license(licenses_dir: Path) -> None:
    candidates = [
        Path(sys.base_prefix) / "LICENSE.txt",
        Path(sys.prefix) / "LICENSE.txt",
    ]
    stdlib = sysconfig.get_path("stdlib")
    if stdlib:
        candidates.append(Path(stdlib) / "LICENSE.txt")
    for candidate in candidates:
        if candidate.is_file() and not candidate.is_symlink():
            shutil.copy2(candidate, licenses_dir / "python-LICENSE.txt")
            return


def _collect_pyinstaller_license(licenses_dir: Path) -> None:
    seen: list[Path] = []
    try:
        dist = importlib.metadata.distribution("pyinstaller")
        for rel in dist.files or ():
            name = rel.name.upper()
            if name.startswith(("COPYING", "LICENSE")):
                src = Path(dist.locate_file(rel))
                if src.is_file() and not src.is_symlink():
                    seen.append(src)
    except importlib.metadata.PackageNotFoundError:
        pass

    if not seen:
        spec = importlib.util.find_spec("PyInstaller")
        if spec and spec.origin:
            pkg_dir = Path(spec.origin).resolve().parent
            for parent in (pkg_dir, pkg_dir.parent):
                for pattern in ("COPYING*", "LICENSE*"):
                    for match in sorted(parent.glob(pattern)):
                        if match.is_file() and not match.is_symlink():
                            seen.append(match)
                if seen:
                    break

    for src in seen:
        dest = licenses_dir / f"pyinstaller-{src.name}"
        if not dest.exists():
            shutil.copy2(src, dest)


def _collect_distro_notices(licenses_dir: Path, doc_root: Path = Path("/usr/share/doc")) -> None:
    if not doc_root.is_dir():
        return
    distro_dir = licenses_dir / "distro"
    for pkg_dir in sorted(doc_root.iterdir()):
        if pkg_dir.is_symlink() or not pkg_dir.is_dir():
            continue
        copyright_file = pkg_dir / "copyright"
        if copyright_file.is_file() and not copyright_file.is_symlink():
            target_dir = distro_dir / pkg_dir.name
            target_dir.mkdir(parents=True, exist_ok=True)
            shutil.copy2(copyright_file, target_dir / "copyright")


def _tar_reset_owner(tarinfo: tarfile.TarInfo) -> tarfile.TarInfo:
    tarinfo.uid = 0
    tarinfo.gid = 0
    tarinfo.uname = ""
    tarinfo.gname = ""
    return tarinfo


def build_source_archive(project_root: Path, output_dir: Path, version: str) -> Path:
    """Create the matching source archive using an explicit file/directory whitelist."""
    archive_name = f"kuai-terminal-{version}-source"
    output_path = output_dir / f"{archive_name}.tar.gz"
    output_dir.mkdir(parents=True, exist_ok=True)

    with tarfile.open(output_path, "w:gz") as tar:
        for rel_file in SOURCE_FILES:
            src = project_root / rel_file
            if not src.is_file():
                raise FileNotFoundError(f"Missing required source file: {src}")
            tar.add(src, arcname=f"{archive_name}/{rel_file}", recursive=False, filter=_tar_reset_owner)

        for rel_dir in SOURCE_DIRS:
            src_dir = project_root / rel_dir
            if not src_dir.is_dir():
                raise FileNotFoundError(f"Missing required source directory: {src_dir}")
            for root, dirnames, filenames in os.walk(src_dir):
                dirnames[:] = sorted(d for d in dirnames if d not in EXCLUDED_DIR_NAMES)
                root_path = Path(root)
                rel_root = root_path.relative_to(project_root).as_posix()
                tar.add(root_path, arcname=f"{archive_name}/{rel_root}", recursive=False, filter=_tar_reset_owner)
                for filename in sorted(filenames):
                    if filename.endswith(EXCLUDED_SUFFIXES):
                        continue
                    file_path = root_path / filename
                    rel_path = file_path.relative_to(project_root).as_posix()
                    tar.add(file_path, arcname=f"{archive_name}/{rel_path}", recursive=False, filter=_tar_reset_owner)

    return output_path


def run_pyinstaller(project_root: Path, task_dir: Path) -> Path:
    """Run already-installed PyInstaller in onedir mode inside task_dir."""
    if importlib.util.find_spec("PyInstaller") is None:
        raise RuntimeError("PyInstaller is not installed in the current Python environment")

    dist_dir = task_dir / "dist"
    work_dir = task_dir / "work"
    spec_dir = task_dir / "spec"
    entry_script = project_root / "tools" / "standalone_entry.py"
    if not entry_script.is_file():
        raise FileNotFoundError(f"Missing entry script: {entry_script}")

    cmd = [
        sys.executable,
        "-m",
        "PyInstaller",
        "--onedir",
        "--noconfirm",
        "--clean",
        "--name",
        "kuai",
        "--paths",
        str(project_root),
        "--collect-data",
        "kuai_terminal",
        "--distpath",
        str(dist_dir),
        "--workpath",
        str(work_dir),
        "--specpath",
        str(spec_dir),
        str(entry_script),
    ]
    if sys.platform == "darwin":
        cmd[3:3] = ["--target-arch", platform.machine()]
    subprocess.run(cmd, check=True)

    app_dir = dist_dir / "kuai"
    if not (app_dir / "kuai").is_file() or not (app_dir / "_internal").is_dir():
        raise RuntimeError(f"Expected PyInstaller onedir output under {app_dir}")
    return app_dir


def stage_release_bundle(
    project_root: Path,
    app_dir: Path,
    bundle_root: Path,
    version: str,
    min_glibc: str,
    include_distro_notices: bool = True,
    system="Linux",
    machine="x86_64",
    min_macos="",
) -> Path:
    """Populate the release directory layout and write SHA256SUMS."""
    bundle_root.mkdir(parents=True, exist_ok=True)
    shutil.copytree(app_dir, bundle_root / "app", symlinks=True)

    install_text = render_install_script(project_root / "tools" / "install.sh", min_glibc, system, machine, min_macos)
    install_dest = bundle_root / "install.sh"
    install_dest.write_bytes(install_text.encode("utf-8"))
    install_dest.chmod(0o755)

    shutil.copy2(project_root / "LICENSE", bundle_root / "LICENSE")
    shutil.copy2(project_root / "README.md", bundle_root / "README.md")
    (bundle_root / "VERSION").write_bytes(f"{version}\n".encode("utf-8"))

    licenses_dir = bundle_root / "licenses"
    licenses_dir.mkdir(exist_ok=True)
    _collect_python_license(licenses_dir)
    _collect_pyinstaller_license(licenses_dir)
    if include_distro_notices:
        _collect_distro_notices(licenses_dir)

    sums = compute_sha256sums(bundle_root)
    (bundle_root / "SHA256SUMS").write_bytes(sums.encode("utf-8"))
    return bundle_root


def pack_release_archive(bundle_root: Path, output_dir: Path) -> Path:
    """Pack staged bundle_root into <output_dir>/<bundle_root.name>.tar.gz."""
    output_dir.mkdir(parents=True, exist_ok=True)
    output_path = output_dir / f"{bundle_root.name}.tar.gz"
    with tarfile.open(output_path, "w:gz") as tar:
        tar.add(bundle_root, arcname=bundle_root.name, filter=_tar_reset_owner)
    return output_path


def main(argv: list[str] | None = None) -> int:
    project_root = Path(__file__).resolve().parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=project_root / "dist",
        help="Directory for output .tar.gz archives (default: <repo>/dist)",
    )
    parser.add_argument(
        "--work-dir",
        type=Path,
        default=None,
        help="Optional task build directory for PyInstaller work/dist/staging (default: temporary directory)",
    )
    parser.add_argument(
        "--min-glibc",
        default=None,
        help="Override minimum glibc version (default: detected via `getconf GNU_LIBC_VERSION`)",
    )
    parser.add_argument(
        "--no-distro-notices",
        action="store_true",
        help="Omit /usr/share/doc/*/copyright third-party notices from the binary bundle",
    )
    parser.add_argument(
        "--source-only",
        action="store_true",
        help="Build only the matching source archive without running PyInstaller",
    )
    args = parser.parse_args(argv)

    version = read_project_version(project_root / "pyproject.toml")
    output_dir = args.output_dir.resolve()

    source_archive = build_source_archive(project_root, output_dir, version)
    print(f"Built source archive: {source_archive}")

    if args.source_only:
        return 0

    target, system, machine = build_platform()
    min_glibc = (args.min_glibc or detect_build_glibc()) if system == "Linux" else ""
    # Match the macOS runners used for native build and runtime verification.
    min_macos = "15.0" if system == "Darwin" else ""
    if args.work_dir is not None:
        task_dir = args.work_dir.resolve()
        task_dir.mkdir(parents=True, exist_ok=True)
        cleanup_ctx = None
    else:
        cleanup_ctx = tempfile.TemporaryDirectory(prefix="kuai-standalone-")
        task_dir = Path(cleanup_ctx.name)

    try:
        app_dir = run_pyinstaller(project_root, task_dir)
        bundle_name = f"kuai-terminal-{version}-{target}"
        bundle_root = stage_release_bundle(
            project_root=project_root,
            app_dir=app_dir,
            bundle_root=task_dir / "stage" / bundle_name,
            version=version,
            min_glibc=min_glibc,
            include_distro_notices=not args.no_distro_notices,
            system=system,
            machine=machine,
            min_macos=min_macos,
        )
        release_archive = pack_release_archive(bundle_root, output_dir)
        print(f"Built release archive: {release_archive}")
    finally:
        if cleanup_ctx is not None:
            cleanup_ctx.cleanup()

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
