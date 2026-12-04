pub use super::crc::CrcState;
use uqm_engine::battle::views::ElementState;
use uqm_engine::graphics::{geometry::Extent, geometry::Point};
use uqm_engine::math::velocity::VelocityDesc;

fn crc_process_extent(state: &mut CrcState, value: &Extent) {
    state.u16_le(value.width as u16);
    state.u16_le(value.height as u16);
}

fn crc_process_velocity(state: &mut CrcState, value: &VelocityDesc) {
    state.u16_le(value.travel_angle);
    crc_process_extent(state, &value.vector);
    crc_process_extent(state, &value.fract);
    crc_process_extent(state, &value.error);
    crc_process_extent(state, &value.incr);
}

fn crc_process_point(state: &mut CrcState, value: &Point) {
    state.u16_le(value.x as u16);
    state.u16_le(value.y as u16);
}

pub fn crc_process_element(state: &mut CrcState, value: &ElementState) {
    if value.flags & (1 << 15) != 0 {
        return;
    }
    state.u16_le(value.flags);
    state.u16_le(value.life);
    state.u16_le(value.hits);
    state.update(value.mass);
    state.update(value.turn);
    state.update(value.thrust);
    crc_process_velocity(state, &value.velocity);
    crc_process_point(state, &value.current.location);
    crc_process_point(state, &value.next.location);
}

pub(super) fn game_checksum(cx: &uqm_engine::battle::Cx<'_>) -> u32 {
    let mut state = CrcState::new();
    state.u32_le(cx.world.random.seed());
    let mut link = cx.elements().head();
    while let Some(id) = link {
        crc_process_element(&mut state, &cx.element(id));
        link = cx.elements().succ(id);
    }
    state.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use uqm_engine::graphics::geometry::Extent;
    use uqm_engine::graphics::geometry::Point;

    #[test]
    #[serial_test::serial]
    fn game_checksum_uses_the_supplied_context_and_preserves_the_rng() {
        let mut other = uqm_engine::Game::new();
        other.kernel.reset_element_capacity(1);
        let mut other_battle = uqm_engine::battle::Battle::new();
        let mut other_cx =
            uqm_engine::battle::Cx::new(&mut other_battle, &mut other.world, &mut other.kernel);
        let id = other_cx.alloc_element().unwrap();
        other_cx.element_mut(id).mass = 7;
        other_cx.put(id);
        let mut game = uqm_engine::Game::new();
        game.world.random.reseed(1234);
        let mut battle = uqm_engine::battle::Battle::new();
        let cx = uqm_engine::battle::Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        let mut expected = CrcState::new();
        expected.u32_le(1234);
        let actual = game_checksum(&cx);
        assert_eq!(
            cx.world.random.seed(),
            1234,
            "a checksum read consumes no draw"
        );
        assert_eq!(actual, expected.finish());
        assert!(cx.elements().head().is_none());
    }

    #[test]
    fn c_element_checksum_vector_excludes_background_objects() {
        use uqm_engine::battle::views::{FrameSelection, Frames, Image, Visual};
        let visual = Visual {
            location: Point { x: 0, y: 0 },
            image: Image {
                frame: FrameSelection::ABSENT,
                frames: Frames::default(),
            },
        };
        let mut element = ElementState {
            player: 0,
            flags: 0,
            life: 0,
            hits: 0,
            mass: 0,
            turn: 0,
            thrust: 0,
            color_cycle: 0,
            velocity: crate::battle::velocity::VelocityDesc::new(),
            current: visual.clone(),
            next: visual,
            pre: None,
            post: None,
            collide: None,
            death: None,
        };
        element.flags = 0x4567;
        element.life = 1234;
        element.hits = 5678;
        element.mass = 255;
        element.turn = 17;
        element.thrust = 33;
        element.velocity.travel_angle = 42;
        element.velocity.vector = Extent {
            width: -123,
            height: 456,
        };
        element.velocity.fract = Extent {
            width: -1,
            height: 32767,
        };
        element.velocity.error = Extent {
            width: -32768,
            height: 123,
        };
        element.velocity.incr = Extent {
            width: 15,
            height: -25,
        };
        element.current.location = Point { x: -456, y: 789 };
        element.next.location = Point {
            x: 30000,
            y: -30000,
        };
        let mut state = CrcState::new();
        crc_process_element(&mut state, &element);
        // Captured from the original checksum.c and crc.c integer routines.
        assert_eq!(state.finish(), 0x6850e519);
        element.flags |= 1 << 15;
        crc_process_element(&mut state, &element);
        assert_eq!(state.finish(), 0x6850e519);
    }
}
