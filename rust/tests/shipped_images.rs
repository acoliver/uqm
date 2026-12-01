//! Every shipped animation, loaded through the real resource loader,
//! against its own `.ani` lines and an independent decode of each frame
//! image: bounds, hot spot, colour map, transparent key, the palette index
//! of every indexed pixel, the alpha mask and nearest scaling.
#![forbid(unsafe_code)]
use std::path::{Path, PathBuf};
use uqm_engine::graphics::context::LoadedContext;
use uqm_engine::graphics::drawable::{ContextFrame, FrameKind, LoadedDrawable};
use uqm_engine::graphics::geometry::{Color, Extent, HotSpot, Point};
use uqm_engine::test_support::{native_probe, native_session::ContentMount};

/// One `.ani` line: `file transparent colormap hotx hoty`.
struct Line {
    file: String,
    transparent: i32,
    colormap: i32,
    hot: (i16, i16),
}

fn parse(ani: &Path) -> Vec<Line> {
    let text = std::fs::read_to_string(ani).unwrap_or_else(|error| panic!("{ani:?}: {error}"));
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            assert_eq!(fields.len(), 5, "{ani:?}: {line}");
            let number = |field: &str| {
                field
                    .parse::<i32>()
                    .unwrap_or_else(|error| panic!("{ani:?}: {line}: {error}"))
            };
            Line {
                file: fields[0].to_owned(),
                transparent: number(fields[1]),
                colormap: number(fields[2]),
                hot: (number(fields[3]) as i16, number(fields[4]) as i16),
            }
        })
        .collect()
}

/// A frame image as decoded here, apart from the engine's loader.
struct Decoded {
    width: i32,
    height: i32,
    /// Palette indexes, for an image the loader keeps indexed: no
    /// transparency table, or one whose entries are opaque but for at most
    /// one.
    indexes: Option<Vec<u8>>,
    palette: Vec<Color>,
    /// One byte per pixel, 1 where the loaded frame's colour has alpha.
    occupancy: Vec<u8>,
}

/// The samples of one row, at most 16 bits each.
fn samples(row: &[u8], depth: u32, count: usize) -> Vec<u16> {
    match depth {
        16 => row
            .as_chunks::<2>()
            .0
            .iter()
            .take(count)
            .map(|bytes| u16::from_be_bytes(*bytes))
            .collect(),
        8 => row
            .iter()
            .take(count)
            .map(|&byte| u16::from(byte))
            .collect(),
        _ => (0..count as u32)
            .map(|index| {
                let bit = index * depth;
                let byte = row[(bit / 8) as usize];
                u16::from((byte >> (8 - depth - bit % 8)) & ((1u16 << depth) - 1) as u8)
            })
            .collect(),
    }
}

/// Decode `path` as the `.ani` line `transparent` asks. The alpha mask
/// follows what the loader keeps: an indexed image keeps its opaque PNG
/// palette, so every pixel is occupied, the transparent index included
/// (collisions test that index separately); RGB and grey images are
/// opaque; an image with alpha keeps it, and with `transparent == 0` its
/// black pixels lose it.
fn decode(path: &Path, transparent: i32) -> Decoded {
    let bytes = std::fs::read(path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder
        .read_info()
        .unwrap_or_else(|error| panic!("{path:?}: {error}"));
    let info = reader.info();
    let (color, depth) = (info.color_type, info.bit_depth as u32);
    let (width, height) = (info.width as usize, info.height as usize);
    let trns = info.trns.as_deref().map(<[u8]>::to_vec);
    let palette: Vec<Color> = info
        .palette
        .as_deref()
        .unwrap_or_default()
        .as_chunks::<3>()
        .0
        .iter()
        .map(|rgb| Color::rgb(rgb[0], rgb[1], rgb[2]))
        .collect();
    let mut packed = vec![
        0;
        reader
            .output_buffer_size()
            .unwrap_or_else(|| panic!("{path:?}: image too large"))
    ];
    let output = reader
        .next_frame(&mut packed)
        .unwrap_or_else(|error| panic!("{path:?}: {error}"));
    let channels = color.samples();
    let pixels: Vec<Vec<u16>> = packed
        .chunks(output.line_size)
        .take(height)
        .flat_map(|row| {
            samples(row, depth, width * channels)
                .chunks(channels)
                .map(<[u16]>::to_vec)
                .collect::<Vec<_>>()
        })
        .collect();
    let eight = |value: u16| if depth == 16 { value >> 8 } else { value };
    let black_is_clear =
        |rgb: [u16; 3], alpha: u16| u8::from(alpha != 0 && !(transparent == 0 && rgb == [0, 0, 0]));
    let keyed = trns.as_deref().is_none_or(|trns| {
        trns.iter().all(|&alpha| alpha == 0 || alpha == 255)
            && trns.iter().filter(|&&alpha| alpha == 0).count() <= 1
    });
    let occupancy = pixels
        .iter()
        .map(|pixel| match color {
            png::ColorType::Indexed if keyed => 1,
            png::ColorType::Indexed => {
                let index = usize::from(pixel[0]);
                let rgb = palette[index];
                let alpha = trns
                    .as_deref()
                    .and_then(|trns| trns.get(index))
                    .copied()
                    .unwrap_or(255);
                black_is_clear([rgb.r, rgb.g, rgb.b].map(u16::from), u16::from(alpha))
            }
            png::ColorType::Grayscale | png::ColorType::Rgb => 1,
            png::ColorType::GrayscaleAlpha => {
                let grey = eight(pixel[0]);
                black_is_clear([grey; 3], eight(pixel[1]))
            }
            png::ColorType::Rgba => black_is_clear(
                [eight(pixel[0]), eight(pixel[1]), eight(pixel[2])],
                eight(pixel[3]),
            ),
        })
        .collect();
    let indexes = (color == png::ColorType::Indexed && keyed)
        .then(|| pixels.iter().map(|pixel| pixel[0] as u8).collect());
    Decoded {
        width: width as i32,
        height: height as i32,
        indexes,
        palette,
        occupancy,
    }
}

fn animations(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in
        std::fs::read_dir(directory).unwrap_or_else(|error| panic!("{directory:?}: {error}"))
    {
        let path = entry
            .unwrap_or_else(|error| panic!("{directory:?}: {error}"))
            .path();
        if path.is_dir() {
            animations(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "ani") {
            found.push(path);
        }
    }
}

fn content_base() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../sc2/content/base")
}

/// Load every shipped animation and visit each frame with its `.ani` line
/// and independent decode.
fn visit_shipped_frames(
    renderer: &uqm_engine::graphics::renderer::Renderer,
    base: &Path,
    mount: &ContentMount,
    mut visit: impl FnMut(&str, &Line, &ContextFrame, &Decoded),
) {
    let mut found = Vec::new();
    animations(base, &mut found);
    found.sort();
    assert!(found.len() > 500, "shipped animation count {}", found.len());
    for ani in &found {
        let lines = parse(ani);
        let relative = ani
            .strip_prefix(base)
            .unwrap_or_else(|error| panic!("{ani:?}: {error}"));
        let path = std::ffi::CString::new(relative.to_string_lossy().as_bytes())
            .unwrap_or_else(|error| panic!("{ani:?}: {error}"));
        let loaded = LoadedDrawable::load_file(renderer, mount.content_directory(), &path)
            .unwrap_or_else(|error| panic!("{ani:?}: {error}"));
        let lease = loaded.lease();
        assert_eq!(usize::from(lease.frame_count()), lines.len(), "{ani:?}");
        let parent = ani.parent().unwrap_or_else(|| unreachable!());
        for (index, line) in lines.iter().enumerate() {
            let decoded = decode(&parent.join(&line.file), line.transparent);
            let frame = lease.context_frame(index);
            visit(&format!("{ani:?} frame {index}"), line, &frame, &decoded);
        }
    }
}

#[test]
fn shipped_animations_keep_their_frames_indexes_keys_and_masks() {
    let renderer = uqm_engine::graphics::renderer::Renderer::new();
    let base = content_base();
    let mount = ContentMount::new(&base);
    let _graphics = native_probe::DrawQueue::init(&renderer);
    let (mut frames, mut indexed_frames) = (0, 0);
    visit_shipped_frames(&renderer, &base, &mount, |name, line, frame, image| {
        frames += 1;
        let probe = native_probe::probe_frame(&renderer, frame.frame());
        assert_eq!(probe.kind, Some(FrameKind::Rom), "{name}");
        assert_eq!(
            probe.hot_spot,
            HotSpot::new(line.hot.0, line.hot.1),
            "{name}"
        );
        assert_eq!(probe.colormap_index, line.colormap, "{name}");
        assert_eq!(
            probe.bounds,
            Extent::new(image.width as i16, image.height as i16),
            "{name}"
        );
        assert_eq!(
            frame.alpha_occupancy().as_deref(),
            Some(image.occupancy.as_slice()),
            "{name}: alpha mask"
        );
        let Some(indexes) = &image.indexes else {
            return;
        };
        indexed_frames += 1;
        assert_eq!(
            probe.key,
            u32::try_from(line.transparent).ok(),
            "{name}: transparent index"
        );
        for (y, row) in indexes.chunks(image.width as usize).enumerate() {
            assert_eq!(
                native_probe::frame_index_row(&renderer, frame.frame(), y as i32, image.width),
                row,
                "{name} row {y}"
            );
        }
    });
    assert!(frames > 6900, "shipped frames {frames}");
    assert!(
        indexed_frames > 6000,
        "indexed shipped frames {indexed_frames}"
    );
    drop(mount);
}

/// The colour of map `map` at `index` in the colour maps this test installs.
fn test_color_map(map: usize, index: usize) -> Color {
    Color::rgb(
        index as u8,
        (map * 37) as u8,
        (255 - index) as u8 ^ map as u8,
    )
}

/// The source coordinate of each nearest-scaled target coordinate: start
/// at 0x6000 (16.16), step `((source - 1) << 16) / (target - 1)` and take
/// the whole part of each step.
fn nearest_sources(source: i32, target: i32) -> Vec<i32> {
    let step = if target > 1 {
        ((source - 1) << 16) / (target - 1)
    } else {
        0
    };
    let (mut at, mut position) = (0, 0x6000);
    (0..target)
        .map(|_| {
            at += position >> 16;
            position = (position & 0xffff) + step;
            at
        })
        .collect()
}

/// Draw an indexed frame at `scale` (256 is 1.0) with the nearest scaler
/// into a RAM frame and compare every pixel. The scaled image is
/// `size * scale / 256` (at least one pixel) with its hot spot scaled the
/// same way. Its key comes from the engine's `GetTransparentIndex`: a keyed
/// source scales to an unkeyed image that draws its key pixels, an unkeyed
/// one to an image keyed at index 0.
fn check_nearest(
    renderer: &uqm_engine::graphics::renderer::Renderer,
    name: &str,
    line: &Line,
    frame: &ContextFrame,
    image: &Decoded,
    scale: i32,
) {
    let Some(indexes) = &image.indexes else {
        return;
    };
    let extent = |size: i32| (size * scale / 256).max(i32::from(size != 0));
    let (width, height) = (extent(image.width), extent(image.height));
    let hot = Point::new(
        (i32::from(line.hot.0) * scale / 256) as i16,
        (i32::from(line.hot.1) * scale / 256) as i16,
    );
    let owner = LoadedContext::create(renderer, c"shipped nearest scale");
    let context = owner.lease();
    let target = LoadedDrawable::create(renderer, 0, width as i16, height as i16, 1)
        .unwrap_or_else(|| panic!("{name}: scale target allocation"));
    context.set_frame(target.lease().context_frame(0));
    let background = Color::rgb(1, 2, 3);
    context.set_background(background);
    context.clear();
    context.draw_scaled_stamp(frame, hot, scale, 1);
    let drawn = context.target();
    let (columns, rows) = (
        nearest_sources(image.width, width),
        nearest_sources(image.height, height),
    );
    for (y, &row) in rows.iter().enumerate() {
        for (x, &column) in columns.iter().enumerate() {
            let index = indexes[(row * image.width + column) as usize];
            let expected = if line.transparent < 0 && index == 0 {
                background
            } else if line.colormap == -1 {
                image.palette[usize::from(index)]
            } else {
                test_color_map(line.colormap as usize, usize::from(index))
            };
            assert_eq!(
                drawn.pixel(Point::new(x as i16, y as i16)),
                expected,
                "{name} at scale {scale}: ({x}, {y}) from ({column}, {row})"
            );
        }
    }
}

#[test]
fn shipped_indexed_frames_scale_through_the_nearest_scaler() {
    let renderer = uqm_engine::graphics::renderer::Renderer::new();
    let base = content_base();
    let mount = ContentMount::new(&base);
    let _graphics = native_probe::DrawQueue::init(&renderer);
    const MAPS: usize = 250;
    let mut table = vec![0, (MAPS - 1) as u8];
    for map in 0..MAPS {
        for index in 0..256 {
            let color = test_color_map(map, index);
            table.extend_from_slice(&[color.r, color.g, color.b]);
        }
    }
    native_probe::set_color_map(&renderer, &table);
    let mut scaled = 0;
    visit_shipped_frames(&renderer, &base, &mount, |name, line, frame, image| {
        if image.indexes.is_some() {
            scaled += 1;
        }
        for scale in [128, 200] {
            check_nearest(&renderer, name, line, frame, image, scale);
        }
    });
    assert!(scaled > 6000, "nearest-scaled shipped frames {scaled}");
    drop(mount);
}
