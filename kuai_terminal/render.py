"""Asset loading, scaling and text rendering (no terminal I/O)."""
import gzip
import json
import unicodedata
from functools import lru_cache
from pathlib import Path
from typing import NamedTuple

ASSETS = Path(__file__).resolve().parent / "assets"
FIELDS = {"width", "height", "frames", "fps", "front_frame"}
RAMP = " .:-=+*#%@"
RESET = "\x1b[0m"
GLYPHS = {"half": (1, 2), "quadrant": (2, 2), "sextant": (2, 3)}


def glyph_mode(choice, unicode_ok=True):
    # Encoding proves representability, not installed font coverage.
    return "half" if choice == "auto" or not unicode_ok else choice


def select_assets(cols, rows, height, glyph, root=ASSETS):
    """Largest baked image that fits; no runtime resampling."""
    sx, sy = GLYPHS[glyph]
    choices = []
    for path in (root / "variants").glob(f"{glyph}-*/manifest.json"):
        meta = json.loads(path.read_text(encoding="utf-8"))
        w, h = meta["width"] // sx, meta["height"] // sy
        if w < cols and h <= min(height or rows - 2, rows - 2):
            choices.append((h, w, path.parent))
    if not choices:
        return None, None
    h, w, path = max(choices)
    return _load_variant(str(path)), (w, h)


@lru_cache(maxsize=6)
def _load_variant(path):
    return load_assets(Path(path))


def block_character(bits, glyph):
    if glyph == "half":
        return (" ", "▀", "▄", "█")[bits]
    if glyph == "quadrant":
        return " ▘▝▀▖▌▞▛▗▚▐▜▄▙▟█"[bits]
    if bits in (0, 21, 42, 63):
        return {0: " ", 21: "▌", 42: "▐", 63: "█"}[bits]
    return chr(0x1FB00 + bits - 1 - (bits > 21) - (bits > 42))


def palette_rgb(index):
    if index >= 232:
        return (8 + (index - 232) * 10,) * 3
    n = index - 16
    levels = (0, 95, 135, 175, 215, 255)
    return levels[n // 36], levels[n // 6 % 6], levels[n % 6]


@lru_cache(maxsize=65536)
def encode_cell(colors, visible, glyph, mode):
    """Exhaustive partitions minimize squared RGB error, with stable ties.

    A partially transparent cell uses exactly its coverage shape and default
    background; assigning an opaque second color would fill the silhouette.
    """
    n = len(colors)
    coverage = sum(1 << i for i, v in enumerate(visible) if v)
    if not coverage:
        return "", "\x1b[49m", " "

    def mean(indices):
        color = tuple(sum(colors[i][c] for i in indices) / len(indices) for c in range(3))
        return palette_rgb(to_256(color)) if mode == "256" else tuple(round(c) for c in color)

    if coverage != (1 << n) - 1:
        return sgr(38, mean([i for i in range(n) if visible[i]]), mode), "\x1b[49m", block_character(coverage, glyph)
    if glyph == "half":
        return sgr(38, colors[0], mode), sgr(48, colors[1], mode), "▀"
    best = None
    full = (1 << n) - 1
    sums = [(0, 0, 0)] * (1 << n)
    counts = [0] * (1 << n)
    for bits in range(1, 1 << n):
        low = bits & -bits
        old = bits ^ low
        color, total = colors[low.bit_length() - 1], sums[old]
        sums[bits] = (total[0] + color[0], total[1] + color[1], total[2] + color[2])
        counts[bits] = counts[old] + 1

    def center(bits):
        count = counts[bits]
        if not count:
            return (0, 0, 0), 0
        total = sums[bits]
        color = (total[0] / count, total[1] / count, total[2] / count)
        if mode == "256":
            color = palette_rgb(to_256(color))
        else:
            color = tuple(round(c) for c in color)
        # The omitted sum of squared input values is constant across partitions.
        error = sum(count * c * c - 2 * s * c for s, c in zip(total, color))
        return color, error
    # Complement partitions have the same error. Anchor pixel zero in fg.
    for bits in range(1, 1 << n, 2):
        fg, a_error = center(bits)
        bg, b_error = center(full ^ bits)
        entry = (a_error + b_error, bits, fg, bg)
        if best is None or entry < best:
            best = entry
    _, bits, fg, bg = best
    return sgr(38, fg, mode), sgr(48, bg, mode), block_character(bits, glyph)


def baked_lines(assets, index, size, mode, glyph):
    sx, sy = GLYPHS[glyph]
    width, height = size
    if (assets.width, assets.height) != (width * sx, height * sy):
        raise ValueError("Baked asset dimensions do not match glyph grid")
    start = index * assets.width * assets.height
    lines = []
    for y in range(height):
        parts, last_fg, last_bg = [], "", ""
        for x in range(width):
            offsets = [start + (y * sy + dy) * assets.width + x * sx + dx
                       for dy in range(sy) for dx in range(sx)]
            colors = tuple(tuple(assets.data[p * 3:p * 3 + 3]) for p in offsets)
            visible = tuple(assets.mask is None or bool(assets.mask[p]) for p in offsets)
            if mode == "mono":
                active = [color for color, v in zip(colors, visible) if v]
                luma = sum(sum(c) / 3 for c in active) / len(active) if active else 0
                parts.append(RAMP[round(luma * (len(RAMP) - 1) / 255)] if active else " ")
                continue
            fg, bg, char = encode_cell(colors, visible, glyph, mode)
            parts.append((fg if fg and fg != last_fg else "") + (bg if bg != last_bg else "") + char)
            last_fg, last_bg = fg or last_fg, bg
        lines.append("".join(parts) + (RESET if mode != "mono" else ""))
    return lines


class Assets(NamedTuple):
    width: int
    height: int
    frames: int
    front: int
    data: bytes
    mask: bytes | None = None


def load_assets(root=ASSETS):
    meta = json.loads((root / "manifest.json").read_text(encoding="utf-8"))
    if not isinstance(meta, dict) or set(meta) != FIELDS:
        raise ValueError("Asset manifest fields do not match")
    if any(type(v) is not int for v in meta.values()) or not (
            min(meta["width"], meta["height"], meta["frames"], meta["fps"]) > 0
            and 0 <= meta["front_frame"] < meta["frames"]):
        raise ValueError("Invalid asset manifest values")
    size = meta["width"] * meta["height"] * 3 * meta["frames"]
    with gzip.open(root / "frames.rgb.gz") as stream:
        data = stream.read(size + 1)
    if len(data) != size:
        raise ValueError("Asset frame size mismatch")
    mask_path = root / "mask.bin.gz"
    mask = None
    if mask_path.exists():
        expected = size // 3
        with gzip.open(mask_path) as stream:
            mask = stream.read(expected + 1)
        if len(mask) != expected:
            raise ValueError("Asset transparency mask size mismatch")
    return Assets(meta["width"], meta["height"], meta["frames"], meta["front_frame"], data, mask)


def text_width(text):
    return sum(0 if unicodedata.combining(c) else
               2 if unicodedata.east_asian_width(c) in "WF" else 1 for c in text)


def fit(cols, rows, height, assets):
    """Image (columns, rows) leaving room for label and prompt, or None."""
    limit = min(height or (assets.height + 1) // 2, rows - 3,
                (cols - 1) * assets.height // (2 * assets.width))
    width = min(cols - 1, round(2 * limit * assets.width / assets.height))
    return (width, limit) if limit >= 2 and width >= 4 else None


def scale(assets, index, width, height):
    """Box-average one frame into rows of (r, g, b) tuples."""
    return _scale_frame(assets, index, width, height)[0]


def _scale_frame(assets, index, width, height):
    """Average visible pixels only, keeping outside background transparent."""
    stride = assets.width * 3
    base = index * stride * assets.height
    data = assets.data
    xs = []
    for x in range(width):
        x0 = x * assets.width // width
        xs.append((x0 * 3, max(x0 + 1, (x + 1) * assets.width // width) * 3))
    out, coverage = [], []
    for y in range(height):
        y0 = y * assets.height // height
        y1 = max(y0 + 1, (y + 1) * assets.height // height)
        lines = [data[base + i * stride:base + (i + 1) * stride] for i in range(y0, y1)]
        row, visible = [], []
        for a, b in xs:
            count = (b - a) // 3 * len(lines)
            if assets.mask is None:
                color = tuple(sum(sum(s[a + c:b:3]) for s in lines) // count for c in range(3))
                present = True
            else:
                offsets = [(index * assets.height + sy) * assets.width + sx
                           for sy in range(y0, y1) for sx in range(a // 3, b // 3)]
                foreground = [p for p in offsets if assets.mask[p]]
                present = len(foreground) >= count * .35
                color = tuple(sum(data[p * 3 + c] for p in foreground) // len(foreground)
                              for c in range(3)) if foreground else (0, 0, 0)
            row.append(color)
            visible.append(present)
        out.append(row)
        coverage.append(visible)
    return out, coverage


@lru_cache(maxsize=65536)
def to_256(rgb):
    levels = (0, 95, 135, 175, 215, 255)
    cube = [min(range(6), key=lambda i: abs(levels[i] - v)) for v in rgb]
    gray = max(0, min(23, round((sum(rgb) / 3 - 8) / 10)))

    def dist(color):
        return sum((p - q) ** 2 for p, q in zip(color, rgb))
    if dist((8 + gray * 10,) * 3) < dist([levels[i] for i in cube]):
        return 232 + gray
    return 16 + 36 * cube[0] + 6 * cube[1] + cube[2]


def sgr(kind, rgb, mode):
    """kind: 38 foreground, 48 background."""
    if mode == "256":
        return f"\x1b[{kind};5;{to_256(rgb)}m"
    return f"\x1b[{kind};2;{rgb[0]};{rgb[1]};{rgb[2]}m"


def image_lines(assets, index, width, height, mode):
    pixels, coverage = _scale_frame(assets, index, width, height * 2)
    lines = []
    for y, (top, bottom) in enumerate(zip(pixels[::2], pixels[1::2])):
        parts, last_fg, last_bg = [], "", ""
        for x, (upper, lower) in enumerate(zip(top, bottom)):
            up, down = coverage[y * 2][x], coverage[y * 2 + 1][x]
            if mode == "mono":
                luma = (299 * (upper[0] + lower[0]) + 587 * (upper[1] + lower[1])
                        + 114 * (upper[2] + lower[2])) / 2000
                parts.append(RAMP[int(luma * (len(RAMP) - 1) / 255 + .5)] if up or down else " ")
                continue
            if up and down:
                fg, bg, glyph = sgr(38, upper, mode), sgr(48, lower, mode), "▀"
            elif up or down:
                fg, bg, glyph = sgr(38, upper if up else lower, mode), "\x1b[49m", "▀" if up else "▄"
            else:
                fg, bg, glyph = last_fg, "\x1b[49m", " "
            parts.append((fg if fg != last_fg else "") + (bg if bg != last_bg else "") + glyph)
            last_fg, last_bg = fg, bg
        lines.append("".join(parts) + ("" if mode == "mono" else RESET))
    return lines


def compose(assets, index, size, cols, mode, label=None, info=(), glyph=None):
    """Image rows with optional side info; no footer."""
    width, height = size
    lines = (baked_lines(assets, index, size, mode, glyph) if glyph else
             image_lines(assets, index, width, height, mode))
    info = list(info)
    room = cols - 1 - width - 2
    if info and len(info) <= height and max(map(text_width, info)) <= room:
        first = (height - len(info)) // 2
        for i, text in enumerate(info, first):
            lines[i] += "  " + text
    return lines


def color_mode(choice, env, unicode_ok=True):
    if not unicode_ok:
        return "mono"
    if choice != "auto":
        return choice
    if env.get("NO_COLOR"):
        return "mono"
    term = env.get("TERM", "")
    if env.get("COLORTERM", "").lower() in ("truecolor", "24bit") or term.endswith("-direct"):
        return "truecolor"
    return "256" if "256color" in term else "mono"
