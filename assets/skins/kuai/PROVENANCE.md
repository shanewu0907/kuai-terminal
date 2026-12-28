# Legacy asset provenance

Extracted from the user-provided local MP4 on 2026-11-30.

The 320×378 rotation.gif uses the same verified source, trimmed to five seconds at 20 fps and cropped at (478,118). FFmpeg generated a full 256-color palette with Bayer dithering (scale 4). The intermediate opaque GIF had SHA-256 a0f08ab8d8226d5c871d9afb1f084b3001fd819b7bc73774feb75c65a1f16804.

The mask_gif example reads the intermediate GIF plus the matching RGB24 crop. In each of 100 independent frames it marks border-connected pixels with all channels at most 30 as transparent. One palette slot is reclaimed by minimizing weighted color error. The final GIF has no audio and SHA-256 0156e4f21f68949055ecbfc8c477907a0238b8940e2ef37f9ee8cb8b1d21868d.

Source file: `AQORjGjLIaV4BmIu1_mWs8ZezsEx8t9uFpAXrzVsKgYqdH7sZgmkiRiV-NLjj-H-EbyhnaXub_K4K75nh0gTO1iC2dr5V4a_YrDuQi4.mp4`

SHA-256: `2cc8f49891f4b026d97e106b3ba426880f6f84cff101b1b5e8d29af0014fb875`

The legacy root assets contain the first five seconds (one turn), sampled at 20 fps, cropped to 336x408 at (472,104), resized to 168x204 RGB and lightly sharpened. Frame 0 is the front. Audio is not included.

`mask.bin.gz` stores one byte per pixel: only border-connected background pixels with maximum RGB channel at most 30 are removed. Dark details inside the packaging remain opaque.

The active player uses the pre-baked variants described in `variants/PROVENANCE.md`; these legacy files remain for regression checks.

Permission to redistribute the trademark and source video has not been verified. Code licensing does not grant rights to the artwork.
