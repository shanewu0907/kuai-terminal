"""Create README previews from existing rendered frames, without repainting assets.

Requires Pillow for documentation only. These are reconstructed block cells,
not terminal screenshots or a measurement of live playback performance.
"""
from pathlib import Path
import sys

from PIL import Image, ImageDraw

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from kuai_terminal import render
from tools.verify_video_glyphs import reconstructed


def main():
    root = Path(__file__).resolve().parents[1]
    target = root / "docs/media"
    target.mkdir(parents=True, exist_ok=True)
    frames = []
    assets, size = render.select_assets(100, 40, 34, "quadrant")
    for i in range(assets.frames):
        lines = render.baked_lines(assets, i, size, "truecolor", "quadrant")
        frame = reconstructed(lines, "quadrant", size)
        canvas = Image.new("RGB", (frame.width + 48, frame.height + 76), "#181818")
        draw = ImageDraw.Draw(canvas)
        draw.text((24, 14), "$ kuai --glyph quadrant --color truecolor", fill="#a8db79")
        canvas.paste(frame, (24, 40))
        frames.append(canvas)
    # Use one shared palette to avoid palette changes between animation frames.
    palette = frames[0].quantize(colors=256)
    indexed = [frame.quantize(palette=palette, dither=Image.Dither.NONE) for frame in frames]
    indexed[0].save(target / "rotation.gif", save_all=True, append_images=indexed[1:],
                    duration=40, loop=0, disposal=2, optimize=False)
    frames[0].save(target / "front.png")
    indices = (0, 12, 25, 50)
    labels = ("Front", "45 degrees", "Side", "Back")
    sheet = Image.new("RGB", (frames[0].width * 4, frames[0].height + 28), "#181818")
    draw = ImageDraw.Draw(sheet)
    for column, (index, label) in enumerate(zip(indices, labels)):
        x = column * frames[0].width
        draw.text((x + 24, 8), label, fill="white")
        sheet.paste(frames[index], (x, 28))
    sheet.save(target / "views.png")
    print(f"Created {len(frames)}-frame GIF and two PNG previews in {target}")


if __name__ == "__main__":
    main()
