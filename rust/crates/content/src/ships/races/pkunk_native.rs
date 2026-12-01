//! Pkunk callbacks and descriptor translated from `sc2/src/uqm/ships/pkunk/pkunk.c`.
//!
//! The C file leans on function-like macros from `element.h`, `units.h`,
//! `gfxlib.h`, `prim.h`, `collide.h` and `velocity.h`. They are expanded here
//! with the same integer promotions, truncations and (importantly) the same
//! number of evaluations of their arguments, because `TFB_Random` is one of
//! those arguments.

pub mod engine {
    use crate::ships::native::{angle_to_facing, cosine, facing_to_angle, normalize_facing, sine};
    use uqm_engine::battle::ElementHook;
    use uqm_engine::battle::ai_constants::{
        FIRES_FORE, FIRES_LEFT, FIRES_RIGHT, IGNORE_SIMILAR, LEFT, MAX_SHIP_MASS, RIGHT, SPECIAL,
        THRUST, WEAPON,
    };
    use uqm_engine::battle::flags::{
        APPEARING, CHANGING, DISAPPEARING, FINITE_LIFE, NEUTRAL_PLAYER_NUM, NONSOLID, NORMAL_LIFE,
        PLAYER_SHIP, STAMPFILL_PRIMITIVE,
    };
    use uqm_engine::battle::record::CharacteristicRecord;
    use uqm_engine::battle::{
        Concerns, Cx, ElementId, IntelligenceHook, RaceState, Selection, ShipHook, ShipId,
        UninitHook, WeaponHook, WeaponOrigin, WeaponSpawn,
    };
    use uqm_engine::battle::{EMPTY_PRIMITIVE, STAMP_PRIMITIVE};
    use uqm_engine::graphics::geometry::Color;
    use uqm_engine::graphics::geometry::Point;
    use uqm_engine::math::battle_types::{FULL_CIRCLE, OCTANT, ONE_SHIFT, QUADRANT};
    use uqm_engine::math::velocity::{VELOCITY_SHIFT, VelocityDesc};
    use uqm_engine::world::fleet::SPHERE_RADIUS_INCREMENT;
    // Core characteristics
    const MAX_CREW: u16 = 8;
    const MAX_ENERGY: u8 = 12;
    const ENERGY_REGENERATION: u8 = 0;
    const ENERGY_WAIT: u8 = 0;
    const MAX_THRUST: u16 = 64;
    const THRUST_INCREMENT: u16 = 16;
    const THRUST_WAIT: u8 = 0;
    const TURN_WAIT: u8 = 0;
    const SHIP_MASS: u8 = 1;

    // Triple Miniguns
    const WEAPON_ENERGY_COST: u8 = 1;
    const WEAPON_WAIT: u8 = 0;
    const PKUNK_OFFSET: i16 = 15;
    const MISSILE_OFFSET: i16 = 1;
    const MISSILE_SPEED: i16 = 24 << ONE_SHIFT;
    const MISSILE_LIFE: u16 = 5;
    const MISSILE_HITS: i16 = 1;
    const MISSILE_DAMAGE: i16 = 1;

    // Taunt
    const SPECIAL_ENERGY_COST: u8 = 2;
    const SPECIAL_WAIT: u8 = 16;

    // Respawn
    const PHOENIX_LIFE: u16 = 12;
    const TRANSITION_LIFE: u16 = 1;
    const TRANSITION_SPEED: i32 = 20 << ONE_SHIFT;
    const START_PHOENIX_COLOR: Color = rgb15(0x1F, 0x15, 0x00);

    // `intel.h`: DISPLAY_TO_WORLD (50), and the control rating this ship tests.
    const CLOSE_RANGE_WEAPON: i32 = 50 << ONE_SHIFT;
    const STANDARD_RATING: u8 = 1 << 4;
    // `races.h`
    const PLAY_VICTORY_DITTY: u16 = 1 << 9;
    // `units.h`
    const STATUS_WIDTH: i32 = 64;
    const MAX_REDUCTION: u32 = 3;

    /// `CC5TO8`, promoted to `int` and truncated to `BYTE` on assignment.
    const fn cc5to8(c: u32) -> u8 {
        ((c << 3) | (c >> 2)) as u8
    }

    /// `MAKE_RGB15` / `MAKE_RGB15_INIT`. `BUILD_COLOR (col, c256)` is `col`:
    /// the palette index is ignored, so the table below drops it.
    const fn rgb15(r: u32, g: u32, b: u32) -> Color {
        Color {
            r: cc5to8(r),
            g: cc5to8(g),
            b: cc5to8(b),
            a: 0xff,
        }
    }

    const PHOENIX_TRAIL_COLORS: [Color; 12] = [
        rgb15(0x1F, 0x15, 0x00),
        rgb15(0x1F, 0x11, 0x00),
        rgb15(0x1F, 0x0E, 0x00),
        rgb15(0x1F, 0x0A, 0x00),
        rgb15(0x1F, 0x07, 0x00),
        rgb15(0x1F, 0x03, 0x00),
        rgb15(0x1F, 0x00, 0x00),
        rgb15(0x1B, 0x00, 0x00),
        rgb15(0x17, 0x00, 0x00),
        rgb15(0x13, 0x00, 0x00),
        rgb15(0x0F, 0x00, 0x00),
        rgb15(0x0B, 0x00, 0x00),
    ];

    fn descriptor(world: &mut uqm_engine::battle::World) -> uqm_engine::battle::RaceDesc {
        let d = uqm_engine::battle::template::RaceTemplate {
            info: uqm_engine::battle::record::ShipInfoRecord {
                ship_flags: (FIRES_FORE | FIRES_LEFT | FIRES_RIGHT) as u16,
                ship_cost: 20,
                crew_level: MAX_CREW,
                max_crew: MAX_CREW,
                energy_level: MAX_ENERGY,
                max_energy: MAX_ENERGY,
                ..Default::default()
            },
            resources: uqm_engine::battle::template::RaceResources {
                strings: Some(c"ship.pkunk.text"),
                icons: Some(c"ship.pkunk.icons"),
                melee_icon: Some(c"ship.pkunk.meleeicons"),
                ship: [
                    Some(c"ship.pkunk.graphics.fury.large"),
                    Some(c"ship.pkunk.graphics.fury.medium"),
                    Some(c"ship.pkunk.graphics.fury.small"),
                ],
                weapon: [
                    Some(c"ship.pkunk.graphics.bug.large"),
                    Some(c"ship.pkunk.graphics.bug.medium"),
                    Some(c"ship.pkunk.graphics.bug.small"),
                ],
                captain: Some(c"ship.pkunk.graphics.captain"),
                victory: Some(c"ship.pkunk.ditty"),
                sounds: Some(c"ship.pkunk.sounds"),
                ..Default::default()
            },
            fleet_strength: (666 / SPHERE_RADIUS_INCREMENT * 2) as u16,
            fleet_location: Point { x: 502, y: 401 },
            characteristics: CharacteristicRecord {
                max_thrust: MAX_THRUST,
                thrust_increment: THRUST_INCREMENT,
                energy_regeneration: ENERGY_REGENERATION,
                weapon_energy_cost: WEAPON_ENERGY_COST,
                special_energy_cost: SPECIAL_ENERGY_COST,
                energy_wait: ENERGY_WAIT,
                turn_wait: TURN_WAIT,
                thrust_wait: THRUST_WAIT,
                weapon_wait: WEAPON_WAIT,
                special_wait: 0,
                ship_mass: SHIP_MASS,
            },
            intelligence: uqm_engine::battle::views::Intelligence {
                weapon_range: (CLOSE_RANGE_WEAPON + 1) as u16,
                ..Default::default()
            },
            state: RaceState::Pkunk {
                phoenix: None,
                saved_pre: None,
                saved_post: None,
                saved_death: None,
            },
        };
        world.last_pkunk_sound = 0;
        d.descriptor(&PKUNK)
    }

    pub static PKUNK: uqm_engine::battle::Race = uqm_engine::battle::Race {
        descriptor,
        preprocess: Some(ShipHook::new(
            "ships::races::pkunk_native::pkunk_preprocess",
            pkunk_preprocess,
        )),
        postprocess: Some(ShipHook::new(
            "ships::races::pkunk_native::pkunk_postprocess",
            pkunk_postprocess,
        )),
        init_weapon: Some(WeaponHook::new(
            "ships::races::pkunk_native::initialize_bug_missile",
            initialize_bug_missile,
        )),
        intelligence: Some(IntelligenceHook::new(
            "ships::races::pkunk_native::pkunk_intelligence",
            pkunk_intelligence,
        )),
        uninit: Some(UninitHook::new(
            "ships::races::pkunk_native::uninit_pkunk",
            uninit_pkunk,
        )),
    };

    fn display_align(random: u32, log_extent: i32) -> i32 {
        let reduced = i32::from(random as u16) % log_extent;
        i32::from(reduced as i16) & !((1 << ONE_SHIFT) - 1)
    }

    fn wrap_val(v: i32, w: i32) -> u16 {
        (if v < 0 {
            v + w
        } else if v >= w {
            v - w
        } else {
            v
        }) as u16
    }

    fn random_space_coord(cx: &mut Cx<'_>, extent: i32) -> i16 {
        let mut draw = || display_align(cx.random(), extent);
        let wrapped = if draw() < 0 {
            draw() + extent
        } else if draw() >= extent {
            draw() - extent
        } else {
            draw()
        };
        wrapped as u16 as i16
    }

    fn logical_dimensions(cx: &Cx<'_>) -> (i32, i32) {
        let (width, height) = cx.screen_dimensions();
        (
            ((width - STATUS_WIDTH) << ONE_SHIFT) << MAX_REDUCTION,
            (height << ONE_SHIFT) << MAX_REDUCTION,
        )
    }

    pub fn animate(cx: &mut Cx<'_>, e: ElementId) {
        if cx.element(e).turn > 0 {
            cx.element_mut(e).turn -= 1;
        } else {
            let frame = cx.advance_frame(cx.element(e).current.image.frame.view());
            cx.set_frame(e, true, frame);
            cx.element_mut(e).flags |= CHANGING as u16;
            cx.element_mut(e).turn = cx.element(e).thrust;
        }
    }

    pub fn initialize_bug_missile(
        cx: &mut Cx<'_>,
        ss: ShipId,
        origin: WeaponOrigin,
    ) -> WeaponSpawn {
        let mut block = uqm_engine::battle::views::Missile {
            cx: origin.next.location.x,
            cy: origin.next.location.y,
            frames: cx.ship_frame_set(ss, 1),
            face: 0,
            index: 0,
            sender: origin.player,
            flags: IGNORE_SIMILAR as u16,
            pixoffs: PKUNK_OFFSET,
            speed: MISSILE_SPEED,
            hit_points: MISSILE_HITS,
            damage: MISSILE_DAMAGE,
            life: MISSILE_LIFE,
            preprocess: None,
            blast_offs: MISSILE_OFFSET,
        };
        let mut missiles = Vec::with_capacity(3);
        for i in 0..3 {
            let mut face =
                i32::from(cx.ship_state(ss).facing) + angle_to_facing(QUADRANT as i32) * i;
            if i == 2 {
                face += angle_to_facing(QUADRANT as i32);
            }
            block.face = normalize_facing(face);
            let missile = cx.missile(&mut block);
            missiles.push(missile);
            if let Some(missile) = missile {
                let (dx, dy) = origin.velocity.get_current_components();
                let (dx, dy) = (dx as i16, dy as i16);
                cx.element_mut(missile)
                    .velocity
                    .delta_components(i32::from(dx), i32::from(dy));
                cx.element_mut(missile).current.location.x =
                    (i32::from(cx.element(missile).current.location.x)
                        - (i32::from(dx) >> VELOCITY_SHIFT)) as i16;
                cx.element_mut(missile).current.location.y =
                    (i32::from(cx.element(missile).current.location.y)
                        - (i32::from(dy) >> VELOCITY_SHIFT)) as i16;
                cx.element_mut(missile).pre = Some(ElementHook::new(
                    "ships::races::pkunk_native::animate",
                    animate,
                ));
            }
        }
        missiles
    }

    pub fn pkunk_intelligence(cx: &mut Cx<'_>, ss: ShipId, concerns: &mut Concerns) {
        let RaceState::Pkunk {
            phoenix,
            saved_pre,
            saved_post,
            saved_death,
        } = cx.race_stats(ss).state
        else {
            panic!("Pkunk state missing");
        };
        if let Some(phoenix) = phoenix.filter(|_| cx.ship_state(ss).control & STANDARD_RATING != 0)
        {
            cx.unlink_element(phoenix);
            cx.dispose(phoenix);
            cx.race_stats_mut(ss).state = RaceState::Pkunk {
                phoenix: None,
                saved_pre,
                saved_post,
                saved_death,
            };
        }
        let info = cx.race_stats(ss).ship_info;
        if info.energy_level < info.max_energy
            && (cx.ship_state(ss).special_counter == 0 || (cx.random() as u8) < 20)
        {
            cx.ship_state_mut(ss).input |= SPECIAL as u8;
        } else {
            cx.ship_state_mut(ss).input &= !(SPECIAL as u8);
        }
        cx.ship_intelligence(ss, concerns);
    }

    pub fn new_pkunk(cx: &mut Cx<'_>, e: ElementId) {
        let ss = cx.owner(e);
        let RaceState::Pkunk {
            saved_pre,
            saved_post,
            saved_death,
            ..
        } = cx.race_stats(ss).state
        else {
            panic!("Pkunk state missing");
        };
        {
            let state = cx.element_mut(e);
            state.flags = (APPEARING | PLAYER_SHIP | IGNORE_SIMILAR) as u16;
            state.mass = SHIP_MASS;
            state.pre = saved_pre;
            state.post = saved_post;
            state.death = saved_death;
        }
        cx.set_preprocess(ss, Selection::Default);
        {
            let desc = cx.race_stats_mut(ss);
            desc.ship_info.crew_level = MAX_CREW;
            desc.ship_info.energy_level = MAX_ENERGY;
            desc.characteristics.max_thrust = MAX_THRUST;
            desc.characteristics.thrust_increment = THRUST_INCREMENT;
            desc.characteristics.turn_wait = TURN_WAIT;
            desc.characteristics.thrust_wait = THRUST_WAIT;
            desc.characteristics.special_wait = 0;
        }
        {
            let state = cx.ship_state_mut(ss);
            state.input = 0;
            state.status &= PLAY_VICTORY_DITTY;
            state.old_status = 0;
            state.energy_counter = 0;
            state.weapon_counter = 0;
            state.special_counter = 0;
        }
        {
            let state = cx.element_mut(e);
            state.hits = 0;
            state.turn = 0;
            state.thrust = 0;
            state.life = NORMAL_LIFE as u16;
        }
        cx.ship_state_mut(ss).facing = normalize_facing(cx.random() as i32);
        cx.set_frames(e, false, cx.ship_frame_set(ss, 0));
        let frame = cx.absolute_frame(cx.ship_frame(ss, 0), cx.ship_state(ss).facing);
        cx.set_frame(e, false, frame.clone());
        cx.primitive_style_mut(e).kind = STAMP_PRIMITIVE;
        let (width, height) = logical_dimensions(cx);
        loop {
            cx.element_mut(e).current.location.x = random_space_coord(cx, width);
            cx.element_mut(e).current.location.y = random_space_coord(cx, height);
            if !cx.gravity(e) && !cx.matter_conflict(e) {
                break;
            }
        }
        // ship_preprocess uses this self-target to skip the ordinary entry transition.
        cx.set_target(e, Some(cx.ship_element(ss)));
    }

    pub fn pkunk_reincarnation_death(cx: &mut Cx<'_>, ship: ElementId) {
        cx.stop_battle_music();
        cx.start_ship_explosion(ship, true);
        cx.element_mut(ship).death = Some(ElementHook::new(
            "ships::races::pkunk_native::new_pkunk",
            new_pkunk,
        ));
    }

    pub fn intercept_pkunk_death(cx: &mut Cx<'_>, e: ElementId) {
        let ss = cx.owner(e);
        if cx.race_stats(ss).ship_info.crew_level != 0 {
            cx.element_mut(e).flags &= !(DISAPPEARING as u16);
            cx.element_mut(e).life = 1;
            return;
        }
        let ship = cx.ship_element(ss);
        if i32::from(cx.element(ship).mass) < MAX_SHIP_MASS as i32 * 10 {
            cx.element_mut(ship).mass = (MAX_SHIP_MASS + 1) as u8;
            let RaceState::Pkunk { phoenix, .. } = cx.race_stats(ss).state else {
                panic!("Pkunk state missing");
            };
            let state = cx.element(ship);
            cx.race_stats_mut(ss).state = RaceState::Pkunk {
                phoenix,
                saved_pre: state.pre,
                saved_post: state.post,
                saved_death: state.death,
            };
            cx.element_mut(ship).death = Some(ElementHook::new(
                "ships::races::pkunk_native::pkunk_reincarnation_death",
                pkunk_reincarnation_death,
            ));
        }
    }

    pub fn spawn_phoenix_trail(cx: &mut Cx<'_>, e: ElementId) {
        cx.element_mut(e).color_cycle = cx.element(e).color_cycle.wrapping_add(1);
        let index = usize::from(cx.element(e).color_cycle);
        if index != PHOENIX_TRAIL_COLORS.len() {
            cx.element_mut(e).life = TRANSITION_LIFE;
            cx.primitive_style_mut(e).color = PHOENIX_TRAIL_COLORS[index];
            cx.element_mut(e).flags &= !(DISAPPEARING as u16);
            cx.element_mut(e).flags |= CHANGING as u16;
        }
    }

    pub fn phoenix_transition(cx: &mut Cx<'_>, e: ElementId) {
        let ss = cx.owner(e);
        let ship = cx.ship_element(ss);
        if cx.element(ship).flags & NONSOLID as u16 == 0 {
            cx.element_mut(e).pre = None;
        } else if let Some(image) = cx.alloc_element() {
            cx.put(image);
            cx.element_mut(image).player = NEUTRAL_PLAYER_NUM as i16;
            cx.element_mut(image).flags = (APPEARING | FINITE_LIFE | NONSOLID) as u16;
            cx.element_mut(image).life = TRANSITION_LIFE;
            cx.primitive_style_mut(image).kind = STAMPFILL_PRIMITIVE;
            cx.primitive_style_mut(image).color = START_PHOENIX_COLOR;
            cx.element_mut(image).color_cycle = 0;
            cx.copy_image_to_current(image, cx.element(e).current.image);
            cx.element_mut(image).current.location = cx.element(e).current.location;
            let angle;
            if cx.element(e).flags & PLAYER_SHIP as u16 == 0 {
                angle = u16::from(cx.element(e).mass);
                cx.element_mut(image).current.location.x =
                    (i32::from(cx.element(image).current.location.x)
                        + i32::from(cosine(i32::from(angle), TRANSITION_SPEED)))
                        as i16;
                cx.element_mut(image).current.location.y =
                    (i32::from(cx.element(image).current.location.y)
                        + i32::from(sine(i32::from(angle), TRANSITION_SPEED)))
                        as i16;
                cx.element_mut(e).pre = None;
            } else {
                angle = facing_to_angle(i32::from(cx.ship_state(ss).facing)) as u16;
                let trail = i32::from(cx.element(e).life) - 1;
                cx.element_mut(image).current.location.x =
                    (i32::from(cx.element(image).current.location.x)
                        - i32::from(cosine(i32::from(angle), TRANSITION_SPEED)) * trail)
                        as i16;
                cx.element_mut(image).current.location.y =
                    (i32::from(cx.element(image).current.location.y)
                        - i32::from(sine(i32::from(angle), TRANSITION_SPEED)) * trail)
                        as i16;
                let (width, height) = logical_dimensions(cx);
                cx.element_mut(image).current.location.x =
                    wrap_val(i32::from(cx.element(image).current.location.x), width) as i16;
                cx.element_mut(image).current.location.y =
                    wrap_val(i32::from(cx.element(image).current.location.y), height) as i16;
            }
            cx.element_mut(image).mass = angle as u8;
            cx.element_mut(image).pre = Some(ElementHook::new(
                "ships::races::pkunk_native::phoenix_transition",
                phoenix_transition,
            ));
            cx.element_mut(image).death = Some(ElementHook::new(
                "ships::races::pkunk_native::spawn_phoenix_trail",
                spawn_phoenix_trail,
            ));
            cx.set_parent(image, Some(ss));
        }
    }

    pub fn pkunk_preprocess(cx: &mut Cx<'_>, ss: ShipId) {
        let e = cx.ship_element(ss);
        if cx.element(e).flags & APPEARING as u16 != 0 {
            let phoenix = if cx.random() & 1 != 0 {
                cx.alloc_element()
            } else {
                None
            };
            if let Some(phoenix) = phoenix {
                cx.element_mut(phoenix).player = cx.element(e).player;
                cx.element_mut(phoenix).flags = (FINITE_LIFE | NONSOLID | IGNORE_SIMILAR) as u16;
                cx.element_mut(phoenix).life = 1;
                cx.element_mut(phoenix).death = Some(ElementHook::new(
                    "ships::races::pkunk_native::intercept_pkunk_death",
                    intercept_pkunk_death,
                ));
                cx.set_parent(phoenix, Some(ss));
                cx.insert_before(phoenix, cx.elements().head());
            }
            let RaceState::Pkunk {
                saved_pre,
                saved_post,
                saved_death,
                ..
            } = cx.race_stats(ss).state
            else {
                panic!("Pkunk state missing");
            };
            cx.race_stats_mut(ss).state = RaceState::Pkunk {
                phoenix,
                saved_pre,
                saved_post,
                saved_death,
            };
            if cx.target(e).is_none() {
                cx.set_preprocess(ss, Selection::Disabled);
            } else {
                cx.process_ship_sound(ss, 1, e);
                cx.element_mut(e).life = PHOENIX_LIFE;
                cx.primitive_style_mut(e).kind = EMPTY_PRIMITIVE;
                cx.element_mut(e).flags |= (NONSOLID | FINITE_LIFE | CHANGING) as u16;
                let facing = cx.ship_state(ss).facing;
                let mut angle = OCTANT;
                while angle < FULL_CIRCLE {
                    cx.ship_state_mut(ss).facing =
                        normalize_facing(i32::from(facing) + angle_to_facing(i32::from(angle)));
                    phoenix_transition(cx, e);
                    angle += QUADRANT;
                }
                cx.ship_state_mut(ss).facing = facing;
            }
        }
        if !matches!(cx.callbacks(ss).pre, Selection::Disabled) {
            cx.ship_state_mut(ss).status &= !((LEFT | RIGHT | THRUST | WEAPON | SPECIAL) as u16);
            if cx.element(e).life == NORMAL_LIFE as u16 {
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
                cx.element_mut(e).velocity = VelocityDesc::default();
                cx.element_mut(e).flags &= !((NONSOLID | FINITE_LIFE) as u16);
                cx.element_mut(e).flags |= CHANGING as u16;
                cx.set_preprocess(ss, Selection::Disabled);
            }
        }
    }

    /// Names the energy burst in the parity trace; observed inline, never called.

    pub fn pkunk_postprocess(cx: &mut Cx<'_>, ss: ShipId) {
        let e = cx.ship_element(ss);
        if cx.race_stats(ss).characteristics.special_wait != 0 {
            cx.race_stats_mut(ss).characteristics.special_wait -= 1;
        } else if cx.ship_state(ss).status & SPECIAL as u16 != 0
            && cx.race_stats(ss).ship_info.energy_level < cx.race_stats(ss).ship_info.max_energy
        {
            cx.observe_special(ss, "ships::races::pkunk_native::special");
            let mut sound;
            loop {
                let count = i32::from(cx.ship_sound_count(ss));
                sound = (2 + i32::from(cx.random() as u16) % (count - 2)) as u16;
                if sound != cx.last_pkunk_sound() {
                    break;
                }
            }
            cx.process_ship_sound(ss, sound, e);
            cx.set_last_pkunk_sound(sound);
            cx.delta_energy(e, SPECIAL_ENERGY_COST as i16);
            cx.race_stats_mut(ss).characteristics.special_wait = SPECIAL_WAIT;
        }
    }

    pub fn uninit_pkunk(
        _world: &mut uqm_engine::battle::World,
        stats: &mut uqm_engine::battle::views::RaceStats,
    ) {
        stats.state = RaceState::None;
    }
}
