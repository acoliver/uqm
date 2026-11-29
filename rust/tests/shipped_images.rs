//! Every shipped animation, loaded through the real resource loader,
//! against its own `.ani` lines and an independent decode of each indexed
//! frame image: bounds, hot spot, colour map, transparent key and the
//! palette index of every pixel.
#![forbid(unsafe_code)]
use std::path::{Path, PathBuf};
use uqm_engine::graphics::drawable::{FrameKind, LoadedDrawable};
use uqm_engine::graphics::geometry::{Extent, HotSpot};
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

/// An indexed image the loader keeps as palette indexes: no transparency
/// table, or one whose entries are opaque but for at most one.
struct Indexed {
    width: i32,
    height: i32,
    indexes: Vec<u8>,
}

fn decode_indexed(path: &Path) -> Option<Indexed> {
    let bytes = std::fs::read(path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder
        .read_info()
        .unwrap_or_else(|error| panic!("{path:?}: {error}"));
    let info = reader.info();
    if info.color_type != png::ColorType::Indexed {
        return None;
    }
    if let Some(trns) = info.trns.as_deref() {
        let keyed = trns.iter().all(|&alpha| alpha == 0 || alpha == 255)
            && trns.iter().filter(|&&alpha| alpha == 0).count() <= 1;
        if !keyed {
            return None;
        }
    }
    let (width, height, depth) = (info.width, info.height, info.bit_depth as u32);
    let mut packed = vec![
        0;
        reader
            .output_buffer_size()
            .unwrap_or_else(|| panic!("{path:?}: image too large"))
    ];
    let output = reader
        .next_frame(&mut packed)
        .unwrap_or_else(|error| panic!("{path:?}: {error}"));
    let mut indexes = Vec::with_capacity((width * height) as usize);
    for row in packed.chunks(output.line_size).take(height as usize) {
        for x in 0..width {
            let bit = x * depth;
            let byte = row[(bit / 8) as usize];
            indexes.push((byte >> (8 - depth - bit % 8)) & ((1u16 << depth) - 1) as u8);
        }
    }
    Some(Indexed {
        width: width as i32,
        height: height as i32,
        indexes,
    })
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

#[test]
fn shipped_animations_keep_their_frames_indexes_and_keys() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../sc2/content/base");
    let mut found = Vec::new();
    animations(&base, &mut found);
    found.sort();
    assert!(found.len() > 500, "shipped animation count {}", found.len());
    let mount = ContentMount::new(&base);
    let _graphics = native_probe::DrawQueue::init();
    let mut indexed_frames = 0;
    for ani in &found {
        let lines = parse(ani);
        let relative = ani
            .strip_prefix(&base)
            .unwrap_or_else(|error| panic!("{ani:?}: {error}"));
        let path = std::ffi::CString::new(relative.to_string_lossy().as_bytes())
            .unwrap_or_else(|error| panic!("{ani:?}: {error}"));
        let loaded = LoadedDrawable::load_file(mount.content_directory(), &path)
            .unwrap_or_else(|error| panic!("{ani:?}: {error}"));
        let first = loaded.first_frame();
        assert_eq!(usize::from(first.count()), lines.len(), "{ani:?}");
        let parent = ani.parent().unwrap_or_else(|| unreachable!());
        for (index, line) in lines.iter().enumerate() {
            let frame = first.at(index as u16);
            let probe = native_probe::probe_frame(frame);
            let name = format!("{ani:?} frame {index}");
            assert_eq!(probe.kind, Some(FrameKind::Rom), "{name}");
            assert_eq!(
                probe.hot_spot,
                HotSpot::new(line.hot.0, line.hot.1),
                "{name}"
            );
            assert_eq!(probe.colormap_index, line.colormap, "{name}");
            let Some(image) = decode_indexed(&parent.join(&line.file)) else {
                continue;
            };
            indexed_frames += 1;
            assert_eq!(
                probe.bounds,
                Extent::new(image.width as i16, image.height as i16),
                "{name}"
            );
            assert_eq!(
                probe.key,
                u32::try_from(line.transparent).ok(),
                "{name}: transparent index"
            );
            for (y, row) in image.indexes.chunks(image.width as usize).enumerate() {
                assert_eq!(
                    native_probe::frame_index_row(frame, y as i32, image.width),
                    row,
                    "{name} row {y}"
                );
            }
        }
    }
    assert!(
        indexed_frames > 6000,
        "indexed shipped frames {indexed_frames}"
    );
    drop(mount);
}
