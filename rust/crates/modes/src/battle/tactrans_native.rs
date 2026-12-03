//! Ship death, replacement, warp transitions, and battle-end synchronization.

use crate::battle::context_access::ContextOps;

pub const fn minimum_ditty_frames(ticks_per_second: u32) -> u16 {
    (ticks_per_second * 3 / (ticks_per_second / 24)) as u16
}

pub const fn cleanup_lifetime(minimum: u16, music_started: bool, winner: bool) -> u16 {
    (if winner {
        minimum.wrapping_add(1)
    } else if music_started {
        minimum
    } else {
        1
    })
    .wrapping_add(1)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExplosionStep {
    pub fragments: u8,
    pub hide_primitive: bool,
    pub clear_preprocess: bool,
}

pub const fn explosion_step(tick: u8) -> ExplosionStep {
    ExplosionStep {
        fragments: match tick {
            25 | 0 | 1 | 2 | 20 | 21 | 22 | 23 | 24 => 1,
            3 | 4 | 5 | 18 | 19 => 2,
            _ => 3,
        },
        hide_primitive: tick == 15,
        clear_preprocess: tick == 25,
    }
}

fn explosion_position_random(random: u32) -> (u16, u16) {
    let angle = (random >> 16) as u8 as u16;
    let mut distance = ((random as u8 % 8) as u16) << uqm_engine::math::battle_types::ONE_SHIFT;
    if ((random >> 8) as u8) < (256 / 3) as u8 {
        distance += 8 << uqm_engine::math::battle_types::ONE_SHIFT;
    }
    (angle, distance)
}

fn explosion_velocity_random(random: u32) -> (u16, u16) {
    (
        random as u8 as u16,
        (((random >> 8) as u8 % 5) as u16)
            << (uqm_engine::math::battle_types::ONE_SHIFT
                + uqm_engine::math::velocity::VELOCITY_SHIFT),
    )
}

fn wrap_coord(value: i16, width: i32) -> i16 {
    let v = value as i32;
    (if v < 0 {
        v + width
    } else if v >= width {
        v - width
    } else {
        v
    }) as u16 as i16
}

const ION_COLORS: [(u8, u8, u8); 12] = [
    (31, 21, 0),
    (31, 17, 0),
    (31, 14, 0),
    (31, 10, 0),
    (31, 7, 0),
    (31, 3, 0),
    (31, 0, 0),
    (27, 0, 0),
    (23, 0, 0),
    (19, 0, 0),
    (15, 0, 0),
    (11, 0, 0),
];
const FLEE_COLORS: [(u8, u8, u8); 20] = [
    (10, 0, 0),
    (14, 0, 0),
    (19, 0, 0),
    (23, 0, 0),
    (27, 0, 0),
    (31, 0, 0),
    (31, 4, 4),
    (31, 10, 10),
    (31, 15, 15),
    (31, 19, 19),
    (31, 25, 25),
    (31, 19, 19),
    (31, 15, 15),
    (31, 10, 10),
    (31, 4, 4),
    (31, 0, 0),
    (27, 0, 0),
    (23, 0, 0),
    (19, 0, 0),
    (14, 0, 0),
];

/// One cycle step, retaining the BYTE decrements and half-speed rounding.
pub fn flee_cycle(index: u8, thrust: u8) -> (u8, u8, u8) {
    let next = index.wrapping_add(1);
    let next = if next == FLEE_COLORS.len() as u8 {
        0
    } else {
        next
    };
    let thrust = if next == 0 {
        thrust.wrapping_sub(1)
    } else {
        thrust
    };
    let wait = if thrust != 0 {
        ((thrust - 1) >> 1) + 1
    } else if next != 10 {
        1
    } else {
        0
    };
    (next, thrust, wait)
}

pub mod engine {
    use super::*;
    use crate::battle::battle_native::engine::battle_song;
    use crate::battle::battle_native::engine::rgb15;
    use crate::battle::encount_native::fleet_is_infinite;
    use crate::supermelee::native::protocol::Driver;
    use uqm_engine::battle::ai_constants::{
        LEFT, MAX_SHIP_MASS, PLAY_VICTORY_DITTY, RIGHT, SPECIAL, THRUST, WEAPON,
    };
    use uqm_engine::battle::flags::{
        APPEARING, CHANGING, CREW_OBJECT, DISAPPEARING, FINITE_LIFE, HYPERJUMP_LIFE,
        NEUTRAL_PLAYER_NUM, NONSOLID, NORMAL_LIFE, NUM_EXPLOSION_FRAMES, PLAYER_SHIP,
        STAMPFILL_PRIMITIVE,
    };
    use uqm_engine::battle::net::NetState;

    use crate::ui::settings::GAME_SOUND_PRIORITY;
    use uqm_content::ships::native::{cosine, facing_to_angle, sine};
    use uqm_engine::battle::views::SharedFrames;
    use uqm_engine::battle::ElementHook;
    use uqm_engine::battle::{Cx, ElementFn, ElementId, Parent};
    use uqm_engine::battle::{EMPTY_PRIMITIVE, STAMP_PRIMITIVE};
    use uqm_engine::math::battle_types::{MAX_REDUCTION, ONE_SHIFT};
    use uqm_engine::species::species_id::SPECIES_ID_NO_ID;
    use uqm_engine::time::counter_abi::ONE_SECOND;
    use uqm_engine::world::activity::activity_flags::{CHECK_ABORT, IN_BATTLE};

    use uqm_engine::battle::world_elements::crew_preprocess;

    use crate::battle::ship_native::engine::animation_preprocess;

    use crate::battle::status_native::engine::post_process_status;

    use crate::battle::ship_native::engine::ship_preprocess;

    use crate::battle::ship_native::engine::ship_postprocess;

    fn same_callback(
        a: Option<uqm_engine::battle::ElementHook>,
        b: Option<uqm_engine::battle::ElementHook>,
    ) -> bool {
        a.map(|f| f.id) == b.map(|f| f.id)
    }

    pub(crate) fn opponent_alive(cx: &Cx<'_>, test: uqm_engine::battle::ShipId) -> bool {
        let mut next = cx.elements().head();
        while let Some(e) = next {
            next = cx.elements().succ(e);
            if let Parent::Ship(ship) = cx.parent(e) {
                if ship != test && cx.race_stats(ship).ship_info.crew_level == 0 {
                    return false;
                }
            }
        }
        true
    }

    pub(crate) fn play_ditty(cx: &mut Cx<'_>, ship: uqm_engine::battle::ShipId) {
        crate::ui::settings::play_loaded_music(cx.world, cx.desc(ship).victory_music(), 0, 3);
        cx.kernel.ditty_playing = 1;
    }

    pub fn stop_ditty(kernel: &mut uqm_engine::Kernel) {
        if kernel.ditty_playing != 0 {
            crate::ui::settings::stop_battle_music();
        }
        kernel.ditty_playing = 0;
    }

    pub fn reset_winner(kernel: &mut uqm_engine::Kernel) {
        kernel.winner = None;
    }

    fn ready_for_battle_end(
        driver: &mut Driver<'_, '_, '_>,
        inputs: &[Option<uqm_engine::battle::input::InputContext>; 2],
    ) -> bool {
        let (cx, io) = driver.parts();
        if uqm_engine::observe::battle::replacement_gate(
            &mut cx.kernel.ditty_playing,
            uqm_engine::sound::music::plr_playing_current,
            io,
        ) {
            return false;
        }
        inputs.iter().all(|input| {
            input
                .as_ref()
                .unwrap_or_else(|| panic!("missing player input"))
                .battle_end_ready(driver)
        })
    }

    pub fn preprocess_dead_ship(cx: &mut Cx<'_>, _ship: ElementId) {
        cx.silence_battle_sounds();
    }

    /// # Safety
    /// `dead` must be a live dying ship element with an attached starship; its display queue and audio state must be initialized.
    pub fn cleanup_dead_ship(cx: &mut Cx<'_>, dead: ElementId) {
        cx.silence_battle_sounds();
        let dead_ship = cx.owner(dead);
        cx.ship_state_mut(dead_ship).crew = cx.desc(dead_ship).stats.ship_info.crew_level;
        let mut music_started = false;
        let mut next = cx.elements().head();
        while let Some(e) = next {
            next = cx.elements().succ(e);
            let parent = cx.parent(e);
            if parent == Parent::Ship(dead_ship) {
                cx.set_parent(e, None);
                if cx.element(e).flags & CREW_OBJECT as u16 == 0
                    || !same_callback(
                        cx.element(e).pre,
                        Some(uqm_engine::battle::ElementHook::new(
                            "battle::world_elements::crew_preprocess",
                            crew_preprocess,
                        )),
                    )
                {
                    cx.primitive_style_mut(e).kind = EMPTY_PRIMITIVE;
                    cx.element_mut(e).set_life_span(0);
                    cx.element_mut(e).flags = (NONSOLID | DISAPPEARING | FINITE_LIFE) as u16;
                    cx.element_mut(e).pre = None;
                    cx.element_mut(e).post = None;
                    cx.element_mut(e).death = None;
                    cx.element_mut(e).collide = None;
                }
            }
            if let Parent::Ship(ship) = parent {
                if cx.ship(ship).state.status & PLAY_VICTORY_DITTY as u16 != 0 {
                    music_started = true;
                    cx.play_ditty(ship);
                    cx.ship_state_mut(ship).status &= !(PLAY_VICTORY_DITTY as u16);
                }
            }
        }
        let life = cleanup_lifetime(
            minimum_ditty_frames(ONE_SECOND),
            music_started,
            Some(dead_ship) == cx.winner(),
        );
        cx.element_mut(dead).set_life_span(life);
        cx.element_mut(dead).death = Some(ElementHook::new(
            "battle::tactrans_native::new_ship",
            new_ship,
        ));
        cx.element_mut(dead).pre = Some(ElementHook::new(
            "battle::tactrans_native::preprocess_dead_ship",
            preprocess_dead_ship,
        ));
        cx.element_mut(dead).flags &= !(DISAPPEARING as u16);
        cx.set_parent(dead, Some(dead_ship));
    }

    fn set_min_ship_life_span(cx: &mut Cx<'_>, ship: ElementId, life: u16) {
        let state = cx.element(ship);
        if same_callback(
            state.death,
            Some(uqm_engine::battle::ElementHook::new(
                "battle::tactrans_native::new_ship",
                new_ship,
            )),
        ) {
            assert_ne!(state.flags & FINITE_LIFE as u16, 0);
            assert_eq!(state.flags & DISAPPEARING as u16, 0);
            if state.life < life {
                cx.element_mut(ship).life = life;
            }
        }
    }

    fn check_other_ship_life_span(cx: &mut Cx<'_>, dead: ElementId) {
        let owner = cx.owner(dead);
        let winner = cx.winner();
        if let Some(winner) = winner
            .filter(|&winner| owner != winner && cx.race_stats(winner).ship_info.crew_level == 0)
        {
            set_min_ship_life_span(
                cx,
                cx.ship_element(winner),
                cx.element(dead).life.wrapping_add(1),
            );
        } else if winner.is_none() {
            let mut next = cx.elements().head();
            while let Some(e) = next {
                next = cx.elements().succ(e);
                if let Parent::Ship(ship) = cx.parent(e) {
                    if e != dead && cx.race_stats(ship).ship_info.crew_level == 0 {
                        set_min_ship_life_span(cx, e, cx.element(dead).life);
                    }
                }
            }
        }
    }

    pub fn new_ship(cx: &mut Cx<'_>, dead: ElementId) {
        cx.replace_dead_ship(dead);
    }

    /// Run the replacement transition with an explicit selection/spawn boundary.
    ///
    /// # Safety
    /// As for `new_ship`. The picker must return the next-ship result for the
    /// supplied player and must not retain the outgoing ship pointer.
    pub fn new_ship_with_picker(
        cx: &mut Cx<'_>,
        dead: ElementId,
        pick: impl FnOnce(&mut Cx<'_>, uqm_engine::battle::ShipId, u16) -> bool,
    ) {
        let net = cx.b.active_network();
        let ship = cx.owner(dead);
        let inputs = cx.kernel.player_input.clone();
        // Element hooks enter without the frame's Io. Keep their runtime observer
        // and protocol borrow for the whole synchronous replacement.
        let mut observer = cx.kernel.input_runtime().observer();
        let mut io = uqm_engine::observe::Io {
            observer: observer.as_mut(),
        };
        let mut driver = Driver::battle(cx, &mut io);
        if !ready_for_battle_end(&mut driver, &inputs) {
            let cx = driver.context();
            cx.element_mut(dead).flags &= !(DISAPPEARING as u16);
            cx.element_mut(dead).life = cx.element(dead).life.wrapping_add(1);
            check_other_ship_life_span(cx, dead);
            return;
        }
        let cx = driver.context();
        cx.set_winner_slot(None);
        stop_ditty(cx.kernel);
        crate::ui::settings::stop_battle_music();
        uqm_engine::sound::heart_ffi::stop_sound();
        cx.set_parent(dead, None);
        let restart = opponent_alive(cx, ship);
        let descriptor = cx
            .take_descriptor(ship)
            .unwrap_or_else(|| panic!("dead ship descriptor"));
        descriptor.unload(cx.world, cx.kernel.trace(), true);

        let _pause = cx.kernel.space_context.map(|context| {
            uqm_engine::graphics::context::ContextLease::retain(&cx.kernel.renderer, context)
                .pause_batch()
        });
        if let Some(net) = &net {
            net.init_end_frames();
        }
        if net
            .as_ref()
            .is_some_and(|net| !net.negotiate(true, NetState::InterBattle, &mut driver))
        {
            clear_in_battle(driver.context());
            return;
        }
        let cx = driver.context();
        if fleet_is_infinite(cx.world, cx.ship_state(ship).player as u16) == 0 {
            crate::battle::encount_native::engine::update_ship_frag_crew(cx, ship);
            cx.set_ship_species(ship, SPECIES_ID_NO_ID);
        }
        if pick(cx, ship, cx.ship_state(ship).player as u16) {
            if net
                .as_ref()
                .is_some_and(|net| !net.negotiate(true, NetState::InBattle, &mut driver))
            {
                clear_in_battle(driver.context());
                return;
            }
            if restart {
                let cx = driver.context();
                battle_song(cx.kernel, cx.world, true);
            }
        } else if cx.b.counters.contains(&0) {
            clear_in_battle(cx);
        } else {
            cx.world.set_activity(cx.world.activity() | CHECK_ABORT);
        }
    }

    fn clear_in_battle(cx: &mut Cx<'_>) {
        cx.world.set_activity(cx.world.activity() & !IN_BATTLE);
    }

    pub fn explosion_preprocess(cx: &mut Cx<'_>, ship: ElementId) {
        let tick =
            ((NUM_EXPLOSION_FRAMES * 3) as u16).wrapping_sub(cx.element(ship).life_span()) as u8;
        let step = explosion_step(tick);
        if step.clear_preprocess {
            cx.element_mut(ship).pre = None;
        }
        if step.hide_primitive {
            cx.primitive_style_mut(ship).kind = EMPTY_PRIMITIVE;
            cx.element_mut(ship).flags |= CHANGING as u16;
        }
        for _ in 0..step.fragments {
            let Some(e) = cx.alloc_element() else {
                continue;
            };
            cx.put(e);
            cx.element_mut(e).player = NEUTRAL_PLAYER_NUM as i16;
            cx.element_mut(e).flags = (APPEARING | FINITE_LIFE | NONSOLID) as u16;
            cx.element_mut(e).set_life_span(9);
            cx.primitive_style_mut(e).kind = STAMP_PRIMITIVE;
            let array = cx.shared_frame_set(SharedFrames::Explosion);
            cx.set_frames(e, false, array);
            let frame = cx.shared_frame_selection(SharedFrames::Explosion);
            cx.set_frame(e, false, frame.clone());
            let (angle, dist) = explosion_position_random(cx.random());
            let location = cx.element(ship).current.location;
            cx.element_mut(e).current.location.x =
                location.x.wrapping_add(cosine(angle as i32, dist as i32));
            cx.element_mut(e).current.location.y =
                location.y.wrapping_add(sine(angle as i32, dist as i32));
            cx.element_mut(e).pre = Some(ElementHook::new(
                "battle::ship_native::animation_preprocess",
                animation_preprocess,
            ));
            let (angle, dist) = explosion_velocity_random(cx.random());
            cx.element_mut(e).velocity.set_components(
                i32::from(cosine(angle as i32, dist as i32)),
                i32::from(sine(angle as i32, dist as i32)),
            );
        }
    }

    pub fn stop_all_battle_music(kernel: &mut uqm_engine::Kernel) {
        stop_ditty(kernel);
        crate::ui::settings::stop_battle_music();
    }

    pub fn find_alive_ship(cx: &Cx<'_>, dead: ElementId) -> Option<uqm_engine::battle::ShipId> {
        let mut next = cx.elements().head();
        while let Some(e) = next {
            let state = cx.element(e);
            if state.flags & PLAYER_SHIP as u16 != 0
                && e != dead
                && u32::from(state.mass) <= MAX_SHIP_MASS + 1
            {
                let alive = cx.owner(e);
                if cx.race_stats(alive).ship_info.crew_level == 0
                    && u32::from(state.mass) != MAX_SHIP_MASS + 1
                {
                    return None;
                }
                return Some(alive);
            }
            next = cx.elements().succ(e);
        }
        None
    }

    pub fn set_winner_ship(cx: &mut Cx<'_>, winner: Option<uqm_engine::battle::ShipId>) {
        let Some(winner) = winner else {
            return;
        };
        cx.ship_state_mut(winner).status |= PLAY_VICTORY_DITTY as u16;
        if cx.winner().is_none() {
            cx.set_winner_slot(Some(winner));
        }
    }

    pub fn start_ship_explosion(cx: &mut Cx<'_>, ship: ElementId, play_sound: bool) {
        let owner = cx.owner(ship);
        cx.element_mut(ship).velocity = Default::default();
        cx.delta_energy(ship, -(cx.race_stats(owner).ship_info.energy_level as i16));
        cx.element_mut(ship).life = (NUM_EXPLOSION_FRAMES * 3) as u16;
        cx.element_mut(ship).flags &= !(DISAPPEARING as u16);
        cx.element_mut(ship).flags |= (FINITE_LIFE | NONSOLID) as u16;
        cx.element_mut(ship).pre = Some(ElementHook::new(
            "battle::tactrans_native::explosion_preprocess",
            explosion_preprocess,
        ));
        cx.element_mut(ship).post = Some(ElementHook::new(
            "battle::status_native::PostProcessStatus",
            post_process_status,
        ));
        cx.element_mut(ship).death = Some(ElementHook::new(
            "battle::tactrans_native::cleanup_dead_ship",
            cleanup_dead_ship,
        ));
        cx.set_target(ship, None);
        if play_sound {
            cx.play_battle_sound(
                uqm_engine::battle::views::BattleSoundBank::Game,
                1,
                ship,
                GAME_SOUND_PRIORITY + 1,
            );
        }
    }

    pub fn ship_death(cx: &mut Cx<'_>, ship: ElementId) {
        let owner = cx.owner(ship);
        cx.stop_battle_music();
        cx.ship_state_mut(owner).status &= !(PLAY_VICTORY_DITTY as u16);
        cx.start_ship_explosion(ship, true);
        cx.select_winner(ship);
        cx.record_ship_death(ship);
    }

    pub fn cycle_ion_trail(cx: &mut Cx<'_>, e: ElementId) {
        assert_eq!(cx.element(e).flags & PLAYER_SHIP as u16, 0);
        cx.element_mut(e).color_cycle = cx.element(e).color_cycle.wrapping_add(1);
        if cx.element(e).color_cycle as usize != ION_COLORS.len() {
            let life = cx.element(e).thrust_wait() as u16;
            cx.element_mut(e).set_life_span(life);
            let (r, g, b) = ION_COLORS[cx.element(e).color_cycle as usize];
            cx.primitive_style_mut(e).color = rgb15(r, g, b);
            cx.element_mut(e).flags &= !(DISAPPEARING as u16);
            cx.element_mut(e).flags |= CHANGING as u16;
        }
    }

    fn restore_transition_ship(cx: &mut Cx<'_>, e: ElementId) {
        let frame = cx.equivalent_frame(
            cx.element_frame_set_first(e, false),
            cx.element(e).current.image.frame.view(),
        );
        cx.set_frame(e, false, frame.clone());
        cx.set_frame(e, true, frame);
        cx.primitive_style_mut(e).kind = STAMP_PRIMITIVE;
        cx.init_intersect(e);
        let frame = cx.equivalent_frame(
            cx.element_frame_set_first(e, true),
            cx.element(e).next.image.frame.view(),
        );
        cx.set_intersect_frame(e, frame);
        cx.element_mut(e).velocity.zero();
        cx.element_mut(e).flags &= !((NONSOLID | FINITE_LIFE) as u16);
        cx.element_mut(e).flags |= CHANGING as u16;
        cx.element_mut(e).pre = Some(ElementHook::new(
            "battle::ship_native::ship_preprocess",
            ship_preprocess,
        ));
        cx.element_mut(e).post = Some(ElementHook::new(
            "battle::ship_native::ship_postprocess",
            ship_postprocess,
        ));
    }

    pub fn ship_transition(cx: &mut Cx<'_>, e: ElementId) {
        if cx.element(e).flags & PLAYER_SHIP as u16 != 0 {
            if cx.element(e).flags & APPEARING as u16 != 0 {
                cx.element_mut(e).set_life_span(HYPERJUMP_LIFE as u16);
                cx.element_mut(e).pre = Some(ElementHook::new(
                    "battle::tactrans_native::ship_transition",
                    ship_transition,
                ));
                cx.element_mut(e).post = None;
                cx.primitive_style_mut(e).kind = EMPTY_PRIMITIVE;
                cx.element_mut(e).flags |= (NONSOLID | FINITE_LIFE | CHANGING) as u16;
            } else if cx.element(e).life_span() < HYPERJUMP_LIFE as u16 {
                if cx.element(e).life_span() == NORMAL_LIFE as u16
                    && cx.element(e).hit_points() != 0
                {
                    restore_transition_ship(cx, e);
                }
                return;
            }
        }
        let owner = cx.owner(e);
        let original = cx.ship_element(owner);
        if cx.element(original).flags & NONSOLID as u16 == 0 {
            cx.element_mut(e).pre = None;
        } else if let Some(image) = cx.alloc_element() {
            cx.put(image);
            let angle = facing_to_angle(cx.ship(owner).state.facing as i32);
            cx.element_mut(image).player = NEUTRAL_PLAYER_NUM as i16;
            cx.element_mut(image).flags = (APPEARING | FINITE_LIFE | NONSOLID) as u16;
            cx.element_mut(image).set_thrust_wait(1);
            cx.element_mut(image).set_life_span(1);
            cx.primitive_style_mut(image).kind = STAMPFILL_PRIMITIVE;
            cx.primitive_style_mut(image).color = rgb15(31, 21, 0);
            cx.element_mut(image).color_cycle = 0;
            let current_image = cx.element(e).current.image;
            cx.copy_image_to_current(image, current_image);
            cx.element_mut(image).current.location = cx.element(e).current.location;
            let x = cosine(angle, 40 << ONE_SHIFT) as i32;
            let y = sine(angle, 40 << ONE_SHIFT) as i32;
            if cx.element(e).flags & PLAYER_SHIP as u16 == 0 {
                cx.element_mut(image).current.location.x =
                    (cx.element(image).current.location.x as i32 + x) as i16;
                cx.element_mut(image).current.location.y =
                    (cx.element(image).current.location.y as i32 + y) as i16;
                cx.element_mut(e).pre = None;
            } else if cx.element(e).hit_points() != 0 {
                let life = cx.element(e).life_span() as i32 - 1;
                let (w, h) = cx.screen_dimensions();
                cx.element_mut(image).current.location.x =
                    (cx.element(image).current.location.x as i32 - x * life) as i16;
                cx.element_mut(image).current.location.y =
                    (cx.element(image).current.location.y as i32 - y * life) as i16;
                cx.element_mut(image).current.location.x = wrap_coord(
                    cx.element(image).current.location.x,
                    (w - 64) << (ONE_SHIFT + MAX_REDUCTION),
                );
                cx.element_mut(image).current.location.y = wrap_coord(
                    cx.element(image).current.location.y,
                    h << (ONE_SHIFT + MAX_REDUCTION),
                );
            }
            cx.element_mut(image).pre = Some(ElementHook::new(
                "battle::tactrans_native::ship_transition",
                ship_transition,
            ));
            cx.element_mut(image).death = Some(ElementHook::new(
                "battle::tactrans_native::cycle_ion_trail",
                cycle_ion_trail,
            ));
            cx.set_parent(image, Some(owner));
        }
    }

    pub fn flee_preprocess(cx: &mut Cx<'_>, e: ElementId) {
        let wait = cx.element(e).turn_wait().wrapping_sub(1);
        cx.element_mut(e).set_turn_wait(wait);
        if wait == 0 {
            let (index, thrust, wait) =
                flee_cycle(cx.element(e).color_cycle, cx.element(e).thrust_wait());
            cx.element_mut(e).color_cycle = index;
            let (r, g, b) = FLEE_COLORS[index as usize];
            cx.primitive_style_mut(e).color = rgb15(r, g, b);
            cx.element_mut(e).set_thrust_wait(thrust);
            cx.element_mut(e).set_turn_wait(wait);
            if wait == 0 {
                cx.element_mut(e).death = Some(ElementHook::new(
                    "battle::tactrans_native::cleanup_dead_ship",
                    cleanup_dead_ship,
                ));
                cx.element_mut(e).set_hit_points(0);
                cx.element_mut(e).set_life_span((HYPERJUMP_LIFE + 1) as u16);
                cx.element_mut(e).pre = Some(ElementHook::new(
                    "battle::tactrans_native::ship_transition",
                    ship_transition,
                ));
                cx.element_mut(e).post = None;
                cx.primitive_style_mut(e).kind = EMPTY_PRIMITIVE;
                cx.element_mut(e).flags |= (NONSOLID | FINITE_LIFE | CHANGING) as u16;
            }
        }
        let ship = cx.owner(e);
        cx.ship_state_mut(ship).status &= !((LEFT | RIGHT | THRUST | WEAPON | SPECIAL) as u16);
        cx.preprocess_status(e);
    }
}

pub use engine::*;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explosion_random_words_keep_byte_selection_and_threshold() {
        for low in 0u32..=65535 {
            let random = 0xabfe0000 | low;
            let position = explosion_position_random(random);
            let expected_distance = ((low & 0xff) % 8) * 4 + if (low >> 8) < 85 { 32 } else { 0 };
            assert_eq!(position, (254, expected_distance as u16));
            assert_eq!(
                explosion_velocity_random(random),
                ((low & 255) as u16, (((low >> 8) % 5) * 128) as u16)
            );
        }
        assert_eq!(explosion_position_random(0xff3f5407), (63, 60));
        assert_eq!(explosion_position_random(0xff3f5507), (63, 28));
    }

    #[test]
    fn warp_coordinates_adjust_once_after_coord_truncation() {
        for value in i16::MIN..=i16::MAX {
            let promoted = value as i32;
            let expected = if promoted < 0 {
                promoted + 8192
            } else if promoted >= 8192 {
                promoted - 8192
            } else {
                promoted
            };
            assert_eq!(wrap_coord(value, 8192), expected as u16 as i16);
        }
        assert_eq!(wrap_coord(20000, 8192), 11808);
        assert_eq!(wrap_coord(-8192, 8192), 0);
    }

    #[test]
    fn byte_counters_wrap_before_flee_wait_rounding() {
        assert_eq!(flee_cycle(19, 0), (0, 255, 128));
        assert_eq!(flee_cycle(9, 0), (10, 0, 0));
        assert_eq!(flee_cycle(0, 4), (1, 4, 2));
        assert_eq!(cleanup_lifetime(u16::MAX, true, false), 0);
        assert_eq!(cleanup_lifetime(u16::MAX, false, true), 1);
        assert_eq!(ION_COLORS.len(), 12);
        assert_eq!(FLEE_COLORS[10], (31, 25, 25));
        assert_eq!(FLEE_COLORS[14], (31, 4, 4));
    }

    #[test]
    fn ditty_frames_and_winner_order_match_c() {
        let min = minimum_ditty_frames(840);
        assert_eq!(min, 72);
        assert_eq!(cleanup_lifetime(min, false, false), 2);
        assert_eq!(cleanup_lifetime(min, true, false), 73);
        assert_eq!(cleanup_lifetime(min, false, true), 74);
    }
    #[test]
    fn explosion_schedule_includes_switch_fallthrough() {
        let expected = [
            1, 1, 1, 2, 2, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 1, 1, 1, 1, 1, 1,
        ];
        for (tick, fragments) in expected.into_iter().enumerate() {
            let step = explosion_step(tick as u8);
            assert_eq!(step.fragments, fragments);
            assert_eq!(step.hide_primitive, tick == 15);
            assert_eq!(step.clear_preprocess, tick == 25);
        }
    }
    #[test]
    fn fleeing_finishes_at_brightest_color_after_four_complete_cycles() {
        let (mut index, mut thrust) = (0, 4);
        for step in 1..=90 {
            let (i, t, w) = flee_cycle(index, thrust);
            index = i;
            thrust = t;
            assert_eq!(w == 0, step == 90);
        }
        assert_eq!((index, thrust), (10, 0));
    }
}
