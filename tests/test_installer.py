import hashlib
import importlib.util
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
INSTALL_SH = REPO_ROOT / "tools" / "install.sh"
BUILD_SCRIPT = REPO_ROOT / "tools" / "build_standalone.py"


def _load_build_module():
    spec = importlib.util.spec_from_file_location("build_standalone", BUILD_SCRIPT)
    module = importlib.util.module_from_spec(spec)
    sys.modules["build_standalone"] = module
    spec.loader.exec_module(module)
    return module


def _write_sha256sums(bundle_dir: Path) -> None:
    lines = []
    for path in sorted(bundle_dir.rglob("*"), key=lambda p: p.relative_to(bundle_dir).as_posix()):
        if path.is_symlink() or not path.is_file():
            continue
        rel = path.relative_to(bundle_dir).as_posix()
        if rel == "SHA256SUMS":
            continue
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        lines.append(f"{digest}  {rel}")
    (bundle_dir / "SHA256SUMS").write_bytes(("\n".join(lines) + "\n").encode("utf-8"))


class BuildStandaloneTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.build = _load_build_module()

    def test_reads_pyproject_version(self):
        version = self.build.read_project_version(REPO_ROOT / "pyproject.toml")
        self.assertRegex(version, r"^\d+\.\d+(?:\.\d+)?$")

        with tempfile.TemporaryDirectory() as tmp:
            pp = Path(tmp) / "pyproject.toml"
            pp.write_text('[project]\nname = "kuai-terminal"\nversion = "0.3.0"\n', encoding="utf-8")
            self.assertEqual(self.build.read_project_version(pp), "0.3.0")

    def test_build_platform_selects_supported_release_targets(self):
        for host_system, machine, target in (
            ("linux", "x86_64", ("linux-x86_64", "Linux", "x86_64")),
            ("darwin", "arm64", ("macos-arm64", "Darwin", "arm64")),
            ("darwin", "x86_64", ("macos-x86_64", "Darwin", "x86_64")),
        ):
            with self.subTest(host_system=host_system, machine=machine):
                self.assertEqual(self.build.build_platform(host_system, machine), target)

        for host_system, machine in (("linux", "aarch64"), ("win32", "x86_64")):
            with self.subTest(host_system=host_system, machine=machine):
                with self.assertRaises(RuntimeError):
                    self.build.build_platform(host_system, machine)

    def test_source_archive_respects_whitelist_and_excludes_extras(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            out = Path(tmp) / "out"
            for rel in ("README.md", "LICENSE", "pyproject.toml"):
                (root / rel).parent.mkdir(parents=True, exist_ok=True)
                (root / rel).write_text(f"{rel}\n", encoding="utf-8")
            for rel in (
                "kuai_terminal/__init__.py",
                "kuai_terminal/assets/manifest.json",
                "kuai_terminal/__pycache__/x.pyc",
                "tests/test_installer.py",
                "tests/__pycache__/y.pyc",
                "tools/build_standalone.py",
                "tools/install.sh",
                "tools/standalone_entry.py",
                ".git/HEAD",
                "verification/notes.txt",
                "dist/old.tar.gz",
            ):
                target = root / rel
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_text("data\n", encoding="utf-8")

            archive = self.build.build_source_archive(root, out, "0.3.0")
            self.assertEqual(archive.name, "kuai-terminal-0.3.0-source.tar.gz")
            with tarfile.open(archive, "r:gz") as tar:
                names = set(tar.getnames())

            self.assertIn("kuai-terminal-0.3.0-source/README.md", names)
            self.assertIn("kuai-terminal-0.3.0-source/LICENSE", names)
            self.assertIn("kuai-terminal-0.3.0-source/pyproject.toml", names)
            self.assertIn("kuai-terminal-0.3.0-source/kuai_terminal/assets/manifest.json", names)
            self.assertIn("kuai-terminal-0.3.0-source/tests/test_installer.py", names)
            self.assertIn("kuai-terminal-0.3.0-source/tools/install.sh", names)
            for forbidden in (".git", "verification", "dist", "__pycache__", ".pyc"):
                self.assertFalse(any(forbidden in n for n in names), f"Unexpected {forbidden} in {names}")

    def test_stage_release_bundle_layout_and_checksums(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            app_dir = tmp_path / "pyinstaller-dist" / "kuai"
            (app_dir / "_internal").mkdir(parents=True)
            (app_dir / "kuai").write_text("#!/bin/sh\necho fake\n", encoding="utf-8")
            (app_dir / "_internal" / "data.txt").write_text("asset\n", encoding="utf-8")

            bundle_root = tmp_path / "stage" / "kuai-terminal-0.3.0-linux-x86_64"
            self.build.stage_release_bundle(
                project_root=REPO_ROOT,
                app_dir=app_dir,
                bundle_root=bundle_root,
                version="0.3.0",
                min_glibc="2.36",
                include_distro_notices=False,
            )

            self.assertTrue((bundle_root / "app" / "kuai").is_file())
            self.assertTrue((bundle_root / "app" / "_internal" / "data.txt").is_file())
            self.assertTrue((bundle_root / "LICENSE").is_file())
            self.assertTrue((bundle_root / "README.md").is_file())
            self.assertEqual((bundle_root / "VERSION").read_text(encoding="utf-8"), "0.3.0\n")

            staged_install = (bundle_root / "install.sh").read_text(encoding="utf-8")
            self.assertIn('MIN_GLIBC="${KUAI_MIN_GLIBC:-2.36}"', staged_install)
            self.assertIn('REQUIRED_OS="Linux"', staged_install)
            self.assertIn('REQUIRED_ARCH="x86_64"', staged_install)

            sums_text = (bundle_root / "SHA256SUMS").read_text(encoding="utf-8")
            self.assertIn("  app/kuai\n", sums_text)
            self.assertIn("  install.sh\n", sums_text)
            self.assertIn("  VERSION\n", sums_text)
            self.assertNotIn("SHA256SUMS", sums_text)
            self.assertNotIn(str(tmp_path), sums_text)

    def test_stage_macos_release_bundle_injects_platform_requirements(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            app_dir = root / "kuai"
            app_dir.mkdir()
            (app_dir / "kuai").write_text("#!/bin/sh\necho fake\n", encoding="utf-8")

            for machine in ("arm64", "x86_64"):
                with self.subTest(machine=machine):
                    bundle_root = root / f"kuai-terminal-3.1-macos-{machine}"
                    self.build.stage_release_bundle(
                        project_root=REPO_ROOT,
                        app_dir=app_dir,
                        bundle_root=bundle_root,
                        version="3.1",
                        min_glibc="",
                        include_distro_notices=False,
                        system="Darwin",
                        machine=machine,
                        min_macos="14.0",
                    )
                    staged_install = (bundle_root / "install.sh").read_text(encoding="utf-8")
                    self.assertIn('REQUIRED_OS="Darwin"', staged_install)
                    self.assertIn(f'REQUIRED_ARCH="{machine}"', staged_install)
                    self.assertIn('MIN_MACOS="14.0"', staged_install)
                    self.assertIn('MIN_GLIBC="${KUAI_MIN_GLIBC:-}"', staged_install)
                    self.assertEqual((bundle_root / "VERSION").read_text(encoding="utf-8"), "3.1\n")


@unittest.skipUnless(os.name == "posix" and shutil.which("sh"), "POSIX sh required for install.sh tests")
class InstallerPosixTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.build = _load_build_module()

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.home = self.root / "home"
        self.home.mkdir()
        self.shim_bin = self.root / "shims"
        self.shim_bin.mkdir()
        self._set_platform_shims("Linux", "x86_64", "glibc 2.36")

    def _set_platform_shims(
        self, os_name: str, arch_name: str, glibc_line: str | None, macos_version: str = ""
    ) -> None:
        uname = self.shim_bin / "uname"
        uname.write_text(
            f'#!/bin/sh\nif [ "$1" = "-s" ]; then printf "%s\\n" "{os_name}"; '
            f'elif [ "$1" = "-m" ]; then printf "%s\\n" "{arch_name}"; '
            f'else /bin/uname "$@"; fi\n',
            encoding="utf-8",
        )
        uname.chmod(0o755)

        getconf = self.shim_bin / "getconf"
        if glibc_line is None:
            getconf.write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
        else:
            getconf.write_text(
                f'#!/bin/sh\nif [ "$1" = "GNU_LIBC_VERSION" ]; then printf "%s\\n" "{glibc_line}"; '
                f'else exit 1; fi\n',
                encoding="utf-8",
            )
        getconf.chmod(0o755)

        sw_vers = self.shim_bin / "sw_vers"
        sw_vers.write_text(
            f'#!/bin/sh\nif [ "$1" = "-productVersion" ]; then printf "%s\\n" "{macos_version}"; '
            'else exit 1; fi\n',
            encoding="utf-8",
        )
        sw_vers.chmod(0o755)

        mv = self.shim_bin / "mv"
        native_mv_flag = "-fh" if sys.platform == "darwin" else "-Tf"
        target_mv_flag = "-fh" if os_name == "Darwin" else "-Tf"
        if native_mv_flag != target_mv_flag:
            mv.write_text(
                f'#!/bin/sh\nif [ "$1" = "{target_mv_flag}" ]; then '
                f'shift; set -- "{native_mv_flag}" "$@"; fi\n'
                f'exec "{shutil.which("mv")}" "$@"\n',
                encoding="utf-8",
            )
            mv.chmod(0o755)
        else:
            mv.unlink(missing_ok=True)

    def _make_bundle(
        self, bundle_dir: Path, version: str = "0.3.0",
        *, system: str = "Linux", machine: str = "x86_64", min_macos: str = "",
    ) -> Path:
        (bundle_dir / "app" / "_internal").mkdir(parents=True, exist_ok=True)
        exe = bundle_dir / "app" / "kuai"
        exe.write_text(
            f'#!/bin/sh\nprintf "kuai-%s %s\\n" "{version}" "$*"\n',
            encoding="utf-8",
        )
        exe.chmod(0o755)
        (bundle_dir / "app" / "_internal" / "marker.txt").write_text(f"v{version}\n", encoding="utf-8")
        shutil.copy2(REPO_ROOT / "LICENSE", bundle_dir / "LICENSE")
        shutil.copy2(REPO_ROOT / "README.md", bundle_dir / "README.md")
        (bundle_dir / "VERSION").write_text(f"{version}\n", encoding="utf-8")
        installer = bundle_dir / "install.sh"
        installer.write_text(
            self.build.render_install_script(
                INSTALL_SH, "", system=system, machine=machine, min_macos=min_macos
            ),
            encoding="utf-8",
        )
        installer.chmod(0o755)
        _write_sha256sums(bundle_dir)
        return bundle_dir

    def _run_install(self, bundle_dir: Path, args: list[str] | None = None,
                     home: Path | None = None, min_glibc: str = "2.36",
                     command_path: str | None = None) -> subprocess.CompletedProcess:
        env = dict(os.environ)
        env["HOME"] = str(home or self.home)
        env["PATH"] = f"{self.shim_bin}:{command_path or env.get('PATH', '/usr/bin:/bin')}"
        env["KUAI_MIN_GLIBC"] = min_glibc
        return subprocess.run(
            [shutil.which("sh"), str(bundle_dir / "install.sh"), *(args or [])],
            env=env,
            capture_output=True,
            text=True,
        )

    def test_default_prefix_preserves_config_and_shell_profiles(self):
        bundle = self._make_bundle(self.root / "bundle", "0.3.0")
        cfg_file = self.home / ".config" / "kuai-terminal" / "config.json"
        cfg_file.parent.mkdir(parents=True)
        cfg_file.write_text('{"scope": "manual", "loops": 2}\n', encoding="utf-8")
        bashrc = self.home / ".bashrc"
        bashrc.write_text("export FOO=1\n", encoding="utf-8")

        res = self._run_install(bundle)
        self.assertEqual(res.returncode, 0, res.stderr)

        prefix = self.home / ".local"
        bin_link = prefix / "bin" / "kuai"
        current_link = prefix / "share" / "kuai-terminal" / "current"
        version_exe = prefix / "share" / "kuai-terminal" / "versions" / "0.3.0" / "kuai"

        self.assertTrue(version_exe.is_file())
        self.assertEqual(os.readlink(current_link), "versions/0.3.0")
        self.assertEqual(os.readlink(bin_link), "../share/kuai-terminal/current/kuai")

        run_res = subprocess.run([str(bin_link), "--version"], capture_output=True, text=True)
        self.assertEqual(run_res.returncode, 0)
        self.assertEqual(run_res.stdout.strip(), "kuai-0.3.0 --version")

        self.assertEqual(cfg_file.read_text(encoding="utf-8"), '{"scope": "manual", "loops": 2}\n')
        self.assertEqual(bashrc.read_text(encoding="utf-8"), "export FOO=1\n")
        self.assertFalse((self.home / ".zshrc").exists())

    def test_repeat_install_and_version_upgrade_are_idempotent(self):
        bundle_30 = self._make_bundle(self.root / "b30", "0.3.0")
        prefix = self.root / "custom-prefix"

        res1 = self._run_install(bundle_30, ["--prefix", str(prefix)])
        self.assertEqual(res1.returncode, 0, res1.stderr)
        res2 = self._run_install(bundle_30, ["--prefix", str(prefix)])
        self.assertEqual(res2.returncode, 0, res2.stderr)

        bundle_31 = self._make_bundle(self.root / "b31", "0.3.1")
        res3 = self._run_install(bundle_31, ["--prefix", str(prefix)])
        self.assertEqual(res3.returncode, 0, res3.stderr)

        self.assertEqual(os.readlink(prefix / "share" / "kuai-terminal" / "current"), "versions/0.3.1")
        self.assertTrue((prefix / "share" / "kuai-terminal" / "versions" / "0.3.0" / "kuai").is_file())
        self.assertTrue((prefix / "share" / "kuai-terminal" / "versions" / "0.3.1" / "kuai").is_file())

    def test_refuses_foreign_binary_and_foreign_symlink(self):
        bundle = self._make_bundle(self.root / "bundle", "0.3.0")

        prefix_file = self.root / "prefix-file"
        (prefix_file / "bin").mkdir(parents=True)
        foreign_bin = prefix_file / "bin" / "kuai"
        foreign_bin.write_text("#!/bin/sh\necho pip\n", encoding="utf-8")
        res_file = self._run_install(bundle, ["--prefix", str(prefix_file)])
        self.assertNotEqual(res_file.returncode, 0)
        self.assertIn("pipx", res_file.stderr)
        self.assertEqual(foreign_bin.read_text(encoding="utf-8"), "#!/bin/sh\necho pip\n")

        prefix_sym = self.root / "prefix-sym"
        (prefix_sym / "bin").mkdir(parents=True)
        pipx_target = "/home/user/.local/pipx/venvs/kuai-terminal/bin/kuai"
        (prefix_sym / "bin" / "kuai").symlink_to(pipx_target)
        res_sym = self._run_install(bundle, ["--prefix", str(prefix_sym)])
        self.assertNotEqual(res_sym.returncode, 0)
        self.assertIn("pipx", res_sym.stderr)
        self.assertEqual(os.readlink(prefix_sym / "bin" / "kuai"), pipx_target)

    def test_same_version_content_cannot_replace_installed_files(self):
        bundle = self._make_bundle(self.root / "original")
        prefix = self.root / "prefix"
        self.assertEqual(self._run_install(bundle, ["--prefix", str(prefix)]).returncode, 0)
        executable = prefix / "share/kuai-terminal/versions/0.3.0/kuai"
        original = executable.read_bytes()
        changed = self._make_bundle(self.root / "changed")
        (changed / "app/kuai").write_text("#!/bin/sh\necho changed\n", encoding="utf-8")
        _write_sha256sums(changed)
        result = self._run_install(changed, ["--prefix", str(prefix)])
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(executable.read_bytes(), original)

    def test_rejects_corrupt_payload(self):
        bundle = self._make_bundle(self.root / "bundle", "0.3.0")
        (bundle / "app" / "kuai").write_text("#!/bin/sh\necho tampered\n", encoding="utf-8")
        prefix = self.root / "corrupt-prefix"
        res = self._run_install(bundle, ["--prefix", str(prefix)])
        self.assertNotEqual(res.returncode, 0)
        self.assertIn("checksum", res.stderr.lower())
        self.assertFalse(prefix.exists())

    def test_rejects_unsupported_arch_and_older_glibc(self):
        bundle = self._make_bundle(self.root / "bundle", "0.3.0")
        prefix = self.root / "bad-platform-prefix"

        self._set_platform_shims("Linux", "aarch64", "glibc 2.36")
        res_arch = self._run_install(bundle, ["--prefix", str(prefix)])
        self.assertNotEqual(res_arch.returncode, 0)
        self.assertIn("x86_64", res_arch.stderr)
        self.assertFalse(prefix.exists())

        self._set_platform_shims("Linux", "x86_64", "glibc 2.31")
        res_glibc = self._run_install(bundle, ["--prefix", str(prefix)], min_glibc="2.36")
        self.assertNotEqual(res_glibc.returncode, 0)
        self.assertIn("2.36", res_glibc.stderr)
        self.assertFalse(prefix.exists())

    def test_macos_bundles_install_on_their_matching_architecture(self):
        for machine in ("arm64", "x86_64"):
            with self.subTest(machine=machine):
                self._set_platform_shims("Darwin", machine, None, "14.0")
                bundle = self._make_bundle(
                    self.root / f"bundle-{machine}", "3.1",
                    system="Darwin", machine=machine, min_macos="14.0",
                )
                prefix = self.root / f"prefix-{machine}"
                for _ in range(2):
                    result = self._run_install(bundle, ["--prefix", str(prefix)], min_glibc="")
                    self.assertEqual(result.returncode, 0, result.stderr)

                run = subprocess.run(
                    [str(prefix / "bin" / "kuai"), "--version"], capture_output=True, text=True
                )
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertEqual(run.stdout.strip(), "kuai-3.1 --version")

    @unittest.skipUnless(shutil.which("shasum"), "shasum required to verify checksum fallback")
    def test_installs_and_reinstalls_with_shasum_fallback(self):
        command_dir = self.root / "commands"
        command_dir.mkdir()
        for command in (
            "basename", "chmod", "cp", "dirname", "find", "grep", "ln", "mkdir",
            "mktemp", "mv", "readlink", "rm", "shasum", "tr",
        ):
            (command_dir / command).symlink_to(shutil.which(command))

        bundle = self._make_bundle(self.root / "bundle")
        for _ in range(2):
            result = self._run_install(bundle, command_path=str(command_dir))
            self.assertEqual(result.returncode, 0, result.stderr)

    def test_macos_bundle_rejects_wrong_platform_and_older_macos(self):
        bundle = self._make_bundle(
            self.root / "macos-bundle", "3.1",
            system="Darwin", machine="arm64", min_macos="14.0",
        )
        prefix = self.root / "unsupported-prefix"

        for system, machine, macos_version, expected in (
            ("Linux", "x86_64", "", "Darwin arm64"),
            ("Darwin", "x86_64", "14.0", "Darwin arm64"),
            ("Darwin", "arm64", "13.6.9", "14.0"),
        ):
            with self.subTest(system=system, machine=machine, macos_version=macos_version):
                self._set_platform_shims(system, machine, None, macos_version)
                result = self._run_install(bundle, ["--prefix", str(prefix)], min_glibc="")
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(expected, result.stderr)
                self.assertFalse(prefix.exists())

    def test_paths_with_spaces(self):
        spaced_home = self.root / "home with spaces"
        spaced_home.mkdir()
        spaced_bundle = self._make_bundle(self.root / "bundle dir with spaces", "0.3.0")
        spaced_prefix = self.root / "install prefix with spaces"

        res = self._run_install(spaced_bundle, ["--prefix", str(spaced_prefix)], home=spaced_home)
        self.assertEqual(res.returncode, 0, res.stderr)

        run_res = subprocess.run([str(spaced_prefix / "bin" / "kuai"), "hello"], capture_output=True, text=True)
        self.assertEqual(run_res.returncode, 0)
        self.assertEqual(run_res.stdout.strip(), "kuai-0.3.0 hello")
