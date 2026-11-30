# Legacy asset provenance

Extracted from the user-provided local MP4 on 2026-11-30.

Source file: `AQORjGjLIaV4BmIu1_mWs8ZezsEx8t9uFpAXrzVsKgYqdH7sZgmkiRiV-NLjj-H-EbyhnaXub_K4K75nh0gTO1iC2dr5V4a_YrDuQi4.mp4`

SHA-256: `2cc8f49891f4b026d97e106b3ba426880f6f84cff101b1b5e8d29af0014fb875`

The legacy root assets contain the first five seconds (one turn), sampled at 20 fps, cropped to 336x408 at (472,104), resized to 168x204 RGB and lightly sharpened. Frame 0 is the front. Audio is not included.

`mask.bin.gz` stores one byte per pixel: only border-connected background pixels with maximum RGB channel at most 30 are removed. Dark details inside the packaging remain opaque.

The active player uses the pre-baked variants described in `variants/PROVENANCE.md`; these legacy files remain for regression checks.

Permission to redistribute the trademark and source video has not been verified. Code licensing does not grant rights to the artwork.
