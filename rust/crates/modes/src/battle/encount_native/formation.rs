//! Authored encounter icon rings in display coordinates.
use super::ENCOUNTER_DISPLAY_POINTS;
use uqm_engine::graphics::{geometry::Extent, geometry::Point};
use uqm_engine::math::{arctan, cosine, sine, square_root};

pub(super) fn encounter_icon(
    renderer: &uqm_engine::graphics::renderer::Renderer,
    icon: uqm_engine::battle::views::FrameRef<'_>,
) -> Option<uqm_engine::graphics::drawable::ContextFrame> {
    // The noncombat Ur-Quan drone deliberately has no encounter icon.
    let frame = icon.raw().non_null()?;
    Some(uqm_engine::graphics::drawable::ContextFrame::retain(renderer, frame).indexed_frame(0))
}

pub(super) fn encounter_icon_origin(index: usize, bounds: Extent, dimensions: (i32, i32)) -> Point {
    let (mut x, mut y) = ENCOUNTER_DISPLAY_POINTS[index % ENCOUNTER_DISPLAY_POINTS.len()];
    if index >= ENCOUNTER_DISPLAY_POINTS.len() {
        let radius = (square_root((i64::from(x).pow(2) + i64::from(y).pow(2)) as u32) as usize
            + (index / ENCOUNTER_DISPLAY_POINTS.len()) * 18) as u16;
        let angle = arctan(x, y);
        x = cosine(i32::from(angle), i32::from(radius));
        y = sine(i32::from(angle), i32::from(radius));
    }
    Point {
        x: (i32::from(x) + (dimensions.0 >> 1) - (i32::from(bounds.width) >> 1)) as i16,
        y: (i32::from(y) + (dimensions.1 >> 1) - (i32::from(bounds.height) >> 1)) as i16,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[serial_test::serial]
    fn noncombat_drone_has_no_encounter_icon() {
        let renderer = uqm_engine::graphics::renderer::Renderer::new();
        let icon = uqm_engine::battle::frames::FrameSelection::retain(
            &renderer,
            uqm_engine::graphics::drawable::FrameId::NULL,
        );
        assert!(encounter_icon(&renderer, icon.view()).is_none());
    }

    #[test]
    fn formation_centers_icons_without_changing_the_authored_first_ring() {
        let bounds = Extent {
            width: 8,
            height: 12,
        };
        let first = encounter_icon_origin(0, bounds, (242, 227));
        assert_eq!((first.x, first.y), (127, 158));
        let last = encounter_icon_origin(9, bounds, (242, 227));
        assert_eq!((last.x, last.y), (73, 80));
        let outer = encounter_icon_origin(10, bounds, (242, 227));
        assert!(outer.y > first.y);
        assert!(outer.x >= first.x);
    }
}
