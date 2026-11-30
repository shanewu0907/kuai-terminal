import os
import shutil
import subprocess
import tempfile
import unittest
from unittest import mock
from pathlib import Path

from kuai_terminal import hook


class HookTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.rc = Path(tmp.name) / ".bashrc"

    def test_roundtrip_idempotent_and_backup(self):
        for raw in (b"", b"a=1\n", b"a=1", b"a\r\n\xff\x00b", b"\n\n"):
            with self.subTest(raw):
                self.rc.write_bytes(raw)
                changed, backup = hook.install(self.rc)
                self.assertTrue(changed)
                self.assertEqual(backup.read_bytes(), raw)
                installed = self.rc.read_bytes()
                self.assertTrue(installed.startswith(raw))
                self.assertEqual(hook.install(self.rc), (False, None))
                self.assertEqual(self.rc.read_bytes(), installed)
                self.assertTrue(hook.uninstall(self.rc)[0])
                self.assertEqual(self.rc.read_bytes(), raw)
                self.assertEqual(hook.uninstall(self.rc), (False, None))

    def test_missing_file(self):
        self.assertEqual(hook.uninstall(self.rc), (False, None))
        self.assertFalse(self.rc.exists())
        self.assertEqual(hook.install(self.rc), (True, None))

    def test_text_after_block_survives(self):
        data = hook.with_block(b"a") + b"later\n"
        self.assertEqual(hook.without_block(data), b"a\nlater\n")

    def test_replaces_old_executable(self):
        old = hook.with_block(b"a\n", "/old/python")
        new = hook.with_block(old, "/new/python")
        self.assertEqual(new.count(hook.BEGIN), 1)
        self.assertNotIn(b"/old/", new)

    def test_frozen_hook_uses_executable_startup_argument(self):
        with mock.patch.object(hook.sys, "frozen", True, create=True), mock.patch.object(hook.os.path, "abspath", return_value="/opt/kuai/kuai"):
            data = hook.block(executable="/opt/kuai/kuai")
        self.assertIn(b"/opt/kuai/kuai --startup", data)
        self.assertNotIn(b" -c ", data)

    def test_damaged_markers_refused(self):
        good = hook.with_block(b"")
        for raw in (hook.BEGIN + b"\n", hook.END + b"\n", good + good,
                    hook.BEGIN + b"\nkeep\n" + good, good.replace(hook.END, b"")):
            with self.subTest(raw):
                self.rc.write_bytes(raw)
                for action in (hook.install, hook.uninstall):
                    with self.assertRaises(hook.HookError):
                        action(self.rc)
                self.assertEqual(self.rc.read_bytes(), raw)

    def test_concurrent_change_aborts(self):
        self.rc.write_bytes(b"one\n")

        def change(data):
            self.rc.write_bytes(b"other\n")
            return hook.with_block(data)
        with self.assertRaises(hook.HookError):
            hook.update(self.rc, change)
        self.assertEqual(self.rc.read_bytes(), b"other\n")
        self.assertFalse(list(self.rc.parent.glob(".kuai-*")))

    def test_shell_selection(self):
        self.assertEqual(hook.rc_path(None, {"SHELL": "/bin/bash"}).name, ".bashrc")
        self.assertEqual(hook.rc_path("zsh", {"SHELL": "/bin/bash"}).name, ".zshrc")
        with self.assertRaises(hook.HookError):
            hook.rc_path(None, {"SHELL": "/bin/fish"})

    @unittest.skipUnless(os.name == "posix", "POSIX only")
    def test_mode_and_symlink_preserved(self):
        real = self.rc.with_name("real")
        real.write_bytes(b"x\n")
        real.chmod(0o600)
        self.rc.symlink_to(real)
        hook.install(self.rc)
        self.assertTrue(self.rc.is_symlink())
        self.assertEqual(real.stat().st_mode & 0o777, 0o600)

    @unittest.skipUnless(os.name == "posix", "POSIX only")
    def test_shell_syntax(self):
        self.rc.write_bytes(hook.with_block(b"", "/a path/it's/python"))
        for shell in filter(shutil.which, ("bash", "zsh")):
            subprocess.run([shell, "-n", str(self.rc)], check=True)


if __name__ == "__main__":
    unittest.main()
