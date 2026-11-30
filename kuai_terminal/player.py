"""Terminal playback."""
import os
import platform
import select
import signal
import sys
import time

from .render import color_mode, compose, glyph_mode, select_assets

SYNC_BEGIN = "\x1b[?2026h"
SYNC_END = "\x1b[?2026l"

try:
    import termios
    import tty
except ImportError:  # non-POSIX: static output only
    termios = tty = None


def _clean(text):
    return "".join(c for c in text if c.isprintable())


def system_info():
    try:
        distro = platform.freedesktop_os_release().get("PRETTY_NAME", "")
    except OSError:
        distro = platform.system()
    lines = [platform.node(), distro]
    try:
        with open("/proc/uptime", encoding="ascii") as stream:
            minutes = int(float(stream.read().split()[0])) // 60
        days, rest = divmod(minutes, 1440)
        lines.append(f"up {days}d {rest // 60}h {rest % 60}m")
    except (OSError, ValueError, IndexError):
        pass
    return [line for line in map(_clean, lines) if line]


def _encodable(out, text):
    try:
        text.encode(getattr(out, "encoding", None) or "ascii")
        return True
    except (UnicodeEncodeError, LookupError):
        return False


def _tty(stream):
    try:
        return stream is not None and stream.isatty()
    except ValueError:
        return False


def _foreground(fd):
    try:
        return os.tcgetpgrp(fd) == os.getpgrp()
    except OSError:
        return False


class Player:
    def __init__(self, options, out, assets, env):
        self.o, self.out, self.assets = options, out, assets
        unicode_ok = _encodable(out, "▀")
        self.mode = color_mode(options["color"], env, unicode_ok)
        self.glyph = glyph_mode(options.get("glyph", "auto"), unicode_ok)
        if not _encodable(out, "\U0001fb00" if self.glyph == "sextant" else "▘"):
            self.glyph = "half"
        self.label = "Kuai Kuai"
        self.info = [s for s in (system_info() if options["info"] else []) if _encodable(out, s)]
        self.stop = 0
        self.alternate = False
        self.resize_pending = False
        self.clear_pending = False
        self.sync_active = False
        self.drawn = []  # lines currently on screen; cursor rests just below them
        self.refit()

    def terminal_size(self):
        try:
            return tuple(os.get_terminal_size(self.out.fileno()))
        except (OSError, ValueError):
            return (0, 0)

    def refit(self):
        self.term = self.terminal_size()
        size_mode = self.o.get("size_mode", "fixed" if self.o["height"] is not None else "auto")
        limit = self.o["height"] if size_mode == "fixed" else None
        self.assets, self.size = select_assets(*self.term, limit, self.glyph)

    def write(self, text):
        self.out.write(text)
        self.out.flush()

    def write_frame(self, text):
        # Encode before starting the update. Supported terminals retain the
        # previous complete frame while SSH delivers this one in fragments.
        # Unsupported terminals ignore this private mode and overwrite in place.
        self.sync_active = True
        self.write(SYNC_BEGIN + text + SYNC_END)
        self.sync_active = False

    def lines(self, index):
        return compose(self.assets, index, self.size, self.term[0], self.mode,
                       info=self.info, glyph=self.glyph)

    def static(self):
        # Rendering can take long enough for another resize. Never knowingly
        # emit an image encoded for a stale width into the normal screen.
        for _ in range(3):
            self.refit()
            lines = self.lines(self.assets.front) if self.size else [self.label]
            if self.terminal_size() == self.term:
                self.write("\n".join(lines) + "\n")
                return

    def draw(self, index):
        lines = self.lines(index)
        if self.alternate:
            if self.resize_pending or self.terminal_size() != self.term:
                self.resized()
                return
            parts = ["\x1b[0m\x1b[2J\x1b[H"] if self.clear_pending else []
            for row, line in enumerate(lines, 1):
                if len(self.drawn) != len(lines) or self.drawn[row - 1] != line:
                    # Every image row already includes transparent spaces.
                    # Erasing it first exposes a black stripe mid-transmission.
                    # Clear any shortened side information only AFTER drawing.
                    parts.append(f"\x1b[{row};1H" + line + "\x1b[0m\x1b[K")
            parts.append(f"\x1b[{len(lines) + 1};1H")
            self.write_frame("".join(parts))
            self.clear_pending = False
            self.drawn = lines
            return
        count = len(lines)
        parts = []
        if len(self.drawn) != count:  # reserve rows before animating, never scroll afterwards
            parts.append("\r" + "\n" * count)
            self.drawn = [None] * count
        parts.append(f"\r\x1b[{count}A")
        for old, new in zip(self.drawn, lines):
            # CUD never scrolls
            parts.append(("" if old == new else new) + "\r\x1b[B")
        self.drawn = lines
        self.write("".join(parts))

    def resized(self):
        """Handle a size change; False when there is no room left."""
        if self.terminal_size() == self.term and not self.resize_pending:
            return True
        self.resize_pending = False
        self.refit()
        # Only the alternate screen is cleared. Main-screen history is never
        # used for animated frames, so terminal reflow cannot clone them there.
        if self.alternate:
            # Batch the clear with the next complete frame, not before its
            # potentially expensive encoding. A too-small window has no frame.
            self.clear_pending = True
            if not self.size:
                self.write_frame("\x1b[0m\x1b[2J\x1b[H")
                self.clear_pending = False
        self.drawn = []
        return bool(self.size)

    def animate(self, fd):
        o, n = self.o, self.assets.frames
        front = self.assets.front
        start = time.monotonic()
        step = max(o["seconds_per_turn"] / n, 1 / 30)
        tick = 0
        while not self.stop:
            elapsed = time.monotonic() - start
            if o["loops"] and elapsed >= o["seconds_per_turn"] * o["loops"]:
                break
            # Some clocks wake a fraction before the scheduled deadline. Use
            # that deadline as the lower bound so adjacent ticks do not repeat
            # a frame and then skip the next one through floating-point drift.
            phase = max(elapsed, tick * step)
            self.resized()
            if self.size:
                self.draw((front + int(phase / o["seconds_per_turn"] * n + 1e-9)) % n)
            elapsed = time.monotonic() - start
            tick = max(tick + 1, int(elapsed / step))  # slow links drop frames
            wait = max(0, tick * step - elapsed)
            if fd is None:
                time.sleep(wait)
            elif select.select([fd], [], [], wait)[0]:
                os.read(fd, 1024)
                break

    def finish(self):
        self.leave_alternate()
        if self.o["keep"]:
            self.static()

    def leave_alternate(self):
        if self.sync_active:
            self.write(SYNC_END)
            self.sync_active = False
        if self.alternate:
            self.write("\x1b[0m\x1b[?1049l")
            self.alternate = False
            self.drawn = []
            self.clear_pending = False

    def play(self, fd):
        """Animate; returns the signal that interrupted playback, or 0."""
        def on_signal(number, _frame):  # a flag keeps escape sequences whole
            self.stop = number
        def on_resize(_number, _frame):
            self.resize_pending = True
        names = ("SIGINT", "SIGTERM", "SIGHUP", "SIGQUIT", "SIGTSTP")
        handlers, saved = {}, None
        try:
            for number in (getattr(signal, s) for s in names if hasattr(signal, s)):
                if signal.getsignal(number) != signal.SIG_IGN:
                    handlers[number] = signal.signal(number, on_signal)
            if hasattr(signal, "SIGWINCH"):
                handlers[signal.SIGWINCH] = signal.signal(signal.SIGWINCH, on_resize)
            if fd is not None:
                saved = termios.tcgetattr(fd)
                tty.setcbreak(fd, termios.TCSANOW)
                # Ctrl+C normally flushes queued terminal output. Keep complete
                # frames intact so cached rows and cursor position stay valid.
                active = termios.tcgetattr(fd)
                active[3] |= termios.NOFLSH
                termios.tcsetattr(fd, termios.TCSANOW, active)
            # Mark active before writing: even a partial failed write must
            # attempt restoration in finally.
            self.alternate = True
            self.write("\x1b[?1049h\x1b[2J\x1b[H\x1b[?25l")
            self.animate(fd)
            self.finish()
        finally:
            try:
                if saved is not None:
                    termios.tcsetattr(fd, termios.TCSANOW, saved)
            except termios.error:  # terminal is gone
                pass
            finally:
                try:
                    self.leave_alternate()
                    self.write("\x1b[0m\x1b[?25h")
                except (OSError, ValueError):
                    pass
                for number, handler in handlers.items():
                    signal.signal(number, handler)
        return 0 if self.stop == getattr(signal, "SIGTSTP", 0) else self.stop


def run(options, static=False, env=None, out=None, stdin=None):
    env = os.environ if env is None else env
    out = sys.stdout if out is None else out
    stdin = sys.stdin if stdin is None else stdin
    if not _tty(out) or env.get("TERM", "dumb") in ("", "dumb"):
        # plain text only
        label = "Kuai Kuai"
        info = system_info() if options["info"] else []
        out.write("\n".join([label] + [s for s in info if _encodable(out, s)]) + "\n")
        out.flush()
        return 0
    player = Player(options, out, None, env)
    if static or termios is None or not player.size or not _foreground(out.fileno()):
        player.static()
        return 0
    return player.play(stdin.fileno() if _tty(stdin) else None)
