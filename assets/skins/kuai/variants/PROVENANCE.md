# Pre-baked video asset provenance

Source: user-provided local MP4, 1276x592 pixels.
SHA-256: `2cc8f49891f4b026d97e106b3ba426880f6f84cff101b1b5e8d29af0014fb875`.
Built on 2026-11-30 from the first five seconds, 20 fps, 100 frames. Frame 0 is the front.

Crop to 336x408 at (472,104), then to 320x378 at (6,14). Across all 100 frames, no foreground pixels from the border-connected background mask fall outside the second crop. The originally requested 312x378 crop at (14,14) clipped bag corners and was replaced with the user's approval.

The mask removes only border-connected pixels whose maximum RGB channel is at most 30. Saturation is 1.25; contrast is 1.12 around 127.5; brightness adds 0.03 times 255. Each variant is resized directly from the high-resolution RGBA crop with premultiplied-alpha Lanczos. Light sharpening follows resizing (radius 0.7, percent 45, threshold 3) in fully opaque interiors. Alpha is thresholded at 128.

Rows: 10, 14, 18, 22, 26, 30, 34, 38, 46, 54, 64, 76, 90. Columns: round(rows * 2 * 320 / 378). Samples per cell: half 1x2, quadrant 2x2, sextant 2x3. The player emits the selected variant at 1:1 scale. The 64, 76 and 90 row variants were added on 2026-11-30 using the same high-resolution source and processing parameters.

The original packaging artwork and printed Chinese lettering are retained. No redrawing or added footer is used. Audio is not included.

Permission to redistribute the trademark and source video has not been verified. Code licensing does not grant rights to the artwork.
