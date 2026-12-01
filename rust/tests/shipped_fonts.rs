//! Every shipped font, loaded through the real resource loader, against an
//! independent decode of its glyph images: glyph metrics and alpha, font
//! leading, text measurement and where drawn text lands.
#![forbid(unsafe_code)]
use std::path::{Path, PathBuf};
use uqm_engine::graphics::context::LoadedContext;
use uqm_engine::graphics::drawable::LoadedDrawable;
use uqm_engine::graphics::font::{Font, LoadedFont};
use uqm_engine::graphics::geometry::{Color, Point, TextAlign};
use uqm_engine::test_support::{native_probe, native_session::ContentMount};

/// One glyph image as the original loader reads it (font.c, gfxload.c).
struct Expected {
    code: u32,
    width: i16,
    height: i16,
    alpha: Vec<u8>,
}

fn fonts_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../sc2/content/base/fonts")
}

/// The alpha of each pixel: the alpha channel, or the weighted grey of an
/// opaque image (`TFB_DrawCanvas_GetFontCharData`).
fn decode(path: &Path) -> (i16, i16, Vec<u8>) {
    let bytes = std::fs::read(path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap_or_else(|error| panic!("{path:?}: {error}"));
    let mut pixels = vec![
        0;
        reader
            .output_buffer_size()
            .unwrap_or_else(|| panic!("{path:?}: image too large"))
    ];
    let info = reader
        .next_frame(&mut pixels)
        .unwrap_or_else(|error| panic!("{path:?}: {error}"));
    pixels.truncate(info.line_size * info.height as usize);
    assert_eq!(info.bit_depth, png::BitDepth::Eight, "{path:?}");
    let grey =
        |r: u8, g: u8, b: u8| ((u32::from(r) * 2 + u32::from(g) * 4 + u32::from(b)) / 7) as u8;
    let alpha: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => pixels.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
        png::ColorType::Rgb => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| grey(p[0], p[1], p[2]))
            .collect(),
        png::ColorType::Grayscale => pixels.iter().map(|&v| grey(v, v, v)).collect(),
        other => panic!("{path:?}: unexpected shipped glyph format {other:?}"),
    };
    assert_eq!(alpha.len(), (info.width * info.height) as usize);
    (info.width as i16, info.height as i16, alpha)
}

/// The glyph images of a font directory, by character code. pt13.fon also
/// ships XPM copies of two glyphs; the loader reads PNG images only, so the
/// PNG copy is the glyph.
fn expected_glyphs(directory: &Path) -> Vec<Expected> {
    let mut glyphs: Vec<Expected> = std::fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("{directory:?}: {error}"))
        .map(|entry| {
            entry
                .unwrap_or_else(|error| panic!("{directory:?}: {error}"))
                .path()
        })
        .filter(|path| path.extension().is_some_and(|extension| extension == "png"))
        .map(|path| {
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default();
            let code = u32::from_str_radix(stem, 16)
                .unwrap_or_else(|error| panic!("{path:?}: glyph name: {error}"));
            assert!(
                code <= 0xffff,
                "{path:?}: glyph code outside the font range"
            );
            let (width, height, alpha) = decode(&path);
            Expected {
                code,
                width,
                height,
                alpha,
            }
        })
        .collect();
    glyphs.sort_by_key(|glyph| glyph.code);
    assert!(
        glyphs.windows(2).all(|pair| pair[0].code != pair[1].code),
        "{directory:?}: two images for one character"
    );
    glyphs
}

/// C: the baseline `GetFontData` places a glyph's hot spot on.
fn baseline(height: i16) -> i16 {
    match height {
        8 => 7,
        9 => 7,
        h if h > 9 => h - 3,
        h => h,
    }
}

fn check_metrics(name: &str, font: &Font, glyphs: &[Expected]) {
    for expected in glyphs {
        let glyph = font
            .glyph(expected.code)
            .unwrap_or_else(|| panic!("{name}: glyph {:#x} is missing", expected.code));
        let (w, h) = (expected.width, expected.height);
        assert_eq!(
            (glyph.extent.width, glyph.extent.height),
            (w, h),
            "{name} {:#x}",
            expected.code
        );
        assert_eq!(
            (glyph.disp.width, glyph.disp.height),
            (w + 1, h + 1),
            "{name} {:#x}",
            expected.code
        );
        assert_eq!(
            (glyph.hot_spot.x, glyph.hot_spot.y, glyph.pitch),
            (0, baseline(h), w as usize),
            "{name} {:#x}",
            expected.code
        );
        assert_eq!(*glyph.data, *expected.alpha, "{name} {:#x}", expected.code);
    }
    let tallest = glyphs.iter().map(|glyph| glyph.height).max().unwrap_or(0);
    let widest = glyphs.iter().map(|glyph| glyph.width).max().unwrap_or(0);
    assert_eq!(
        (font.leading, font.leading_width),
        ((tallest + 2) as u16, (widest + 1) as u16),
        "{name}"
    );
}

fn utf8(glyphs: &[&Expected]) -> Vec<u8> {
    glyphs
        .iter()
        .map(|glyph| {
            char::from_u32(glyph.code)
                .unwrap_or_else(|| panic!("glyph {:#x} is not a character", glyph.code))
        })
        .collect::<String>()
        .into_bytes()
}

/// Measure and draw a line of glyphs; every fully opaque glyph pixel has
/// the text colour and every transparent one keeps the background, at the
/// pen position the glyph advances leave.
fn check_line(
    renderer: &uqm_engine::graphics::renderer::Renderer,
    name: &str,
    loaded: &LoadedFont,
    line: &[&Expected],
) {
    let text = utf8(line);
    let rise = line
        .iter()
        .map(|glyph| baseline(glyph.height))
        .max()
        .unwrap_or(0);
    let base = Point::new(2, rise + 2);
    let measured = loaded
        .lease()
        .measure(&text, base, TextAlign::Left, u16::MAX);
    let mut expected_deltas: Vec<u8> = line.iter().map(|glyph| (glyph.width + 1) as u8).collect();
    *expected_deltas.last_mut().unwrap_or_else(|| unreachable!()) -= 1;
    assert_eq!(usize::from(measured.characters), line.len(), "{name}");
    assert_eq!(&measured.deltas[..line.len()], expected_deltas, "{name}");
    let top = line
        .iter()
        .map(|glyph| -baseline(glyph.height))
        .min()
        .unwrap_or(0);
    let bottom = line
        .iter()
        .map(|glyph| glyph.height + 1 - baseline(glyph.height))
        .max()
        .unwrap_or(0);
    let width: i16 = expected_deltas.iter().map(|&delta| i16::from(delta)).sum();
    assert_eq!(
        (
            measured.rect.corner.x,
            measured.rect.corner.y,
            measured.rect.extent.width,
            measured.rect.extent.height
        ),
        (base.x, base.y + top, width, bottom - top),
        "{name}"
    );

    let owner = LoadedContext::create(renderer, c"shipped font line");
    let context = owner.lease();
    let target = LoadedDrawable::create(renderer, 0, width + 8, base.y + 8, 1)
        .unwrap_or_else(|| panic!("{name}: line target allocation"));
    context.set_frame(target.lease().context_frame(0));
    let background = Color::rgb(0, 0, 0);
    let ink = Color::rgb(31, 67, 99);
    context.set_background(background);
    context.clear();
    context.draw_text(&loaded.lease(), &text, base, TextAlign::Left, ink);
    let frame = context.target();
    let mut pen = base.x;
    for glyph in line {
        let top = base.y - baseline(glyph.height);
        for y in 0..glyph.height {
            for x in 0..glyph.width {
                let alpha = glyph.alpha[(y * glyph.width + x) as usize];
                let expected = match alpha {
                    255 => ink,
                    0 => background,
                    _ => continue,
                };
                assert_eq!(
                    frame.pixel(Point::new(pen + x, top + y)),
                    expected,
                    "{name} {:#x} at ({x}, {y})",
                    glyph.code
                );
            }
        }
        pen += glyph.width + 1;
    }
}

#[test]
fn shipped_fonts_load_with_their_image_metrics_alpha_and_spacing() {
    let renderer = uqm_engine::graphics::renderer::Renderer::new();
    let directory = fonts_directory();
    let mount = ContentMount::new(&directory);
    let _graphics = native_probe::DrawQueue::init(&renderer);
    let mut names: Vec<String> = std::fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("{directory:?}: {error}"))
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            name.ends_with(".fon").then_some(name)
        })
        .collect();
    names.sort();
    assert_eq!(names.len(), 30, "shipped font count");
    for name in &names {
        let glyphs = expected_glyphs(&directory.join(name));
        let path =
            std::ffi::CString::new(name.as_str()).unwrap_or_else(|error| panic!("{name}: {error}"));
        let loaded = LoadedFont::load_file(&renderer, mount.content_directory(), &path)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        native_probe::with_font(&renderer, loaded.font(), |font| {
            check_metrics(name, font, &glyphs)
        });
        let drawable: Vec<&Expected> = glyphs
            .iter()
            .filter(|glyph| char::from_u32(glyph.code).is_some_and(|ch| !ch.is_control()))
            .collect();
        for line in drawable.chunks(32) {
            check_line(&renderer, name, &loaded, line);
        }
    }
    drop(mount);
}
