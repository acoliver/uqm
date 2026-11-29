//! Live dialogue animation engine, ported from commanim.c (GPL-2.0-or-later).

use super::races::descriptor::AnimationDescriptor;
use crate::comm::Comm;

const RANDOM: u8 = 1;
const CIRCULAR: u8 = 2;
const YOYO: u8 = 4;
const WAIT_TALKING: u8 = 8;
const COLOR: u8 = 16;
const INTRO: u8 = 32;
const DONE: u8 = 64;
const DISABLED: u8 = 128;

#[derive(Clone, Copy)]
pub(crate) struct Sequence {
    alarm: u32,
    direction: i32,
    current: u16,
    next: u16,
    left: u16,
    kind: i32,
    change: i32,
}

impl Sequence {
    const EMPTY: Self = Self {
        alarm: 0,
        direction: 0,
        current: 0,
        next: 0,
        left: 0,
        kind: 0,
        change: 0,
    };

    fn neutral(&self, d: &AnimationDescriptor) -> bool {
        if d.anim_flags & CIRCULAR != 0 {
            self.next == 0
        } else {
            self.current == 0
        }
    }

    fn reset(&mut self) {
        self.direction = 0;
        self.current = 0;
        self.change = 1;
    }

    fn setup_ambient(d: &AnimationDescriptor, random: &mut impl FnMut() -> u32) -> Self {
        let mut s = Self {
            direction: 1,
            left: d.num_frames.into(),
            kind: i32::from(d.anim_flags & COLOR != 0),
            ..Self::EMPTY
        };
        if d.anim_flags & RANDOM != 0 {
            s.next = (random() % u32::from(d.num_frames)) as u16;
        } else if d.anim_flags & YOYO != 0 {
            s.next = 1;
            s.left = s.left.wrapping_sub(1);
        } else if d.anim_flags & CIRCULAR != 0 {
            s.current = u16::from(d.num_frames).wrapping_sub(1);
            s.next = 0;
        }
        s.alarm = restart_rate(d, random) + 1;
        s
    }

    fn advance_ambient(
        &mut self,
        d: &AnimationDescriptor,
        random: &mut impl FnMut() -> u32,
    ) -> bool {
        self.left = self.left.wrapping_sub(1);
        let active = self.left != 0 || (d.anim_flags & YOYO != 0 && self.next != 0);
        if active {
            self.alarm = frame_rate(d, random) + 1;
        } else {
            self.alarm = restart_rate(d, random) + 1;
            if d.anim_flags & RANDOM != 0 {
                self.next = 0;
            }
        }
        self.current = self.next;
        self.change = 1;
        if self.left == 0 {
            self.left = d.num_frames.into();
            if d.anim_flags & YOYO != 0 {
                self.left = self.left.wrapping_sub(1);
                self.direction = -self.direction;
            } else if d.anim_flags & CIRCULAR != 0 {
                self.next = u16::MAX;
            }
        }
        if d.anim_flags & RANDOM != 0 {
            self.next = frame_index(d, 0, random);
        } else {
            self.next = self.next.wrapping_add(self.direction as u16);
        }
        active
    }

    fn advance_talk(
        &mut self,
        d: &mut AnimationDescriptor,
        ticks: u32,
        live: AnimationDescriptor,
        random: &mut impl FnMut() -> u32,
    ) {
        if self.direction == 0 {
            self.direction = 1;
            if live.start_index != d.start_index {
                *d = live;
            }
            assert_eq!(self.current, 0);
            self.alarm = 0;
            d.anim_flags &= !DISABLED;
        }
        if self.alarm > ticks {
            self.alarm -= ticks;
            return;
        }
        self.alarm = frame_rate(d, random);
        self.change = 1;
        if self.current == 0 {
            self.current = frame_index(d, 1, random);
            self.alarm += restart_rate(d, random);
        } else {
            self.current = 0;
        }
    }

    fn advance_transit(
        &mut self,
        d: &mut AnimationDescriptor,
        ticks: u32,
        live: &mut AnimationDescriptor,
        random: &mut impl FnMut() -> u32,
    ) -> bool {
        let mut done = false;
        if self.direction == 0 {
            self.alarm = 0;
            d.anim_flags &= !DISABLED;
        }
        if self.alarm > ticks {
            self.alarm -= ticks;
            return false;
        }
        self.change = 1;
        if self.direction == 0 {
            // Preserve C's order: frame count comes from the old descriptor.
            self.left = d.num_frames.into();
            if live.anim_flags & DONE != 0 {
                self.direction = -1;
                self.current = u16::from(d.num_frames).wrapping_sub(1);
            } else if live.anim_flags & INTRO != 0 {
                self.direction = 1;
                if live.start_index != d.start_index {
                    *d = *live;
                }
                self.current = 0;
            }
        }
        self.left = self.left.wrapping_sub(1);
        if self.left == 0 {
            if self.direction == 1 {
                live.anim_flags &= !INTRO;
            } else if self.direction == -1 {
                live.anim_flags &= !DONE;
                d.anim_flags |= DISABLED;
                done = true;
            }
            self.direction = 0;
        } else {
            self.alarm = frame_rate(d, random);
            self.current = self.current.wrapping_add(self.direction as u16);
        }
        done
    }
}

fn talk_conflicts(ambient: &AnimationDescriptor, talking: &AnimationDescriptor) -> bool {
    ambient.anim_flags & talking.anim_flags & WAIT_TALKING != 0
}

#[cfg(test)]
#[test]
fn talk_conflicts_requires_both_animations_to_wait() {
    for (ambient, talking, expected) in [
        (0, 0, false),
        (WAIT_TALKING, 0, false),
        (0, WAIT_TALKING, false),
        (WAIT_TALKING, WAIT_TALKING, true),
        (CIRCULAR, CIRCULAR, false),
    ] {
        let ambient = AnimationDescriptor {
            anim_flags: ambient,
            ..Default::default()
        };
        let talking = AnimationDescriptor {
            anim_flags: talking,
            ..Default::default()
        };
        assert_eq!(talk_conflicts(&ambient, &talking), expected);
    }
}

fn frame_rate(d: &AnimationDescriptor, random: &mut impl FnMut() -> u32) -> u32 {
    u32::from(d.base_frame_rate) + random() % (u32::from(d.random_frame_rate) + 1)
}
fn restart_rate(d: &AnimationDescriptor, random: &mut impl FnMut() -> u32) -> u32 {
    u32::from(d.base_restart_rate) + random() % (u32::from(d.random_restart_rate) + 1)
}
fn frame_index(d: &AnimationDescriptor, from: u16, random: &mut impl FnMut() -> u32) -> u16 {
    (u32::from(from) + random() % (u32::from(d.num_frames) - u32::from(from))) as u16
}

pub(crate) mod runtime {
    use super::*;
    use uqm_engine::graphics::{geometry::Point, palette_cycle::PaletteCycle};

    const EMPTY_DESC: AnimationDescriptor = AnimationDescriptor {
        start_index: 0,
        num_frames: 0,
        anim_flags: 0,
        base_frame_rate: 0,
        random_frame_rate: 0,
        base_restart_rate: 0,
        random_restart_rate: 0,
        block_mask: 0,
    };

    pub(crate) struct RuntimeState {
        pub(crate) last_time: u32,
        pub(crate) sequences: [Sequence; 22],
        pub(crate) active_mask: u32,
        pub(crate) talk_desc: AnimationDescriptor,
        pub(crate) transit_desc: AnimationDescriptor,
        pub(crate) total: u16,
    }
    impl Default for RuntimeState {
        fn default() -> Self {
            Self {
                last_time: 0,
                sequences: [Sequence::EMPTY; 22],
                active_mask: 0,
                talk_desc: EMPTY_DESC,
                transit_desc: EMPTY_DESC,
                total: 0,
            }
        }
    }
    pub fn init_comm_animations(
        comm: &mut Comm,
        now: u32,
        random: &mut uqm_engine::math::RandomContext,
    ) {
        initialize_at(comm, now, &mut || random.next_random());
    }

    pub(crate) fn initialize_at(comm: &mut Comm, now: u32, random: &mut impl FnMut() -> u32) {
        comm.animation_runtime.active_mask = 0;
        comm.animation_runtime.talk_desc = comm.data.definition.alien_talk_desc;
        comm.animation_runtime.transit_desc = comm.data.definition.alien_transition_desc;
        comm.animation_runtime.transit_desc.anim_flags |= DISABLED;
        comm.animation_runtime.talk_desc.anim_flags |= DISABLED;
        comm.animation_runtime.sequences[0] = Sequence::EMPTY;
        comm.animation_runtime.sequences[1] = Sequence::EMPTY;
        for i in 0..usize::from(comm.data.definition.num_animations) {
            comm.animation_runtime.sequences[i + 2] =
                Sequence::setup_ambient(&comm.data.definition.alien_ambient_array[i], random);
        }
        comm.animation_runtime.total = 2 + comm.data.definition.num_animations;
        comm.animation_runtime.last_time = now;
    }

    pub fn process_comm_animations(
        comm: &mut Comm,
        mut full: i32,
        paused: i32,
        now: u32,
        random: &mut uqm_engine::math::RandomContext,
    ) -> i32 {
        if paused != 0 {
            PaletteCycle::step_transforms(&comm.presentation.renderer);
            return 0;
        }
        let next_mask = advance_at(comm, now, &mut || random.next_random());
        let context = comm.animation_context();
        context.with_batch(|| {
            if PaletteCycle::step_transforms(&comm.presentation.renderer) {
                full = 1;
            }
            for i in 0..usize::from(comm.data.definition.num_animations) {
                let sequence = &mut comm.animation_runtime.sequences[i + 2];
                let descriptor = &comm.data.definition.alien_ambient_array[i];
                if descriptor.anim_flags & DISABLED != 0
                    || sequence.kind != 1
                    || sequence.change == 0
                {
                    continue;
                }
                if let Some(palette) = &comm
                    .display
                    .assets
                    .as_ref()
                    .unwrap_or_else(|| panic!("conversation assets not loaded"))
                    .palette
                {
                    palette.transform(
                        &comm.presentation.renderer,
                        descriptor.start_index.wrapping_add(sequence.current),
                        sequence.alarm.wrapping_sub(1) as i16,
                    );
                }
                sequence.change = 0;
            }
            let change = draw_alien_frame(comm, comm.animation_runtime.total, full);
            for i in 0..usize::from(comm.data.definition.num_animations) {
                let descriptor = &mut comm.data.definition.alien_ambient_array[i];
                if descriptor.anim_flags & DISABLED == 0
                    && descriptor.anim_flags & INTRO != 0
                    && next_mask & (1 << i) == 0
                {
                    descriptor.anim_flags |= DISABLED;
                }
            }
            if full != 0 {
                1
            } else {
                change
            }
        })
    }

    pub(crate) fn advance_at(comm: &mut Comm, now: u32, random: &mut impl FnMut() -> u32) -> u32 {
        let elapsed = now.wrapping_sub(comm.animation_runtime.last_time);
        comm.animation_runtime.last_time = now;
        let mut next_mask = comm.animation_runtime.active_mask;
        let mut can_talk = true;
        for i in 0..usize::from(comm.data.definition.num_animations) {
            let s = &mut comm.animation_runtime.sequences[i + 2];
            let d = &comm.data.definition.alien_ambient_array[i];
            let bit = 1u32 << i;
            if d.anim_flags & DISABLED != 0 {
                continue;
            }
            let conflicts = talk_conflicts(d, &comm.data.definition.alien_talk_desc);
            if s.direction == 0 {
                if !conflicts {
                    s.direction = 1;
                }
            } else if s.alarm > elapsed {
                s.alarm -= elapsed;
            } else if comm.animation_runtime.active_mask & d.block_mask != 0 {
                assert_eq!(
                    comm.animation_runtime.active_mask & bit,
                    0,
                    "Check animations' mutual blocking masks"
                );
                assert!(s.neutral(d));
                s.alarm = restart_rate(d, random) + 1;
                continue;
            } else if s.advance_ambient(d, random) {
                comm.animation_runtime.active_mask |= bit;
                next_mask |= bit;
            } else {
                next_mask &= !bit;
            }
            if s.kind == 0 && s.direction != 0 && conflicts {
                if s.neutral(d) {
                    s.direction = 0;
                    next_mask &= !bit;
                } else {
                    can_talk = false;
                }
            }
        }
        comm.animation_runtime.active_mask = next_mask;
        process_talking(comm, elapsed, can_talk, random);
        next_mask
    }

    fn process_talking(
        comm: &mut Comm,
        elapsed: u32,
        can_talk: bool,
        random: &mut impl FnMut() -> u32,
    ) {
        let flags = comm.data.definition.alien_talk_desc.anim_flags;
        if can_talk
            && comm.data.definition.alien_talk_desc.num_frames > 0
            && flags & WAIT_TALKING != 0
        {
            let mut done = false;
            if flags & DONE != 0 && comm.data.definition.alien_transition_desc.num_frames > 0 {
                comm.data.definition.alien_transition_desc.anim_flags |= DONE;
            }
            if comm.data.definition.alien_transition_desc.anim_flags & (INTRO | DONE) != 0 {
                if comm.data.definition.alien_transition_desc.anim_flags & DONE != 0
                    && comm.animation_runtime.sequences[0].direction == 0
                {
                    comm.animation_runtime.sequences[1].reset();
                }
                done = comm.animation_runtime.sequences[0].advance_transit(
                    &mut comm.animation_runtime.transit_desc,
                    elapsed,
                    &mut comm.data.definition.alien_transition_desc,
                    random,
                );
            } else if flags & DONE == 0 {
                comm.animation_runtime.sequences[1].advance_talk(
                    &mut comm.animation_runtime.talk_desc,
                    elapsed,
                    comm.data.definition.alien_talk_desc,
                    random,
                );
            } else {
                comm.animation_runtime.sequences[1].reset();
                done = true;
            }
            if comm.data.definition.alien_talk_desc.anim_flags & DONE != 0 && done {
                comm.data.definition.alien_talk_desc.anim_flags &= !(WAIT_TALKING | DONE);
            }
        } else if comm.animation_runtime.sequences[1].direction == 0 {
            comm.animation_runtime.talk_desc.anim_flags |= DISABLED;
        }
    }

    pub fn draw_alien_frame(comm: &mut Comm, count: u16, full: i32) -> i32 {
        let context = comm.animation_context();
        let frame = comm.assets().frame.lease().context_frame(0);
        let mut change = 0;
        context.with_batch(|| {
            if full != 0 {
                context.draw_stamp(&frame, Point { x: 0, y: 0 });
                for descriptor in comm.data.definition.alien_ambient_array
                    [..usize::from(comm.data.definition.num_animations)]
                    .iter_mut()
                    .rev()
                {
                    if descriptor.anim_flags & (RANDOM | CIRCULAR | YOYO) != 0 {
                        continue;
                    }
                    descriptor.anim_flags |= DISABLED;
                    if descriptor.anim_flags & COLOR == 0 {
                        context.draw_stamp(
                            &frame.wrapped_frame(descriptor.start_index),
                            Point { x: 0, y: 0 },
                        );
                    }
                }
            }
            for i in (0..usize::from(count)).rev() {
                let sequence = &mut comm.animation_runtime.sequences[i];
                let descriptor = match i {
                    0 => &comm.animation_runtime.transit_desc,
                    1 => &comm.animation_runtime.talk_desc,
                    _ => &comm.data.definition.alien_ambient_array[i - 2],
                };
                if descriptor.anim_flags & DISABLED != 0
                    || sequence.kind != 0
                    || (full == 0 && sequence.change == 0)
                {
                    continue;
                }
                context.draw_stamp(
                    &frame.wrapped_frame(descriptor.start_index.wrapping_add(sequence.current)),
                    Point { x: 0, y: 0 },
                );
                sequence.change = 0;
                change = 1;
            }
        });
        change
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circular_neutral_last_and_restart_delay() {
        let d = AnimationDescriptor {
            num_frames: 3,
            anim_flags: CIRCULAR,
            base_frame_rate: 4,
            base_restart_rate: 9,
            ..Default::default()
        };
        let mut calls = 0;
        let mut rng = || {
            calls += 1;
            12
        };
        {
            let mut s = Sequence::setup_ambient(&d, &mut rng);
            assert_eq!((s.current, s.next, s.alarm), (2, 0, 10));
            assert!(s.neutral(&d));
            assert!(s.advance_ambient(&d, &mut rng));
            assert_eq!((s.current, s.next, s.alarm), (0, 1, 5));
            assert!(s.advance_ambient(&d, &mut rng));
            assert!(!s.advance_ambient(&d, &mut rng));
            assert_eq!((s.current, s.next, s.alarm), (2, 0, 10));
            assert!(s.neutral(&d));
        }
        assert_eq!(calls, 4);
    }

    #[test]
    fn yoyo_returns_to_neutral_before_becoming_inactive() {
        let d = AnimationDescriptor {
            num_frames: 3,
            anim_flags: YOYO,
            ..Default::default()
        };
        {
            let mut s = Sequence::setup_ambient(&d, &mut || 0);
            let mut frames = Vec::new();
            let mut active = Vec::new();
            for _ in 0..4 {
                active.push(s.advance_ambient(&d, &mut || 0));
                frames.push(s.current);
            }
            assert_eq!(frames, [1, 2, 1, 0]);
            assert_eq!(active, [true, true, true, false]);
            assert_eq!((s.next, s.direction), (1, 1));
            s.reset();
            assert_eq!((s.direction, s.current, s.change), (0, 0, 1));
        }
    }

    #[test]
    fn random_end_draws_neutral_but_still_consumes_next_rng() {
        let d = AnimationDescriptor {
            num_frames: 2,
            anim_flags: RANDOM,
            ..Default::default()
        };
        let mut calls = 0;
        let mut rng = || {
            calls += 1;
            1
        };
        {
            let mut s = Sequence::setup_ambient(&d, &mut rng);
            assert!(s.advance_ambient(&d, &mut rng));
            assert!(!s.advance_ambient(&d, &mut rng));
            assert_eq!((s.current, s.next), (0, 1));
        }
        assert_eq!(calls, 6);
    }

    #[test]
    fn talking_alternates_random_and_neutral_without_extra_rng_on_wait() {
        let mut d = AnimationDescriptor {
            start_index: 10,
            num_frames: 4,
            base_frame_rate: 5,
            base_restart_rate: 10,
            anim_flags: DISABLED,
            ..Default::default()
        };
        let live = d;
        let mut s = Sequence { ..Sequence::EMPTY };
        let mut calls = 0;
        let mut rng = || {
            calls += 1;
            2
        };
        {
            s.advance_talk(&mut d, 0, live, &mut rng);
            assert_eq!((s.current, s.alarm), (3, 15));
            s.advance_talk(&mut d, 14, live, &mut rng);
            assert_eq!((s.current, s.alarm), (3, 1));
            s.advance_talk(&mut d, 1, live, &mut rng);
            assert_eq!((s.current, s.alarm), (0, 5));
        }
        assert_eq!(calls, 4);
        assert_eq!(d.anim_flags & DISABLED, 0);
    }

    #[test]
    fn transition_finishes_done_before_switching_descriptor_for_intro() {
        let mut d = AnimationDescriptor {
            start_index: 10,
            num_frames: 2,
            ..Default::default()
        };
        let mut live = AnimationDescriptor {
            start_index: 30,
            num_frames: 2,
            anim_flags: INTRO | DONE,
            ..Default::default()
        };
        let mut s = Sequence { ..Sequence::EMPTY };
        {
            assert!(!s.advance_transit(&mut d, 0, &mut live, &mut || 0));
            assert_eq!((s.current, s.direction, d.start_index), (0, -1, 10));
            assert!(s.advance_transit(&mut d, 0, &mut live, &mut || 0));
            assert_eq!(live.anim_flags, INTRO);
            assert_ne!(d.anim_flags & DISABLED, 0);
            assert!(!s.advance_transit(&mut d, 0, &mut live, &mut || 0));
            assert_eq!((s.current, s.direction, d.start_index), (1, 1, 30));
            assert!(!s.advance_transit(&mut d, 0, &mut live, &mut || 0));
            assert_eq!(live.anim_flags, 0);
        }
    }
}

#[cfg(test)]
mod owner_tests {
    use super::*;

    #[test]
    #[serial_test::serial]
    fn initialized_sequences_survive_a_move_and_a_paused_frame() {
        let mut first = Comm::new();
        let second = Comm::new();
        first.data.definition.num_animations = 1;
        first.data.definition.alien_ambient_array[0].num_frames = 1;
        first.data.definition.alien_ambient_array[0].anim_flags = CIRCULAR;
        let mut random = uqm_engine::math::RandomContext::with_seed(1);
        runtime::init_comm_animations(&mut first, 0, &mut random);
        first.animation_runtime.last_time = 17;
        let mut moved = Box::new(first);
        assert_eq!(moved.animation_runtime.total, 3);
        assert_eq!(second.animation_runtime.total, 0);
        let paused_before = random.seed();
        assert_eq!(
            runtime::process_comm_animations(&mut moved, 0, 1, 0, &mut random),
            0
        );
        assert_eq!(random.seed(), paused_before, "a paused frame draws nothing");
        assert_eq!(moved.animation_runtime.last_time, 17);
        assert_eq!(moved.animation_runtime.total, 3);
    }
}

#[cfg(test)]
mod supplied_tests {
    use super::*;

    #[test]
    fn supplied_animation_clock_rng_and_descriptor_changes_use_the_live_engine() {
        let mut comm = Comm::new();
        comm.data.definition.num_animations = 2;
        for descriptor in &mut comm.data.definition.alien_ambient_array[..2] {
            *descriptor = AnimationDescriptor {
                start_index: 10,
                num_frames: 3,
                anim_flags: CIRCULAR,
                base_frame_rate: 2,
                base_restart_rate: 4,
                ..Default::default()
            };
        }
        comm.data.definition.alien_ambient_array[0].block_mask = 2;
        comm.data.definition.alien_ambient_array[1].block_mask = 1;
        let mut calls = 0;
        let mut rng = || {
            calls += 1;
            0
        };
        runtime::initialize_at(&mut comm, u32::MAX - 2, &mut rng);
        runtime::advance_at(&mut comm, 2, &mut rng);
        assert_eq!(comm.animation_runtime.active_mask, 1);
        assert_eq!(comm.animation_runtime.sequences[2].current, 0);
        assert_eq!(comm.animation_runtime.sequences[3].current, 2);
        comm.data.definition.alien_ambient_array[0].anim_flags |= DISABLED;
        runtime::advance_at(&mut comm, 5, &mut rng);
        assert_eq!(comm.animation_runtime.sequences[2].current, 0);
        assert_eq!(comm.animation_runtime.last_time, 5);
        assert_eq!(calls, 4);
    }
}
