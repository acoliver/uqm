use uqm_engine::graphics::{geometry::Point, geometry::Rect};

pub(in crate::front_end) fn lines(bytes: &[u8], capacity: usize) -> impl Iterator<Item = &[u8]> {
    let end = bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(bytes.len());
    bytes[..end]
        .split_inclusive(|&byte| byte == b'\n')
        .take(capacity)
        .map(|line| line.strip_suffix(b"\n").unwrap_or(line))
}

pub(super) struct TextLine {
    pub text: Vec<u8>,
    pub baseline: Point,
}

pub(super) fn position_lines(
    lines: &mut [TextLine],
    clip: Rect,
    leading: i16,
    alignment: i32,
    width: i32,
) -> Rect {
    let (fade, mut y) = layout(clip, lines.len() as i32, leading, alignment);
    for line in lines {
        line.baseline = Point {
            x: (width / 2) as i16,
            y,
        };
        y = (i32::from(y) + i32::from(leading)) as i16;
    }
    fade
}

pub(super) fn layout(mut clip: Rect, count: i32, leading: i16, alignment: i32) -> (Rect, i16) {
    let height = count * i32::from(leading);
    let first = match alignment {
        84 => leading,
        77 => ((i32::from(clip.extent.height) - height) / 2) as i16,
        _ => (i32::from(clip.extent.height) - height) as i16,
    };
    clip.corner.y = (i32::from(clip.corner.y) + i32::from(first) - i32::from(leading)) as i16;
    clip.extent.height = ((count + 1) * i32::from(leading)) as i16;
    (clip, first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uqm_engine::graphics::geometry::Extent;

    #[test]
    fn position_lines_updates_baselines_without_changing_the_text() {
        let clip = Rect {
            corner: Point { x: 4, y: 10 },
            extent: Extent {
                width: 160,
                height: 100,
            },
        };
        let mut lines: [_; 2] = std::array::from_fn(|_| TextLine {
            text: b"hello".to_vec(),
            baseline: Point { x: 0, y: 0 },
        });
        let fade = position_lines(&mut lines, clip, 8, 77, 320);
        assert_eq!((lines[0].baseline.x, lines[0].baseline.y), (160, 42));
        assert_eq!((lines[1].baseline.x, lines[1].baseline.y), (160, 50));
        assert_eq!((fade.corner.y, fade.extent.height), (44, 24));
        assert!(lines.iter().all(|line| line.text == b"hello"));
    }

    #[test]
    fn vertical_layout_preserves_script_alignment_and_fade_padding() {
        let clip = Rect {
            corner: Point { x: 4, y: 10 },
            extent: Extent {
                width: 160,
                height: 100,
            },
        };
        for (alignment, baseline, top) in [(84, 8, 10), (77, 42, 44), (0, 84, 86)] {
            let (fade, first) = layout(clip, 2, 8, alignment);
            assert_eq!(first, baseline);
            assert_eq!((fade.corner.x, fade.corner.y), (4, top));
            assert_eq!((fade.extent.width, fade.extent.height), (160, 24));
        }
        let (fade, first) = layout(clip, 0, 8, 77);
        assert_eq!(first, 50);
        assert_eq!(fade.extent.height, 8);
    }
}
