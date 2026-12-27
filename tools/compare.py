"""Run locally with the archived, unmodified Python 3.1 source."""
import hashlib
from pathlib import Path
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "reference/python-3.1"))
from kuai_terminal import render

assert sys.version_info[:2] == (3, 12)
assets, size = render.select_assets(109, 66, None, "quadrant")
assert size == (108, 64)
times = []
for _ in range(3):
    start = time.perf_counter()
    frames = ["\n".join(render.baked_lines(assets, i, size, "truecolor", "quadrant"))
              for i in range(100)]
    times.append((time.perf_counter() - start) * 1000)
    print(hashlib.sha256("".join(frames).encode()).hexdigest(), flush=True)
print("Python ms per 100 frames", times)
