"""Reconstruct encoded cells for review; not a terminal/font screenshot."""
import io
import argparse
import json
import re
import time
from pathlib import Path

from PIL import Image, ImageDraw, ImageChops, ImageStat
from kuai_terminal import render
from kuai_terminal.player import Player
from kuai_terminal.config import DEFAULTS

OUT = Path(__file__).resolve().parents[1] / "verification"


class UTF8Output(io.StringIO):
    encoding = "utf-8"


def reconstructed(lines, glyph, size):
    sx, sy = render.GLYPHS[glyph]
    image = Image.new("RGB", (size[0] * 8, size[1] * 16), (24, 24, 24))
    draw = ImageDraw.Draw(image)
    lookup = {render.block_character(i, glyph): i for i in range(1 << (sx * sy))}
    for y, line in enumerate(lines):
        fg, bg, x = (255, 255, 255), (24, 24, 24), 0
        for token in re.findall(r"\x1b\[[0-9;]*m|[^\x1b]", line):
            if token.startswith("\x1b"):
                codes = [int(v) for v in token[2:-1].split(";")]
                if codes[0] in (38, 48):
                    color = tuple(codes[2:5]) if codes[1] == 2 else render.palette_rgb(codes[2])
                    if codes[0] == 38:
                        fg = color
                    else:
                        bg = color
                elif codes[0] in (0, 49):
                    bg = (24, 24, 24)
                continue
            bits = lookup[token]
            for dy in range(sy):
                for dx in range(sx):
                    box = (x * 8 + dx * 8 // sx, y * 16 + dy * 16 // sy,
                           x * 8 + (dx + 1) * 8 // sx - 1, y * 16 + (dy + 1) * 16 // sy - 1)
                    draw.rectangle(box, fill=fg if bits >> (dy * sx + dx) & 1 else bg)
            x += 1
    return image


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--height", type=int, default=34)
    args = parser.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    results = []
    panel_width, panel_height = 520, args.height * 16 + 44
    sheet = Image.new("RGB", (4 * panel_width, 6 * panel_height), "#181818")
    draw = ImageDraw.Draw(sheet)
    for row, (glyph, mode) in enumerate((g, m) for g in render.GLYPHS for m in ("truecolor", "256")):
        render.encode_cell.cache_clear()
        render.to_256.cache_clear()
        assets, size = render.select_assets(100, 40, args.height, glyph)
        if not size:
            parser.error("No baked variant fits this height limit and the 100x40 terminal")
        stream = UTF8Output()
        p = Player({**DEFAULTS, "glyph": glyph, "color": mode, "height": args.height,
                    "info": False, "keep": True, "size_mode": "fixed"}, stream, None, {})
        p.assets, p.size, p.term = assets, size, (100, 40)
        images, timings, changes, pixel_deltas = [], [], [], []
        previous = None
        for i in range(assets.frames):
            t = time.perf_counter()
            lines = p.lines(i)
            timings.append(time.perf_counter() - t)
            if previous is not None:
                changes.append(sum(a != b for a, b in zip(previous, lines)))
            previous = lines
            p.draw(i)
            image = reconstructed(lines, glyph, size)
            if images:
                pixel_deltas.append(sum(ImageStat.Stat(ImageChops.difference(image, images[-1])).mean) / 3)
            images.append(image)
            if i in (0, 12, 25, 50):
                col = (0, 12, 25, 50).index(i)
                x, y = col * panel_width, row * panel_height
                draw.text((x + 4, y + 4), f"{glyph} {mode} / frame {i} / {size[0]}x{size[1]} cells", fill="white")
                sheet.paste(image, (x + 4, y + 24))
        p.draw(assets.front)
        images[0].save(OUT / f"video-{glyph}-{mode}-animation.png", save_all=True,
                       append_images=images[1:], duration=40, loop=0, disposal=0, blend=0)
        (OUT / f"video-{glyph}-{mode}.ansi").write_bytes(stream.getvalue().encode("utf-8"))
        results.append(dict(glyph=glyph, color=mode, cells=size,
                            turn_bytes=len(stream.getvalue().encode("utf-8")),
                            seconds_per_frame_mean=sum(timings) / len(timings),
                            seconds_per_frame_max=max(timings),
                            changed_rows_mean=sum(changes) / len(changes),
                            adjacent_pixel_delta_mean=sum(pixel_deltas) / len(pixel_deltas),
                            adjacent_pixel_delta_max=max(pixel_deltas),
                            blank_frames=sum(ImageChops.difference(image, Image.new("RGB", image.size, (24, 24, 24))).getbbox() is None for image in images),
                            full_screen_clears=stream.getvalue().count("\x1b[2J")))
        # Exercise the actual timed player, with a local in-memory output sink.
        # This measures CPU scheduling/drop behavior, not SSH or terminal paint.
        stream.seek(0)
        stream.truncate()
        p.drawn = []
        render.encode_cell.cache_clear()
        render.to_256.cache_clear()
        p.terminal_size = lambda: (100, 40)
        displayed = []
        original_draw = p.draw
        def recording_draw(index):
            displayed.append((time.perf_counter(), index))
            original_draw(index)
        p.draw = recording_draw
        started = time.perf_counter()
        p.play(None)
        results[-1]["timed_playback"] = dict(
            seconds=time.perf_counter() - started,
            draws_including_final_front=len(displayed),
            distinct_animation_frames=len(set(index for _, index in displayed[:-1])),
            utf8_bytes=len(stream.getvalue().encode("utf-8")),
            max_draw_interval=max(b[0] - a[0] for a, b in zip(displayed, displayed[1:])))
    sheet.save(OUT / "video-glyph-comparison.png")
    (OUT / "video-glyph-metrics.json").write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
