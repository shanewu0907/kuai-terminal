"""Linux integration checks. Run with an absolute or relative kuai executable."""
import fcntl
import hashlib
import json
import os
import pty
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
from pathlib import Path

exe = str(Path(sys.argv[1]).resolve())
enter = b"\x1b[?1049h"
leave = b"\x1b[?1049l"
done = b"\x1b[?25h"
sync = b"\x1b[?2026l"


def run(*args, data=b"", code=0):
    p = subprocess.run([exe, *args], env=env, input=data, capture_output=True, timeout=6)
    assert p.returncode == code, (args, p.stderr)
    return p.stdout


def terminal(args, action=None, code=0, shell=False, environment=None, reply=None):
    master, slave = pty.openpty()

    def resize(cols, rows):
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

    def setup():
        os.setsid()
        fcntl.ioctl(0, termios.TIOCSCTTY, 0)

    resize(90 if args == ["cfg"] else 42, 25)
    original = termios.tcgetattr(slave)
    command = ["bash", "--noprofile", "--rcfile", str(rc), "-ic", "printf SHELL_OK"] if shell else [exe, *args]
    result = bytearray()
    with subprocess.Popen(command, env=environment or env, stdin=slave, stdout=slave, stderr=slave,
                          preexec_fn=setup) as child:
        try:
            start = time.monotonic()
            while True:
                assert time.monotonic() - start < 6, (command, action, result[-80:])
                if not select.select([master], [], [], .025)[0]:
                    if child.poll() is not None:
                        break
                    continue
                result.extend(os.read(master, 65536))
                if reply and b"\x1b[c" in result:
                    if isinstance(reply, list):
                        if reply[0][0] in result:
                            os.write(master,reply.pop(0)[1])
                    else:
                        os.write(master, reply)
                        reply = None
                if action is not None and sync in result:
                    if action == "key":
                        os.write(master, b"x")
                    elif action == "menu":
                        os.write(master, b"\r\r\x1b[B\r\x1b[Dq")
                    elif action == "resize":
                        resize(26, 16)
                    else:
                        child.send_signal(action)
                    action = None
            assert child.returncode == code, (child.returncode, code, result[-100:])
            assert action is None
            assert termios.tcgetattr(slave) == original, "terminal settings changed"
        finally:
            if child.poll() is None:
                child.kill()
            os.close(master)
            os.close(slave)
    return bytes(result)


with tempfile.TemporaryDirectory(dir=Path.cwd()) as folder:
    home = Path(folder)
    env = dict(HOME=folder, XDG_CONFIG_HOME=str(home / ".config"), SHELL="/bin/bash",
               TERM="xterm-256color", PATH="/usr/bin:/bin", LANG="C.UTF-8",
               SSH_CONNECTION=os.environ.get("SSH_CONNECTION", "test"))
    rc = home / ".bashrc"
    original = b"# isolated shell\r\nexport TEST_VAR=1"
    rc.write_bytes(original)
    before = hashlib.sha256(original).hexdigest()
    run("configure", data=b"ssh\n0.3\n1\nauto\nn\ny\n256\nhalf\ngreen\n")
    cfg = home / ".config/kuai-terminal/config.json"
    assert json.loads(cfg.read_bytes())["scope"] == "ssh"
    local = env.copy()
    del local["SSH_CONNECTION"]
    baseline = terminal([], shell=True, environment=local)
    run("install-hook")
    installed = rc.read_bytes()
    run("install-hook")
    assert rc.read_bytes() == installed and len(list(home.glob(".bashrc.kuai-backup-*"))) == 1
    assert run("--startup") == b""
    assert run("--static") == b"Kuai Kuai\n"
    assert run("--height", "1", code=2) == b""
    login = terminal([], shell=True)
    assert enter in login and leave in login and done in login and login.endswith(b"SHELL_OK"), login[-100:]
    local_output = terminal([], shell=True, environment=local)
    assert local_output == baseline, local_output[:200]
    assert terminal(["--startup"], environment=dict(env, TERM="dumb")) == b""
    assert terminal(["--startup"]) == b""
    second = dict(env, SSH_CONNECTION="second")
    assert terminal(["--startup"], action=signal.SIGTERM, environment=second).endswith(done)
    assert terminal(["--startup"], environment=dict(env, SSH_CONNECTION="third", TMUX="nested")) == b""
    run("conf", "s", "playback", "cooldown")
    assert enter in terminal(["--startup"])
    assert terminal(["--startup"], environment=second) == b""
    run("conf", "s", "playback", "always")
    assert enter in terminal(["--startup"])
    assert enter in terminal(["--startup"])
    print("SSH scope, interactive Bash, non-TTY, dumb terminal and startup exit OK")
    for mode in ("truecolor", "256", "mono"):
        for glyph in ("half", "quadrant", "sextant"):
            frame = terminal(["--static", "--glyph", glyph, "--color", mode])
            assert enter not in frame and len(frame.splitlines()) == 22
            assert (b"\x1b[" in frame) == (mode != "mono")
    print("9 static combinations OK")
    da = b"\x1b[?62;4;9;22c"
    probe = b"\x1b[c"
    sixel = b"\x1bP0;1;0q"
    classic = terminal(["-8", "-S"])
    assert probe not in classic
    assert terminal(["--gif", "-S"], reply=b"\x1b[?1;2c") == probe + classic
    assert terminal(["-G", "-S"]) == probe + classic
    # ConPTY can advertise SIXEL while VS Code's image addon is inactive.
    win = b"\x1b[?61;4c"
    palette = b"\x1b[?1;1;0S"
    xt = b"\x1bP>|xterm.js(6.1)\x1b\\"
    disabled = terminal(["-G","-S"], reply=[(probe,win),(b"\x1b[>q",xt)])
    assert disabled.startswith(probe+palette) and disabled.endswith(classic)
    assert sixel not in disabled
    assert sixel in terminal(["-G","-S"], reply=[(probe,win),(palette,b"\x1b[?1;0;4096S")])
    image = terminal(["-G", "-S"], reply=da)
    assert image.startswith(probe + b"\r" + sixel)
    for action in ("key","resize",signal.SIGINT):
        result = terminal(["-G","-s","0.75","-C"], action, 130 if action == signal.SIGINT else 0, reply=da)
        assert sixel in result and result.endswith(done)
    print("GIF, SIXEL, fallback, resize, key and interrupt OK")
    saved = cfg.read_bytes()
    menu = terminal(["cfg"], action="menu")
    assert enter in menu and leave in menu and cfg.read_bytes() == saved
    sample = home / "sample.gif"
    sample.write_bytes(bytes.fromhex("47494638396101000100800000ff00000000002c00000000010001000002024401003b"))
    run("th","create",str(sample))
    assert terminal(["-T","sample","-S"]) != classic
    assert sixel in terminal(["-G","-T","sample","-b","lucky","-a","bounce,fade","-l","1"], reply=b"\x1b[?1;2;4c")
    assert enter in terminal(["-T","sample","-b","rainbow","-a","shake,reverse","-l","1"])
    assert run("-L", "en", "-h").startswith(b"Usage:")
    assert run("-h", "--lang=en").isascii()
    assert run("-vb", code=2) == b""
    assert run("-v") == run("--version")
    frames = {terminal(["-S", "-c", "truecolor", "-b", tint])
              for tint in ("green", "red", "yellow", "gray")}
    assert len(frames) == 4
    assert terminal(["-S", "-b", "green"]) == terminal(["--static"])
    print("4 bag colors and CLI aliases OK")
    for action in ("key", "resize", signal.SIGINT, signal.SIGTERM, signal.SIGHUP,
                   signal.SIGQUIT, signal.SIGTSTP):
        code = 128 + action if isinstance(action, int) and action != signal.SIGTSTP else 0
        output = terminal(["--clear"], action, code)
        assert output.startswith(enter) and output.endswith(leave + b"\x1b[0m" + done)
        assert output.count(sync) == output.count(b"\x1b[?2026h")
        if action == "resize":
            assert output.count(b"\x1b[2J") >= 2 and b"\x1b[15;1H" in output
        print(str(action), code, "restored")
    run("uninstall-hook")
    after = hashlib.sha256(rc.read_bytes()).hexdigest()
    assert before == after
    print("bashrc before/after", before, after)
    rc.write_bytes(b"# >>> kuai-terminal >>>\nold --startup\n# <<< kuai-terminal <<<\n")
    run("install-hook")
    assert b"old --startup" not in rc.read_bytes() and rc.read_bytes().count(b"--startup") == 1
    print("legacy replacement OK")
