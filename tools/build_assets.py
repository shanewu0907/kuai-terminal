"""Rebuild the user-provided video assets; FFmpeg needed at build time only."""
import argparse
import gzip
import hashlib
import json
import subprocess
from collections import deque
from pathlib import Path


SOURCE_SIZE = (1276, 592)
FIRST_CROP = (336, 408, 472, 104)
SECOND_CROP = (320, 378, 6, 14)
FRAME_COUNT = 100
FPS = 20
FRONT_FRAME = 0
BACKGROUND_MAX = 30
VARIANT_ROWS = (10, 14, 18, 22, 26, 30, 34, 38, 46, 54, 64, 76, 90)
GLYPH_PIXELS = {'half': (1, 2), 'quadrant': (2, 2), 'sextant': (2, 3)}
CONTRAST = 1.12
SATURATION = 1.25
BRIGHTNESS_OFFSET = 0.03
ALPHA_THRESHOLD = 128
UNSHARP_RADIUS = 0.7
UNSHARP_PERCENT = 45
UNSHARP_THRESHOLD = 3


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('video', type=Path)
    parser.add_argument('--output', type=Path, default=Path(__file__).resolve().parents[1] / 'kuai_terminal' / 'assets')
    parser.add_argument('--variants', action='store_true', help='build tightly cropped glyph variants in OUTPUT/variants (requires Pillow and ffprobe)')
    parser.add_argument('--verification', type=Path, help='write verification images and data for --variants to this directory')
    args = parser.parse_args()

    if args.verification and not args.variants:
        parser.error('--verification requires --variants')
    if args.variants:
        build_variants(args.video, args.output / 'variants', args.verification)
    else:
        build_legacy(args.video, args.output)


def decode(video, filters, width, height):
    raw = subprocess.check_output([
        'ffmpeg', '-v', 'error', '-i', str(video), '-t', '5', '-vf', filters,
        '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-'])
    frame_size = width * height * 3
    count, remainder = divmod(len(raw), frame_size)
    if remainder or count != FRAME_COUNT:
        raise SystemExit(f'Expected {FRAME_COUNT} complete frames, got {count}, remainder={remainder}')
    return raw


def border_mask(rgb, width, height):
    """Keep every pixel except dark pixels four-connected to the image border."""
    size = width * height
    mask = bytearray([255]) * size
    edge = list(range(width)) + list(range((height - 1) * width, size))
    edge += [y * width for y in range(height)] + [(y + 1) * width - 1 for y in range(height)]
    pending = deque(edge)
    while pending:
        p = pending.popleft()
        if not mask[p] or max(rgb[p * 3:p * 3 + 3]) > BACKGROUND_MAX:
            continue
        mask[p] = 0
        x, y = p % width, p // width
        if x:
            pending.append(p - 1)
        if x + 1 < width:
            pending.append(p + 1)
        if y:
            pending.append(p - width)
        if y + 1 < height:
            pending.append(p + width)
    return bytes(mask)


def asset_manifest(width, height):
    return dict(width=width, height=height, frames=FRAME_COUNT, fps=FPS, front_frame=FRONT_FRAME)


def write_json(path, data):
    path.write_text(json.dumps(data, indent=2) + '\n', encoding='utf-8')


def build_legacy(video, output):
    width, height = 168, 204
    raw = decode(video, 'fps=20,crop=336:408:472:104,scale=168:204:flags=lanczos,unsharp=5:5:0.6:5:5:0', width, height)
    output.mkdir(parents=True, exist_ok=True)
    (output / 'frames.rgb.gz').write_bytes(gzip.compress(raw, compresslevel=9, mtime=0))
    frame_size = width * height * 3
    masks = b''.join(border_mask(raw[start:start + frame_size], width, height) for start in range(0, len(raw), frame_size))
    (output / 'mask.bin.gz').write_bytes(gzip.compress(masks, compresslevel=9, mtime=0))
    manifest = asset_manifest(width, height)
    write_json(output / 'manifest.json', manifest)
    digest = hashlib.sha256(video.read_bytes()).hexdigest()
    (output / 'PROVENANCE.md').write_text(
        '# Legacy asset provenance\n\nExtracted from the user-provided local MP4 on 2026-11-30.\n\n'
        f'Source file: `{video.name}`\n\nSHA-256: `{digest}`\n\n'
        'First five seconds (one turn), 20 fps, cropped to 336x408 at (472,104), resized to 168x204 RGB and lightly sharpened. '
        'Frame 0 is the front. Audio is not included.\n\n'
        '`mask.bin.gz` stores one byte per pixel. Only border-connected pixels with maximum RGB channel at most 30 are removed; dark interior details remain opaque.\n\n'
        'Permission to redistribute the trademark and video has not been verified. Code licensing does not grant artwork rights.\n', encoding='utf-8')
    print(json.dumps(manifest))


def grade(image):
    from PIL import ImageEnhance

    saturated = ImageEnhance.Color(image).enhance(SATURATION)
    # Pivot contrast at half intensity; add 3% of the full 8-bit range.
    levels = [max(0, min(255, round((level - 127.5) * CONTRAST + 127.5 + 255 * BRIGHTNESS_OFFSET)))
              for level in range(256)]
    return saturated.point(levels * 3)


def resize_variant(frame, size):
    from PIL import Image, ImageFilter

    # Pillow resamples RGBA in premultiplied-alpha space so background colors
    # cannot bleed into the visible RGB of downsampled boundary pixels.
    resized = frame.resize(size, Image.Resampling.LANCZOS)
    alpha = resized.getchannel('A')
    mask = alpha.point([0] * ALPHA_THRESHOLD + [255] * (256 - ALPHA_THRESHOLD))
    rgb = resized.convert('RGB')
    sharpened = rgb.filter(ImageFilter.UnsharpMask(UNSHARP_RADIUS, UNSHARP_PERCENT, UNSHARP_THRESHOLD))
    # Limit sharpening to interiors with full coverage in the 5x5 neighborhood.
    interior = alpha.filter(ImageFilter.MinFilter(5)).point([0] * 255 + [255])
    rgb = Image.composite(sharpened, rgb, interior)
    rgb = Image.composite(rgb, Image.new('RGB', size), mask)
    return rgb.tobytes(), mask.tobytes()


def build_variants(video, output, verification):
    from PIL import Image

    probe = subprocess.check_output([
        'ffprobe', '-v', 'error', '-select_streams', 'v:0', '-show_entries', 'stream=width,height',
        '-of', 'json', str(video)], text=True)
    stream = json.loads(probe)['streams'][0]
    source_size = stream['width'], stream['height']
    if source_size != SOURCE_SIZE:
        raise SystemExit(f'Expected source dimensions {SOURCE_SIZE}, got {source_size}')

    first_width, first_height, *_ = FIRST_CROP
    width, height, left, top = SECOND_CROP
    crop_box = (left, top, left + width, top + height)
    filters = f'fps={FPS},crop=' + ':'.join(map(str, FIRST_CROP))
    raw = decode(video, filters, first_width, first_height)
    frame_size = first_width * first_height * 3
    frames, stats, thumbnails, views = [], [], [], []
    worst_clip = None
    for frame_index, start in enumerate(range(0, len(raw), frame_size)):
        pixels = raw[start:start + frame_size]
        first_image = Image.frombytes('RGB', (first_width, first_height), pixels)
        first_mask = Image.frombytes('L', first_image.size, border_mask(pixels, *first_image.size))
        cropped_mask = first_mask.crop(crop_box)
        bbox = first_mask.getbbox()
        if bbox is None:
            raise SystemExit(f'Frame {frame_index} has no foreground')
        outside = first_mask.histogram()[255] - cropped_mask.histogram()[255]
        stats.append(dict(frame=frame_index, bbox=bbox, outside_pixels=outside))

        cropped = first_image.crop(crop_box)
        graded = grade(cropped)
        graded.putalpha(cropped_mask)
        frames.append(graded)
        if verification:
            thumbnails.append(crop_thumbnail(first_image, first_mask, crop_box, frame_index, outside))
            if outside and (worst_clip is None or outside > worst_clip[0]):
                worst_clip = (outside, frame_index, first_image, first_mask)
            if frame_index in (0, 12, 25, 50):
                cropped.putalpha(cropped_mask)
                views.append((frame_index, cropped, graded))

    if verification:
        write_verification(verification, video, source_size, filters, crop_box, stats, thumbnails, views)
        if worst_clip:
            write_crop_detail(verification / 'video-crop-detail.png', worst_clip, crop_box)
    outside_total = sum(frame['outside_pixels'] for frame in stats)
    print(f'Cropping foreground outside second crop across {len(stats)} frames: {outside_total} pixels', flush=True)
    if outside_total:
        raise SystemExit('One or more frames have foreground outside the requested crop; variants not written.')

    for rows in VARIANT_ROWS:
        columns = round(rows * 2 * width / height)
        for glyph, (pixel_width, pixel_height) in GLYPH_PIXELS.items():
            size = columns * pixel_width, rows * pixel_height
            name = f'{glyph}-{columns}x{rows}'
            write_variant(output / name, frames, size)
            print(f'{name}: {size[0]}x{size[1]} pixels', flush=True)


def write_variant(output, frames, size):
    output.mkdir(parents=True, exist_ok=True)
    with (output / 'frames.rgb.gz').open('wb') as rgb_file, (output / 'mask.bin.gz').open('wb') as mask_file:
        with (
            gzip.GzipFile(filename='', mode='wb', fileobj=rgb_file, mtime=0) as rgb_stream,
            gzip.GzipFile(filename='', mode='wb', fileobj=mask_file, mtime=0) as mask_stream,
        ):
            for frame in frames:
                rgb, mask = resize_variant(frame, size)
                rgb_stream.write(rgb)
                mask_stream.write(mask)
    write_json(output / 'manifest.json', asset_manifest(*size))


def crop_thumbnail(image, mask, crop_box, frame, outside):
    from PIL import Image, ImageDraw

    preview = Image.new('RGB', image.size, '#252b2d')
    preview.paste(image, (0, 0), mask)
    outside_mask = mask.copy()
    outside_mask.paste(0, crop_box)
    preview.paste('#f06168', (0, 0, *image.size), outside_mask)
    left, top, right, bottom = crop_box
    ImageDraw.Draw(preview).rectangle((left, top, right - 1, bottom - 1), outline='#59d3ec', width=2)
    thumb = Image.new('RGB', (112, 153), '#14191b')
    thumb.paste(preview.resize((112, 136), Image.Resampling.LANCZOS), (0, 0))
    ImageDraw.Draw(thumb).text((3, 137), f'{frame:03d}  outside {outside}', fill='#f4f5f5')
    return thumb


def write_crop_detail(path, clip, crop_box):
    from PIL import Image, ImageDraw

    outside, frame, image, mask = clip
    outside_mask = mask.copy()
    outside_mask.paste(0, crop_box)
    inside_mask = mask.copy()
    inside_mask.paste(0, (0, 0), outside_mask)
    left, top, right, bottom = outside_mask.getbbox()
    region = (max(0, left - 14), max(0, top - 18), min(image.width, right + 25), min(image.height, bottom + 18))

    source = Image.new('RGB', image.size, '#252b2d')
    source.paste(image, (0, 0), mask)
    marked = source.copy()
    marked.paste('#f06168', (0, 0, *image.size), outside_mask)
    retained = Image.new('RGB', image.size, '#252b2d')
    retained.paste(image, (0, 0), inside_mask)
    zoom = 4
    size = ((region[2] - region[0]) * zoom, (region[3] - region[1]) * zoom)
    cell_width = size[0] + 12
    sheet = Image.new('RGB', (3 * cell_width, size[1] + 54), '#14191b')
    draw = ImageDraw.Draw(sheet)
    draw.text((6, 5), f'Frame {frame:03d}  |  {outside} foreground pixels outside crop', fill='#f4f5f5')
    for index, (label, panel) in enumerate((('Before crop', source), ('Pixels removed by crop', marked), ('After crop', retained))):
        x = index * cell_width + 6
        draw.text((x, 24), label, fill='#f4f5f5')
        sheet.paste(panel.crop(region).resize(size, Image.Resampling.NEAREST), (x, 44))
    sheet.save(path)


def write_verification(output, video, source_size, filters, crop_box, stats, thumbnails, views):
    from PIL import Image, ImageDraw

    output.mkdir(parents=True, exist_ok=True)
    union_bbox = (min(row['bbox'][0] for row in stats), min(row['bbox'][1] for row in stats),
                  max(row['bbox'][2] for row in stats), max(row['bbox'][3] for row in stats))
    write_json(output / 'video-crop.json', dict(
        source=video.name, source_sha256=hashlib.sha256(video.read_bytes()).hexdigest(),
        source_size=source_size, ffmpeg_filter=filters, fps=FPS, first_crop=FIRST_CROP,
        second_crop=SECOND_CROP, second_crop_box=crop_box,
        mask=dict(connectivity=4, rgb_max=BACKGROUND_MAX),
        bbox_coordinates='relative to first crop, left/top inclusive, right/bottom exclusive',
        frame_count=len(stats), foreground_bbox_union=union_bbox,
        frames_touching_first_crop=[row['frame'] for row in stats
                                    if row['bbox'][0] == 0 or row['bbox'][1] == 0
                                    or row['bbox'][2] == FIRST_CROP[0] or row['bbox'][3] == FIRST_CROP[1]],
        frames_with_outside_pixels=[row['frame'] for row in stats if row['outside_pixels']],
        outside_pixels=sum(row['outside_pixels'] for row in stats), frames=stats))

    tile_width, tile_height = thumbnails[0].size
    sheet = Image.new('RGB', (10 * tile_width, 10 * tile_height), '#14191b')
    for index, thumb in enumerate(thumbnails):
        sheet.paste(thumb, (index % 10 * tile_width, index // 10 * tile_height))
    sheet.save(output / 'video-crop-contact.png')

    view_width, view_height = views[0][1].size
    cell_width, cell_height = view_width + 12, view_height + 26
    sheet = Image.new('RGB', (cell_width * 4, cell_height * 2), '#202628')
    draw = ImageDraw.Draw(sheet)
    for index, (frame, ungraded, graded) in enumerate(views):
        x = index * cell_width + 6
        for row, (label, image) in enumerate((('Ungraded', ungraded), ('Graded', graded))):
            y = row * cell_height
            draw.text((x, y + 5), f'{label}  |  frame {frame:03d}', fill='#edf0f0')
            sheet.paste(image, (x, y + 20), image.getchannel('A'))
    sheet.save(output / 'video-color-comparison.png')


if __name__ == '__main__':
    main()
