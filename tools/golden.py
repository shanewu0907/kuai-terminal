"""Generate frame hashes with the unmodified Python 3.1 renderer."""
import hashlib
import os
import sys
from concurrent.futures import ProcessPoolExecutor, as_completed
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "reference/python-3.1"))
from kuai_terminal import render

MODES = ("truecolor", "256", "mono")


def generate(path, mode, first):
    glyph = path.name.split("-")[0]
    sx, sy = render.GLYPHS[glyph]
    assets = render.load_assets(path)
    assert assets.frames == 100
    size = assets.width // sx, assets.height // sy
    records = []
    for frame in range(first, first + 10):
        rows = render.baked_lines(assets, frame, size, mode, glyph)
        digest = hashlib.sha256("\n".join(rows).encode("utf-8")).hexdigest()
        records.append(f"{path.name} {mode} {frame:02} {digest}\n")
    return records


if __name__ == "__main__":
    if sys.version_info[:2] != (3, 12):
        sys.exit("Python 3.12 required")
    paths = [p.parent for p in render.ASSETS.glob("variants/*/manifest.json")]
    assert len(paths) == 39
    paths.sort(key=lambda p: (p.name.startswith("sextant"),
                              (p / "frames.rgb.gz").stat().st_size), reverse=True)
    records = []
    with ProcessPoolExecutor(max_workers=min(12, os.cpu_count() or 1)) as pool:
        jobs = [pool.submit(generate, path, mode, start)
                for mode in ("256", "truecolor", "mono") for path in paths
                for start in range(0, 100, 10)]
        for job in as_completed(jobs):
            records.extend(job.result())
            if len(records) % 500 == 0:
                print(len(records), flush=True)
    assert len(records) == len(set(records)) == 11700
    (ROOT / "tests/golden/frames.txt").write_text(
        "".join(sorted(records)), encoding="ascii", newline="\n")
    print(len(records))
