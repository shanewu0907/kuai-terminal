use crate::{config, hook, tr};
use gif::{ColorOutput, DecodeOptions, DisposalMethod, Encoder, Frame, Repeat};
use serde_json::{Value, json};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const WIDTH: u16 = 320;
const HEIGHT: u16 = 378;
const MAX_FRAMES: usize = 100;
const MAX_SIDE: usize = 4096;
const MAX_PIXELS: usize = 4_194_304;
const MAX_MEDIA: usize = 256 * 1024 * 1024;
const MAX_GIF: usize = 24 * 1024 * 1024;
const MAX_ZIP: usize = MAX_GIF + 64 * 1024;
const MAX_METADATA: usize = 4096;
const METADATA_ENTRY: &str = "theme.json";
const GIF_ENTRY: &str = "animation.gif";
const DEFAULT_SELECTION: &[u8] = b"\n";
const VIDEO_TIMEOUT: Duration = Duration::from_secs(90);

pub fn run(args: &[String]) -> Result<(), String> {
    let usage = "kuai theme list/ls | install/i ZIP | create/c FILE [--name NAME] [--remove-bg] [--crop X,Y,W,H] [--resize WIDTHxHEIGHT] | preview/p NAME | set/s NAME | export/e NAME [ZIP] | reset/r";
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] | ["-h" | "--help" | "help"] => println!("{usage}"),
        ["list" | "ls"] => list()?,
        ["install" | "import" | "i", path] => install(Path::new(path))?,
        ["create" | "new" | "c", input, flags @ ..] => create(Path::new(input), flags)?,
        ["set" | "use" | "s", name] => {
            load(name)?;
            save_selection(format!("{name}\n").as_bytes())?;
            println!("{} {name}", tr("已選用主題", "Selected theme"));
        }
        ["export" | "e", name] => export(name, Path::new(&format!("{name}.zip")))?,
        ["export" | "e", name, path] => export(name, Path::new(path))?,
        ["reset" | "default" | "r"] => {
            save_selection(DEFAULT_SELECTION)?;
            println!("{}", tr("已還原內建主題", "Restored the built-in theme"));
        }
        _ => return Err(usage.into()),
    }
    Ok(())
}

fn settings_dir() -> Result<PathBuf, String> {
    config::current_config_path()?.parent().map(Path::to_path_buf)
        .ok_or_else(|| tr("無法取得設定目錄", "Cannot locate the settings directory").into())
}

fn selection_path() -> Result<PathBuf, String> {
    Ok(settings_dir()?.join("selected-theme"))
}

pub fn selected() -> Result<Option<String>, String> {
    let path = selection_path()?;
    let file = match regular_file(&path, 64) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(path_error(&path, err)),
    };
    let bytes = read_bounded(file, 64).map_err(|err| path_error(&path, err))?;
    let name = std::str::from_utf8(&bytes).map_err(|err| path_error(&path, err))?.trim();
    if name.is_empty() {
        return Ok(None);
    }
    // A previously selected theme may have been removed between versions.
    let path = theme_path(name)?;
    if !path.try_exists().map_err(|err| path_error(&path, err))? {
        return Ok(None);
    }
    Ok(Some(name.to_owned()))
}

fn save_selection(data: &[u8]) -> Result<(), String> {
    let path = selection_path()?;
    fs::create_dir_all(settings_dir()?).map_err(|err| path_error(&path, err))?;
    match regular_file(&path, 64) {
        Ok(_) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(path_error(&path, err)),
    }
    let (_, backup) = hook::update(&path, |_| Ok(data.to_vec()))?;
    if let Some(backup) = backup {
        println!("{} {}", tr("備份", "Backup"), backup.display());
    }
    Ok(())
}

fn check_name(name: &str) -> Result<(), String> {
    if !name.is_empty()
        && name.len() <= 48
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'))
        && !matches!(name, "builtin" | "con" | "prn" | "aux" | "nul" | "com0" | "com1" | "com2" | "com3" | "com4" | "com5" | "com6" | "com7" | "com8" | "com9" | "lpt0" | "lpt1" | "lpt2" | "lpt3" | "lpt4" | "lpt5" | "lpt6" | "lpt7" | "lpt8" | "lpt9")
    {
        return Ok(());
    }
    Err(tr(
        "主題名稱限 1 至 48 個小寫英文字母、數字、-、_，須以字母或數字開頭，且不能使用保留名稱",
        "Use 1 to 48 lowercase letters, digits, hyphens or underscores, starting with a letter or digit. Reserved names are unavailable",
    ).into())
}

fn theme_dir() -> Result<PathBuf, String> {
    Ok(settings_dir()?.join("themes"))
}

fn theme_path(name: &str) -> Result<PathBuf, String> {
    check_name(name)?;
    Ok(theme_dir()?.join(format!("{name}.gif")))
}

pub fn load(name: &str) -> Result<Vec<u8>, String> {
    let bytes = read_file(&theme_path(name)?, MAX_GIF)?;
    validate_gif(&bytes)?;
    Ok(bytes)
}

fn list() -> Result<(), String> {
    let selected = selected()?;
    let dir = theme_dir()?;
    let mut names = Vec::new();
    match fs::read_dir(&dir) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry.map_err(|err| path_error(&dir, err))?;
                if let Some(name) = entry.file_name().to_str().and_then(|name| name.strip_suffix(".gif"))
                    && check_name(name).is_ok()
                    && entry.file_type().map_err(|err| path_error(&entry.path(), err))?.is_file()
                {
                    names.push(name.to_owned());
                }
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(path_error(&dir, err)),
    }
    names.sort();
    println!("{} builtin", if selected.is_none() { '*' } else { ' ' });
    for name in names {
        println!("{} {name}", if selected.as_deref() == Some(&name) { '*' } else { ' ' });
    }
    Ok(())
}

fn path_error(path: &Path, err: impl std::fmt::Display) -> String {
    format!("{}: {err}", path.display())
}

fn size_error() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, tr("檔案超出大小上限", "File exceeds the size limit"))
}

fn regular_file(path: &Path, limit: usize) -> io::Result<File> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, tr("需要一般檔案", "Expected a regular file")));
    }
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return Err(size_error());
    }
    Ok(file)
}

fn read_bounded(reader: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take((limit + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(size_error());
    }
    Ok(bytes)
}

fn read_file(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    regular_file(path, limit).and_then(|file| read_bounded(file, limit))
        .map_err(|err| path_error(path, err))
}

fn write_new(path: &Path, data: &[u8]) -> Result<(), String> {
    // Publish the complete file under its final name without replacing an existing file.
    let directory = path.parent().ok_or_else(|| tr("輸出路徑無效", "Invalid output path").to_owned())?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let temporary = directory.join(format!(".kuai-theme-{}-{stamp}", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&temporary)
        .map_err(|err| path_error(&temporary, err))?;
    let written = file.write_all(data).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| fs::hard_link(&temporary, path));
    let cleaned = fs::remove_file(&temporary).map_err(|err| path_error(&temporary, err));
    result.map_err(|err| path_error(path, err))?;
    cleaned
}

fn save_theme(name: &str, bytes: &[u8]) -> Result<(), String> {
    let path = theme_path(name)?;
    fs::create_dir_all(theme_dir()?).map_err(|err| path_error(&path, err))?;
    write_new(&path, bytes)?;
    println!("{} {name}", tr("已安裝主題", "Installed theme"));
    Ok(())
}

fn archive_entry<R: Read + io::Seek>(archive: &mut ZipArchive<R>, name: &str, limit: usize) -> Result<Vec<u8>, String> {
    let entry = archive.by_name(name).map_err(|err| format!("{name}: {err}"))?;
    if !entry.is_file() || entry.is_symlink() || entry.size() > limit as u64 {
        return Err(format!("{name}: {}", tr("主題套件成員無效或過大", "Invalid or oversized theme package entry")));
    }
    let size = entry.size() as usize;
    let data = read_bounded(entry, size).map_err(|err| format!("{name}: {err}"))?;
    if data.len() != size {
        return Err(format!("{name}: {}", tr("主題套件成員大小不符", "Incorrect theme package entry size")));
    }
    Ok(data)
}

fn install(path: &Path) -> Result<(), String> {
    let mut archive = ZipArchive::new(Cursor::new(read_file(path, MAX_ZIP)?))
        .map_err(|err| path_error(path, err))?;
    if archive.len() != 2 {
        return Err(tr("主題套件須包含 theme.json 和 animation.gif", "Theme package must contain theme.json and animation.gif").into());
    }
    let raw = archive_entry(&mut archive, METADATA_ENTRY, MAX_METADATA)?;
    let info: Value = serde_json::from_slice(&raw).map_err(|err| format!("{METADATA_ENTRY}: {err}"))?;
    let name = info["name"].as_str().ok_or_else(|| tr("主題套件缺少名稱", "Theme package is missing a name").to_owned())?;
    check_name(name)?;
    let bytes = archive_entry(&mut archive, GIF_ENTRY, MAX_GIF)?;
    let frames = validate_gif(&bytes)?;
    if info != metadata(name, frames) {
        return Err(tr("主題套件的版本、尺寸或影格資料無效", "Invalid theme package version, dimensions or frame count").into());
    }
    save_theme(name, &bytes)
}

fn metadata(name: &str, frames: usize) -> Value {
    json!({"version": 1, "name": name, "width": WIDTH, "height": HEIGHT, "frames": frames})
}

fn export(name: &str, path: &Path) -> Result<(), String> {
    let bytes = load(name)?;
    let info = metadata(name, validate_gif(&bytes)?);
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    for (entry, data) in [(METADATA_ENTRY, info.to_string().into_bytes()), (GIF_ENTRY, bytes)] {
        archive.start_file(entry, SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored))
            .map_err(|err| path_error(path, err))?;
        archive.write_all(&data).map_err(|err| path_error(path, err))?;
    }
    let data = archive.finish().map_err(|err| path_error(path, err))?.into_inner();
    write_new(path, &data)?;
    println!("{} {}", tr("已匯出主題", "Exported theme"), path.display());
    Ok(())
}

fn gif_options(output: ColorOutput) -> DecodeOptions {
    let mut options = DecodeOptions::new();
    options.set_color_output(output);
    options.set_memory_limit(gif::MemoryLimit::Bytes((MAX_PIXELS as u64 * 4).try_into().unwrap()));
    options.check_frame_consistency(true);
    // Accept FFmpeg GIFs that end a data block after the final pixel.
    // The decoder still requires complete frames and enforces the canvas bounds.
    options
}

fn invalid_theme_gif() -> String {
    tr("主題 GIF 須有 1 至 100 個完整的 320×378 影格", "Theme GIF requires 1 to 100 complete 320×378 frames").into()
}

fn validate_gif(bytes: &[u8]) -> Result<usize, String> {
    let mut decoder = gif_options(ColorOutput::Indexed).read_info(bytes)
        .map_err(|err| format!("GIF: {err}"))?;
    if (decoder.width(), decoder.height()) != (WIDTH, HEIGHT) {
        return Err(invalid_theme_gif());
    }
    let global_colors = decoder.global_palette().map_or(0, |palette| palette.len() / 3);
    let mut count = 0;
    while let Some(frame) = decoder.read_next_frame().map_err(|err| format!("GIF: {err}"))? {
        count += 1;
        let colors = frame.palette.as_ref().map_or(global_colors, |palette| palette.len() / 3);
        if count > MAX_FRAMES || (frame.left, frame.top, frame.width, frame.height) != (0, 0, WIDTH, HEIGHT)
            || frame.buffer.iter().any(|&index| index as usize >= colors)
            || frame.transparent.is_some_and(|index| index as usize >= colors)
        {
            return Err(invalid_theme_gif());
        }
    }
    if count == 0 {
        return Err(invalid_theme_gif());
    }
    Ok(count)
}

#[derive(Clone, Copy, Default)]
struct Transform {
    remove_bg: bool,
    crop: Option<[usize; 4]>,
    resize: Option<[usize; 2]>,
}

fn dimensions<const N: usize>(value: &str, separator: char) -> Option<[usize; N]> {
    let mut parts = value.split(separator);
    let mut numbers = [0; N];
    for number in &mut numbers {
        *number = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

fn parse_create<'a>(flags: &'a [&str], input: &Path) -> Result<(String, Transform), String> {
    let mut transform = Transform::default();
    let mut name = None;
    let mut flags = flags.iter().copied();
    while let Some(flag) = flags.next() {
        match flag {
            "--name" if name.is_none() => {
                name = Some(flags.next().ok_or_else(|| "--name NAME".to_owned())?);
            }
            "--remove-bg" if !transform.remove_bg => transform.remove_bg = true,
            "--crop" if transform.crop.is_none() => {
                transform.crop = Some(flags.next().and_then(|value| dimensions(value, ','))
                    .filter(|[_, _, width, height]| *width > 0 && *height > 0)
                    .ok_or_else(|| "--crop X,Y,W,H".to_owned())?);
            }
            "--resize" if transform.resize.is_none() => {
                transform.resize = Some(flags.next().and_then(|value| dimensions(value, 'x'))
                    .filter(|[width, height]| (1..=WIDTH as usize).contains(width) && (1..=HEIGHT as usize).contains(height))
                    .ok_or_else(|| format!("--resize WIDTHxHEIGHT ({} {WIDTH}×{HEIGHT})", tr("最大", "maximum")))?);
            }
            _ => return Err(format!("{} {flag}", tr("未知或重複的選項", "Unknown or duplicate option"))),
        }
    }
    let name = match name {
        Some(name) => name.to_owned(),
        None => input.file_stem().and_then(|name| name.to_str()).unwrap_or_default().to_ascii_lowercase(),
    };
    check_name(&name)?;
    Ok((name, transform))
}

fn create(path: &Path, flags: &[&str]) -> Result<(), String> {
    let (name, transform) = parse_create(flags, path)?;
    let file = regular_file(path, MAX_MEDIA).map_err(|err| path_error(path, err))?;
    let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_ascii_lowercase();
    let bytes = match ext.as_str() {
        "png" => encode(transform, |emit| read_png(file, emit)),
        "gif" => encode(transform, |emit| read_gif(file, emit)),
        "mp4" | "webm" => convert_video(file, &ext, transform),
        _ => return Err(tr("支援 PNG、GIF、MP4 和 WebM", "Supported inputs are PNG, GIF, MP4 and WebM").into()),
    }.map_err(|err| path_error(path, err))?;
    save_theme(&name, &bytes)
}

fn pixel_count(width: usize, height: usize) -> Result<usize, String> {
    if (1..=MAX_SIDE).contains(&width) && (1..=MAX_SIDE).contains(&height) && width * height <= MAX_PIXELS {
        return Ok(width * height);
    }
    Err(tr("素材尺寸超出上限", "Source image dimensions exceed the limit").into())
}

type Emit<'a> = dyn FnMut(&[u8], usize, usize, u16) -> Result<(), String> + 'a;

fn encode(transform: Transform, read_frames: impl FnOnce(&mut Emit<'_>) -> Result<(), String>) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut count = 0;
    {
        let mut encoder = Encoder::new(&mut bytes, WIDTH, HEIGHT, &[]).map_err(|err| format!("GIF: {err}"))?;
        encoder.set_repeat(Repeat::Infinite).map_err(|err| format!("GIF: {err}"))?;
        read_frames(&mut |rgba, width, height, delay| {
            count += 1;
            if count > MAX_FRAMES {
                return Err(invalid_theme_gif());
            }
            let mut canvas = transform.fit(rgba, width, height)?;
            let mut frame = indexed_frame(&mut canvas);
            frame.delay = delay.max(1);
            frame.dispose = DisposalMethod::Background;
            encoder.write_frame(&frame).map_err(|err| format!("GIF: {err}"))
        })?;
        encoder.into_inner().map_err(|err| format!("GIF: {err}"))?;
    }
    if count == 0 || bytes.len() > MAX_GIF {
        return Err(invalid_theme_gif());
    }
    Ok(bytes)
}

fn indexed_frame(canvas: &mut [u8]) -> Frame<'static> {
    let mut frame = Frame::from_rgba_speed(WIDTH, HEIGHT, canvas, 10);
    let Some(transparent) = frame.transparent else { return frame };
    let indices = frame.buffer.to_mut();
    // Quantization can assign an opaque pixel to the same color as a transparent pixel.
    if indices.iter().zip(canvas.chunks_exact(4)).any(|(&index, rgba)| index == transparent && rgba[3] != 0) {
        let palette = frame.palette.as_ref().expect("RGBA conversion creates a local palette");
        let mut usage = [0u32; 256];
        for (&index, rgba) in indices.iter().zip(canvas.chunks_exact(4)) {
            if rgba[3] != 0 {
                usage[index as usize] += 1;
            }
        }
        let colors = palette.len() / 3;
        let reserved = (0..colors).min_by_key(|&index| usage[index]).unwrap();
        let rgb = &palette[reserved * 3..][..3];
        let replacement = palette.chunks_exact(3).enumerate()
            .filter(|(index, _)| *index != reserved)
            .min_by_key(|(_, other)| color_distance(rgb, other)).unwrap().0 as u8;
        frame.transparent = Some(reserved as u8);
        for (index, rgba) in indices.iter_mut().zip(canvas.chunks_exact(4)) {
            if rgba[3] == 0 {
                *index = reserved as u8;
            } else if *index == reserved as u8 {
                *index = replacement;
            }
        }
    }
    frame
}

impl Transform {
    fn fit(self, rgba: &[u8], source_width: usize, source_height: usize) -> Result<Vec<u8>, String> {
        let [left, top, width, height] = self.crop.unwrap_or([0, 0, source_width, source_height]);
        if left.checked_add(width).is_none_or(|right| right > source_width)
            || top.checked_add(height).is_none_or(|bottom| bottom > source_height)
        {
            return Err(tr("裁切區域超出素材尺寸", "Crop falls outside the source dimensions").into());
        }
        let mut crop = Vec::with_capacity(width * height * 4);
        for row in top..top + height {
            let offset = (row * source_width + left) * 4;
            crop.extend_from_slice(&rgba[offset..offset + width * 4]);
        }
        if self.remove_bg {
            remove_border_background(&mut crop, width, height);
        }
        let [max_width, max_height] = self.resize.unwrap_or([WIDTH as usize, HEIGHT as usize]);
        let (output_width, output_height) = if max_width * height <= max_height * width {
            (max_width, (height * max_width / width).max(1))
        } else {
            ((width * max_height / height).max(1), max_height)
        };
        let mut canvas = vec![0; WIDTH as usize * HEIGHT as usize * 4];
        let left = (WIDTH as usize - output_width) / 2;
        let top = (HEIGHT as usize - output_height) / 2;
        for y in 0..output_height {
            let source_y = ((2 * y + 1) * height) / (2 * output_height);
            for x in 0..output_width {
                let source_x = ((2 * x + 1) * width) / (2 * output_width);
                let source = (source_y * width + source_x) * 4;
                if crop[source + 3] >= 128 {
                    let target = ((y + top) * WIDTH as usize + x + left) * 4;
                    canvas[target..target + 4].copy_from_slice(&crop[source..source + 4]);
                }
            }
        }
        Ok(canvas)
    }
}

fn color_distance(a: &[u8], b: &[u8]) -> i32 {
    a.iter().zip(b).take(3).map(|(&a, &b)| (i32::from(a) - i32::from(b)).pow(2)).sum()
}

fn remove_border_background(rgba: &mut [u8], width: usize, height: usize) {
    const TOLERANCE: i32 = 42 * 42;
    let corners = [0, width - 1, (height - 1) * width, width * height - 1];
    let mut samples = Vec::<[u8; 4]>::new();
    for corner in corners {
        let color = &rgba[corner * 4..][..4];
        if color[3] >= 128 && !samples.iter().any(|sample| color_distance(sample, color) <= TOLERANCE) {
            samples.push(color.try_into().unwrap());
        }
    }
    let mut pending = Vec::new();
    let mut seen = vec![false; width * height];
    let visit = |i: usize, rgba: &mut [u8], seen: &mut [bool], pending: &mut Vec<usize>| {
        if seen[i] { return; }
        seen[i] = true;
        let pixel = &mut rgba[i * 4..][..4];
        if pixel[3] < 128 || samples.iter().any(|sample| color_distance(sample, pixel) <= TOLERANCE) {
            pixel[3] = 0;
            pending.push(i);
        }
    };
    for x in 0..width {
        visit(x, rgba, &mut seen, &mut pending);
        visit((height - 1) * width + x, rgba, &mut seen, &mut pending);
    }
    for y in 0..height {
        visit(y * width, rgba, &mut seen, &mut pending);
        visit(y * width + width - 1, rgba, &mut seen, &mut pending);
    }
    while let Some(i) = pending.pop() {
        let x = i % width;
        let y = i / width;
        if x > 0 { visit(i - 1, rgba, &mut seen, &mut pending); }
        if x + 1 < width { visit(i + 1, rgba, &mut seen, &mut pending); }
        if y > 0 { visit(i - width, rgba, &mut seen, &mut pending); }
        if y + 1 < height { visit(i + width, rgba, &mut seen, &mut pending); }
    }
}

fn read_png(file: File, emit: &mut Emit<'_>) -> Result<(), String> {
    let mut decoder = png::Decoder::new(BufReader::new(file.take(MAX_MEDIA as u64)));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|err| format!("PNG: {err}"))?;
    let (width, height) = (reader.info().width as usize, reader.info().height as usize);
    let pixels = pixel_count(width, height)?;
    let mut decoded = vec![0; reader.output_buffer_size()];
    let output = reader.next_frame(&mut decoded).map_err(|err| format!("PNG: {err}"))?;
    let data = &decoded[..output.buffer_size()];
    use png::ColorType::{Grayscale, GrayscaleAlpha, Indexed, Rgb, Rgba};
    let mut rgba = Vec::with_capacity(pixels * 4);
    match output.color_type {
        Rgba => return emit(data, width, height, 100),
        Rgb => for pixel in data.chunks_exact(3) { rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]); },
        GrayscaleAlpha => for pixel in data.chunks_exact(2) { rgba.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]); },
        Grayscale => for &value in data { rgba.extend_from_slice(&[value, value, value, 255]); },
        Indexed => return Err("PNG: indexed conversion failed".into()),
    }
    emit(&rgba, width, height, 100)
}

fn read_gif(file: File, emit: &mut Emit<'_>) -> Result<(), String> {
    let mut decoder = gif_options(ColorOutput::RGBA).read_info(file.take(MAX_MEDIA as u64))
        .map_err(|err| format!("GIF: {err}"))?;
    let (width, height) = (decoder.width() as usize, decoder.height() as usize);
    let mut canvas = vec![0; pixel_count(width, height)? * 4];
    while let Some(frame) = decoder.read_next_frame().map_err(|err| format!("GIF: {err}"))? {
        let (left, top, frame_width, frame_height) = (frame.left as usize, frame.top as usize, frame.width as usize, frame.height as usize);
        let previous = (frame.dispose == DisposalMethod::Previous).then(|| canvas.clone());
        for row in 0..frame_height {
            let source = row * frame_width * 4;
            let target = ((top + row) * width + left) * 4;
            for (source, target) in frame.buffer[source..source + frame_width * 4].chunks_exact(4)
                .zip(canvas[target..target + frame_width * 4].chunks_exact_mut(4))
            {
                if source[3] != 0 {
                    target.copy_from_slice(source);
                }
            }
        }
        emit(&canvas, width, height, frame.delay)?;
        match frame.dispose {
            DisposalMethod::Background => for row in 0..frame_height {
                let target = ((top + row) * width + left) * 4;
                canvas[target..target + frame_width * 4].fill(0);
            },
            DisposalMethod::Previous => canvas = previous.unwrap(),
            _ => {}
        }
    }
    Ok(())
}

fn convert_video(file: File, ext: &str, transform: Transform) -> Result<Vec<u8>, String> {
    let mut command = Command::new("ffmpeg");
    command.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-max_alloc", "67108864",
        "-max_pixels", "4194304", "-threads", "1", "-filter_threads", "1",
        "-protocol_whitelist", "fd,pipe", "-f"]);
    if ext == "mp4" {
        command.args(["mov", "-enable_drefs", "0"]);
    } else {
        command.arg("matroska");
    }
    command.args(["-i", "fd:", "-map", "0:v:0", "-vf", "fps=10:round=up", "-frames:v", "100",
        "-c:v", "pam", "-pix_fmt", "rgba", "-f", "image2pipe", "pipe:1"]);
    let mut child = command.stdin(file).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
        .map_err(|err| format!("{}: {err}", tr("轉換影片需要 PATH 中的 ffmpeg", "Video conversion requires ffmpeg on PATH")))?;
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout was configured as a pipe"));
    let worker = std::thread::spawn(move || encode(transform, |emit| read_pam(&mut stdout, emit)));
    let deadline = Instant::now() + VIDEO_TIMEOUT;
    let stopped = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => break Err(tr("影片轉換逾時", "Video conversion timed out").to_owned()),
            Err(err) => break Err(format!("ffmpeg: {err}")),
        }
    };
    if stopped.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let encoded = worker.join().map_err(|_| tr("影片影格處理失敗", "Video frame processing failed").to_owned())?;
    let status = stopped?;
    if !status.success() {
        if let Err(err) = &encoded && err != &invalid_theme_gif() {
            return Err(err.clone());
        }
        return Err(format!("{} ({status})", tr("ffmpeg 無法轉換影片，請確認檔案有效且 ffmpeg 支援 fd 輸入", "ffmpeg could not convert the video. Verify that the file is valid and ffmpeg supports fd input")));
    }
    encoded
}

fn read_pam(reader: &mut impl BufRead, emit: &mut Emit<'_>) -> Result<(), String> {
    let mut line = String::new();
    let invalid = || tr("ffmpeg 回傳了無效的 PAM 影格", "ffmpeg returned an invalid PAM frame").to_owned();
    loop {
        line.clear();
        if reader.take(128).read_line(&mut line).map_err(|err| format!("PAM: {err}"))? == 0 {
            return Ok(());
        }
        if line.trim_end() != "P7" {
            return Err(invalid());
        }
        let (mut width, mut height) = (None, None);
        let (mut depth, mut max_value, mut rgba) = (false, false, false);
        let mut ended = false;
        for _ in 0..8 {
            line.clear();
            reader.take(128).read_line(&mut line).map_err(|err| format!("PAM: {err}"))?;
            let line = line.trim_end();
            if line == "ENDHDR" { ended = true; break; }
            match line.split_once(' ') {
                Some(("WIDTH", value)) => width = value.parse().ok(),
                Some(("HEIGHT", value)) => height = value.parse().ok(),
                Some(("DEPTH", "4")) => depth = true,
                Some(("MAXVAL", "255")) => max_value = true,
                Some(("TUPLTYPE", "RGB_ALPHA")) => rgba = true,
                _ => return Err(invalid()),
            }
        }
        let (Some(width), Some(height)) = (width, height) else { return Err(invalid()) };
        if !(ended && depth && max_value && rgba) {
            return Err(invalid());
        }
        let mut frame = vec![0; pixel_count(width, height)? * 4];
        reader.read_exact(&mut frame).map_err(|err| format!("PAM: {err}"))?;
        emit(&frame, width, height, 10)?;
    }
}
