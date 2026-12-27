"""Capture deterministic playback from the read-only Python 3.1 archive."""
import io
import sys
from pathlib import Path
from unittest.mock import patch

root = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(root / "reference/python-3.1"))
from kuai_terminal import config, player


class Output(io.StringIO):
    encoding = "utf-8"


def capture(case):
    now = 0.0
    tick = 0
    size = (32, 20)
    out = Output()
    options = dict(config.DEFAULTS, seconds_per_turn=0.125, color="truecolor")

    def wait(seconds):
        nonlocal now, tick, size
        now += seconds
        tick += 1
        if case == "resize":
            size = {1: (12, 8), 2: (26, 16), 3: (32, 20)}.get(tick, size)
        if case == "key" and tick == 2:
            instance.stop = 0
            return True
        return False

    with patch.object(player.Player, "terminal_size", lambda self: size), \
         patch.object(player.time, "monotonic", lambda: now), \
         patch.object(player.time, "sleep", wait), \
         patch.object(player, "termios", create=True) as term, \
         patch.object(player, "tty", create=True), \
         patch.object(player.select, "select", side_effect=lambda r,w,e,t: (r if wait(t) else [], [], [])), \
         patch.object(player.os, "read", return_value=b"x"):
        term.tcgetattr.return_value = [0] * 7
        term.NOFLSH = 1
        instance = player.Player(options, out, None, {})
        instance.play(0 if case == "key" else None)
    return out.getvalue().encode()


if __name__ == "__main__":
    for case in ("normal", "resize", "key"):
        data = capture(case)
        (root / f"tests/golden/{case}.ansi").write_bytes(data)
        print(case, len(data))
