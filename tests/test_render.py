import io
import os
import re
import unittest
from unittest import mock

from kuai_terminal import player, render
from kuai_terminal.config import DEFAULTS

ASSETS = render.load_assets()
ANSI = re.compile(r"\x1b\[[0-9;]*m")


class RenderTest(unittest.TestCase):
    def test_fit_never_overflows(self):
        for cols in range(0, 200, 3):
            for rows in range(0, 80, 3):
                for height in (None, 2, 500):
                    size = render.fit(cols, rows, height, ASSETS)
                    if size:
                        self.assertLess(size[0], cols)
                        self.assertLess(size[1] + 2, rows)
        self.assertIsNone(render.fit(0, 0, None, ASSETS))
        self.assertIsNotNone(render.fit(80, 24, None, ASSETS))

    def test_line_dimensions_and_modes(self):
        size = render.fit(80, 24, 10, ASSETS)
        for mode in ("truecolor", "256", "mono"):
            lines = render.compose(ASSETS, 0, size, 80, mode)
            self.assertEqual(len(lines), size[1])
            self.assertTrue(all(len(ANSI.sub("", s)) == size[0] for s in lines))
            self.assertNotIn("乖乖", "".join(lines))
        self.assertNotIn("\x1b", "".join(lines))

    def test_info_only_when_room(self):
        size = render.fit(80, 24, 10, ASSETS)
        self.assertIn("myhost", "".join(render.compose(ASSETS, 0, size, 80, "mono", info=["myhost"])))
        tight = "".join(render.compose(ASSETS, 0, size, size[0] + 4, "mono", info=["myhost"]))
        self.assertNotIn("myhost", tight)

    def test_scale_average(self):
        tiny = render.Assets(2, 2, 1, 0, bytes([0, 0, 0, 100, 100, 100, 100, 100, 100, 200, 200, 200]))
        self.assertEqual(render.scale(tiny, 0, 1, 1), [[(100, 100, 100)]])

    def test_transparent_cells_and_half_blocks(self):
        # Transparent top/bottom use the terminal background, opaque black
        # printing is preserved, and no transparent pixel contributes color.
        tiny = render.Assets(4, 2, 1, 0,
            bytes([0, 0, 0, 200, 100, 50, 0, 0, 0, 0, 0, 0,
                   0, 0, 0, 0, 0, 0, 50, 100, 200, 0, 0, 0]),
            bytes([0, 255, 0, 255, 0, 0, 255, 255]))
        line = render.image_lines(tiny, 0, 4, 1, "truecolor")[0]
        self.assertEqual(ANSI.sub("", line), " ▀▄▀")
        self.assertIn("\x1b[49m", line)
        self.assertIn("\x1b[48;2;0;0;0m", line)  # opaque black detail
        average = render.scale(tiny, 0, 1, 1)[0][0]
        self.assertEqual(average, (62, 50, 62))

    def test_reference_mask_and_native_label(self):
        self.assertIsNotNone(ASSETS.mask)
        size = ASSETS.width * ASSETS.height
        self.assertEqual(len(ASSETS.mask), size * ASSETS.frames)
        for frame in range(ASSETS.frames):
            start = frame * size
            self.assertEqual(ASSETS.mask[start], 0)
            self.assertEqual(ASSETS.mask[start + size - 1], 0)
        lines = render.compose(ASSETS, 0, (24, 14), 80, "truecolor")
        self.assertNotIn("乖乖", "".join(lines))

    def test_glyph_mapping(self):
        import unicodedata
        for bits in range(1, 63):
            if bits in (21, 42):
                continue
            name = "BLOCK SEXTANT-" + "".join(str(i + 1) for i in range(6) if bits >> i & 1)
            self.assertEqual(unicodedata.name(render.block_character(bits, "sextant")), name)
        self.assertEqual(render.glyph_mode("auto"), "half")
        self.assertEqual(render.glyph_mode("sextant", False), "half")

    def test_exact_two_color_cell_and_transparency(self):
        for glyph, (sx, sy) in render.GLYPHS.items():
            n = sx * sy
            colors = tuple((255, 0, 0) if i % 2 == 0 else (0, 255, 0) for i in range(n))
            fg, bg, char = render.encode_cell(colors, (True,) * n, glyph, "truecolor")
            self.assertEqual(char, render.block_character(sum(1 << i for i in range(0, n, 2)), glyph))
            self.assertIn("255;0;0", fg)
            self.assertIn("0;255;0", bg)
            fg, bg, char = render.encode_cell(colors, (True,) + (False,) * (n - 1), glyph, "256")
            self.assertEqual(bg, "\x1b[49m")
            self.assertEqual(char, render.block_character(1, glyph))

    def test_baked_selection_and_no_resampling(self):
        for glyph in render.GLYPHS:
            assets, size = render.select_assets(80, 24, None, glyph)
            self.assertIsNotNone(size)
            sx, sy = render.GLYPHS[glyph]
            self.assertEqual((assets.width, assets.height), (size[0] * sx, size[1] * sy))
            lines = render.baked_lines(assets, 0, size, "256", glyph)
            self.assertEqual(len(lines), size[1])
            self.assertTrue(all(len(ANSI.sub("", line)) == size[0] for line in lines))
        self.assertEqual(render.select_assets(4, 4, None, "half"), (None, None))

    def test_two_color_minimum_error(self):
        import random
        rng = random.Random(7)
        for mode in ("truecolor", "256"):
            for glyph, (sx, sy) in render.GLYPHS.items():
                colors = tuple(tuple(rng.randrange(256) for _ in range(3)) for _ in range(sx * sy))
                n = len(colors)
                def center(indices):
                    if not indices:
                        return (0, 0, 0)
                    color = tuple(sum(colors[i][c] for i in indices) / len(indices) for c in range(3))
                    return render.palette_rgb(render.to_256(color)) if mode == "256" else tuple(round(c) for c in color)
                best = None
                for bits in range(1, 1 << n, 2):
                    fg = center([i for i in range(n) if bits >> i & 1])
                    bg = center([i for i in range(n) if not bits >> i & 1])
                    error = sum(sum((colors[i][c] - (fg if bits >> i & 1 else bg)[c]) ** 2
                                    for c in range(3)) for i in range(n))
                    entry = error, bits, fg, bg
                    best = entry if best is None else min(best, entry)
                _, bits, fg, bg = best
                self.assertEqual(render.encode_cell(colors, (True,) * n, glyph, mode),
                                 (render.sgr(38, fg, mode), render.sgr(48, bg, mode), render.block_character(bits, glyph)))

    def test_player_rows_and_resize(self):
        class Output(io.StringIO):
            encoding = "utf-8"
        for glyph in render.GLYPHS:
            out = Output()
            with mock.patch.object(player.Player, "terminal_size", return_value=(100, 40)):
                p = player.Player({**DEFAULTS, "glyph": glyph}, out, None, {"COLORTERM": "truecolor"})
                p.draw(0)
                p.draw(1)
                self.assertEqual(len(p.drawn), p.size[1])
                self.assertNotIn("\x1b[2J", out.getvalue())
                self.assertNotIn("乖乖", out.getvalue())
                with mock.patch.object(p, "terminal_size", return_value=(80, 24)):
                    self.assertTrue(p.resized())
                    self.assertLessEqual(p.size[1], 22)

    def test_animation_early_wakeup_does_not_repeat_frame(self):
        class Output(io.StringIO):
            encoding = "utf-8"
        with mock.patch.object(player.Player, "terminal_size", return_value=(80, 24)):
            p = player.Player(dict(DEFAULTS), Output(), None, {})
        displayed = []
        def draw(index):
            displayed.append(index)
            if index == 2:
                p.stop = 1
        p.draw = draw
        p.resized = lambda: True
        with mock.patch.object(player.time, "monotonic", side_effect=[0, 0, .001, .039999, .041, .079999, .081]), mock.patch.object(player.time, "sleep"):
            p.animate(None)
        self.assertEqual(displayed, [0, 1, 2])

    def test_auto_grows_and_fixed_retains_target(self):
        class Output(io.StringIO):
            encoding = "utf-8"
        for mode, expected in (("auto", 54), ("fixed", 22)):
            with mock.patch.object(player.Player, "terminal_size", return_value=(80, 24)):
                p = player.Player({**DEFAULTS, "size_mode": mode, "height": 22}, Output(), None, {})
                self.assertEqual(p.size[1], 22)
                with mock.patch.object(p, "terminal_size", return_value=(100, 56)):
                    p.resized()
                    self.assertEqual(p.size[1], expected)

    def test_alternate_resize_and_stale_frame_rejection(self):
        class Output(io.StringIO):
            encoding = "utf-8"
        out = Output()
        with mock.patch.object(player.Player, "terminal_size", return_value=(100, 40)):
            p = player.Player(dict(DEFAULTS), out, None, {})
        p.alternate = True
        # The window changed while this frame was being encoded: discard it.
        with mock.patch.object(p, "terminal_size", return_value=(80, 24)), mock.patch.object(p, "lines", return_value=["STALE_FRAME"]):
            p.draw(0)
        self.assertNotIn("STALE_FRAME", out.getvalue())
        self.assertEqual(p.size[1], 22)
        self.assertEqual(p.drawn, [])
        out.seek(0)
        out.truncate()
        with mock.patch.object(p, "terminal_size", return_value=(80, 24)):
            p.draw(0)
        self.assertIn("\x1b[1;1H", out.getvalue())
        self.assertNotIn("\n", out.getvalue())

    def test_exception_leaves_alternate_and_restores_cursor(self):
        class Output(io.StringIO):
            encoding = "utf-8"
        out = Output()
        with mock.patch.object(player.Player, "terminal_size", return_value=(80, 24)):
            p = player.Player(dict(DEFAULTS), out, None, {})
            with mock.patch.object(p, "animate", side_effect=ValueError("test failure")):
                with self.assertRaises(ValueError):
                    p.play(None)
        self.assertEqual(out.getvalue().count("\x1b[?1049h"), 1)
        self.assertEqual(out.getvalue().count("\x1b[?1049l"), 1)
        self.assertTrue(out.getvalue().endswith("\x1b[?25h"))

    def test_colors(self):
        self.assertEqual(render.to_256((255, 0, 0)), 196)
        self.assertEqual(render.to_256((128, 128, 128)), 244)
        mode = render.color_mode
        self.assertEqual(mode("auto", {"TERM": "xterm-256color"}), "256")
        self.assertEqual(mode("auto", {"TERM": "xterm", "COLORTERM": "truecolor"}), "truecolor")
        self.assertEqual(mode("auto", {"TERM": "xterm-256color", "NO_COLOR": "1"}), "mono")
        self.assertEqual(mode("auto", {"TERM": "vt100"}), "mono")
        self.assertEqual(mode("256", {}), "256")
        self.assertEqual(mode("truecolor", {}, False), "mono")

    def test_plain_output(self):
        class Tty(io.StringIO):
            encoding = "utf-8"

            def isatty(self):
                return True

        class Pipe(Tty):
            def isatty(self):
                return False
        for out, term in ((Pipe(), "xterm-256color"), (Tty(), "dumb"), (Tty(), "")):
            player.run({**DEFAULTS, "color": "truecolor"}, env={"TERM": term}, out=out, stdin=out)
            self.assertEqual(out.getvalue(), "Kuai Kuai\n")


@unittest.skipUnless(os.name == "posix", "PTY tests need POSIX")
class PtyTest(unittest.TestCase):
    def play(self, *args, send=None, size=(24, 80), resizes=(), send_after=0):
        """Run in a fresh PTY; returns (output, exit code, termios before, after)."""
        import fcntl
        import pty
        import select
        import signal
        import struct
        import subprocess
        import sys
        import tempfile
        import termios
        import time
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", *size, 0, 0))
        before = termios.tcgetattr(slave)
        with tempfile.TemporaryDirectory() as home:
            env = {**os.environ, "TERM": "xterm-256color", "XDG_CONFIG_HOME": home,
                   "PYTHONIOENCODING": "utf-8"}
            # new session with the PTY as controlling terminal
            code = ("import fcntl,sys,termios;fcntl.ioctl(0,termios.TIOCSCTTY,0);"
                    "from kuai_terminal.cli import main;sys.exit(main(sys.argv[1:]))")
            proc = subprocess.Popen([sys.executable, "-c", code, *args], stdin=slave, stdout=slave,
                                    stderr=slave, env=env, start_new_session=True)
            started = time.monotonic()
            data, deadline = b"", started + 15
            pending = list(resizes)
            try:
                while True:
                    elapsed = time.monotonic() - started
                    while pending and elapsed >= pending[0][0]:
                        _, rows, cols = pending.pop(0)
                        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
                        proc.send_signal(signal.SIGWINCH)
                    if select.select([master], [], [], .1)[0]:
                        data += os.read(master, 65536)
                        if send and "▀".encode() in data and elapsed >= send_after:
                            os.write(master, send)
                            send = None
                    elif proc.poll() is not None:
                        break
                    if time.monotonic() > deadline:
                        self.fail("timeout")
            finally:
                if proc.poll() is None:
                    proc.send_signal(signal.SIGKILL)
                proc.wait()
                after = termios.tcgetattr(slave)
                os.close(master)
                os.close(slave)
        return data.decode(), proc.returncode, before, after

    def test_playback_and_restore(self):
        for args, send, code in ((("--seconds-per-turn", ".3"), None, 0),
                                 (("--loops", "0"), b"x", 0),
                                 (("--loops", "0"), b"\x03", 130),
                                 (("--loops", "0", "--startup"), None, 0)):
            if "--startup" in args:  # startup takes settings from config only
                send = b"x"
            with self.subTest(args=args, send=send):
                text, status, before, after = self.play(*args, send=send)
                self.assertEqual(status, code, text[-500:])
                self.assertNotIn("乖乖", text)
                self.assertIn("\x1b[?25l", text)
                self.assertTrue(text.endswith("\x1b[?25h"))
                self.assertEqual(before, after)

    def test_clear(self):
        text = self.play("--seconds-per-turn", ".2", "--clear")[0]
        self.assertEqual(text.count("\x1b[?1049h"), 1)
        self.assertEqual(text.count("\x1b[?1049l"), 1)
        self.assertEqual(text.split("\x1b[?1049l")[-1], "\x1b[0m\x1b[?25h")

    def test_static_and_unknown_size(self):
        self.assertNotIn("\x1b[?25l", self.play("--static")[0])
        self.assertEqual(self.play(size=(0, 0))[0].strip(), "Kuai Kuai")

    def test_repeated_resize_leaves_one_normal_screen_image(self):
        changes = ((.2, 40, 100), (.4, 16, 50), (.6, 80, 160),
                   (.8, 4, 6), (1.0, 60, 120), (1.2, 24, 80), (1.4, 100, 200))
        text, status, before, after = self.play("--loops", "0", "--height", "auto",
                                              send=b"x", send_after=2, resizes=changes)
        self.assertEqual(status, 0)
        self.assertEqual(before, after)
        self.assertEqual(text.count("\x1b[?1049h"), 1)
        self.assertEqual(text.count("\x1b[?1049l"), 1)
        animation, normal = text.split("\x1b[?1049l")
        self.assertNotIn("\n", animation)
        self.assertIn("\x1b[1;1H", animation)
        self.assertEqual(normal.count("\n"), 90)
        self.assertNotIn("\x1b[2J", normal)
        self.assertNotIn("\x1b[1;1H", normal)

    def test_large_auto_and_fixed_static_sizes(self):
        for args, expected in ((("--size-mode", "auto"), 90), (("--height", "34"), 34)):
            text = self.play("--static", *args, size=(100, 200))[0]
            self.assertEqual(text.count("\n"), expected)


if __name__ == "__main__":
    unittest.main()
