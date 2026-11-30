"""Install and exercise a release archive on its native CI runner."""
import errno
import fcntl
import os
from pathlib import Path
import pty
import struct
import subprocess
import sys
import tarfile
import tempfile
import termios
import time
import select


def controlling_terminal():
    os.setsid()
    fcntl.ioctl(0, termios.TIOCSCTTY, 0)


def main():
    archive = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory(prefix="kuai-smoke-") as tmp:
        root = Path(tmp)
        with tarfile.open(archive) as tar:
            tar.extractall(root, filter="data")
        bundle = root / archive.name.removesuffix(".tar.gz")
        home = root / "home"
        home.mkdir()
        for name in (".bashrc", ".zshrc", ".profile"):
            (home / name).write_text("# preserved\n")
        env = {**os.environ, "HOME": str(home), "XDG_CONFIG_HOME": str(home / ".config"),
               "TERM": "xterm-256color", "COLORTERM": "truecolor"}
        prefix = root / "prefix with spaces"
        command = ["sh", str(bundle / "install.sh"), "--prefix", str(prefix)]
        subprocess.run(command, env=env, check=True)
        subprocess.run(command, env=env, check=True)
        executable = prefix / "bin/kuai"
        version = subprocess.check_output([str(executable), "--version"], env=env, text=True).strip()
        assert version == (bundle / "VERSION").read_text().strip(), version
        subprocess.run([str(executable), "--help"], env=env, stdout=subprocess.DEVNULL, check=True)
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 100, 0, 0))
        process = subprocess.Popen([str(executable), "--seconds-per-turn", "0.3", "--clear",
                                    "--glyph", "quadrant", "--color", "truecolor"],
                                   stdin=slave, stdout=slave, stderr=slave, env=env,
                                   preexec_fn=controlling_terminal)
        os.close(slave)
        output = bytearray()
        deadline = time.monotonic() + 60
        try:
            while time.monotonic() < deadline:
                if select.select([master], [], [], 0.2)[0]:
                    try:
                        data = os.read(master, 65536)
                    except OSError as exc:
                        if exc.errno == errno.EIO:
                            break
                        raise
                    if not data:
                        break
                    output.extend(data)
                elif process.poll() is not None:
                    break
            assert process.wait(timeout=5) == 0, output[-2000:]
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
            os.close(master)
        assert b"\x1b[?1049h" in output and b"\x1b[?1049l" in output, output[-2000:]
        assert b"\x1b[38;2;" in output, "Missing truecolor animation"
        for name in (".bashrc", ".zshrc", ".profile"):
            assert (home / name).read_text() == "# preserved\n"
        print(f"Native standalone smoke test passed: {version}, {len(output)} terminal bytes")


if __name__ == "__main__":
    main()
