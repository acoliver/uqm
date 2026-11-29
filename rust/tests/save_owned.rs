#![forbid(unsafe_code)]
use uqm_engine::{save, world::queues::FleetInfo, World};

#[test]
fn snapshot_derives_summary_from_owned_story_clock_and_escort_order() {
    let saved = uqm_save::decode_save(include_bytes!("fixtures/savegame/legacy-save.00")).unwrap();
    let mut world = World::new();
    world.story = Some(uqm_engine::world::story::StoryState::new());
    world.set_activity(3);
    world.set_story_state(uqm_engine::StoryKey::ARILOU_SPACE_SIDE, 2);
    world.clock.phase.month_index = 11;
    world.clock.phase.day_index = 5;
    world.clock.phase.year_index = 2155;
    for _ in 0..24 {
        let mut fleets = world.avail_races();
        let id = fleets.alloc().unwrap();
        *fleets.get_mut(id) = FleetInfo::default();
        fleets.put(id);
    }
    for race in [4, 3] {
        let mut ships = world.built_ships();
        let id = ships.alloc().unwrap();
        ships.get_mut(id).race_id = race;
        ships.put(id);
    }
    let captured = save::snapshot(
        &mut world,
        save::SessionView {
            solar: save::summary::SessionSummary::None,
            star: saved.star,
            position: save::location::SavedPosition::default(),
        },
        &[b'x'; 80],
    )
    .unwrap();
    assert_eq!(captured.summary.activity, save::summary::IN_QUASISPACE);
    assert_eq!(captured.summary.month_index, 11);
    assert_eq!(captured.summary.day_index, 5);
    assert_eq!(captured.summary.year_index, 2155);
    assert_eq!(captured.summary.num_ships, 2);
    assert_eq!(&captured.summary.ship_list[..2], &[4, 3]);
    assert_eq!(captured.summary.save_name.as_bytes(), &[b'x'; 63]);
    assert_eq!(captured.global.current_activity, 3);
}

#[test]
fn apply_returns_saved_activity_without_changing_live_activity_or_acquiring_an_owner() {
    let saved = uqm_save::decode_save(include_bytes!("fixtures/savegame/legacy-save.00")).unwrap();
    let mut world = World::new();
    world.set_activity(0x1000);
    for _ in 0..24 {
        let mut fleets = world.avail_races();
        let id = fleets.alloc().unwrap();
        *fleets.get_mut(id) = FleetInfo::default();
        fleets.put(id);
    }
    let activity = save::apply(saved.clone(), &mut world).unwrap();
    assert_eq!(activity, saved.global.current_activity);
    assert_eq!(world.activity(), 0x1000);
    assert_eq!(
        world.data.flagship.crew_enlisted,
        saved.summary.sis.crew_enlisted
    );
    assert_eq!(world.data.flagship.ship_name, saved.summary.sis.ship_name);
    assert_eq!(world.built_ships_ref().count(), saved.ship_queue.len());
    assert_eq!(world.clock.events_ref().count(), saved.events.len());
}

#[test]
fn legacy_apply_installs_original_image_order_without_publishing_the_world() {
    let saved = uqm_save::decode_save(include_bytes!("fixtures/savegame/legacy-save.00")).unwrap();
    let mut world = World::new();
    world.set_activity(0x1000);
    for _ in 0..24 {
        let mut fleets = world.avail_races();
        let id = fleets.alloc().unwrap();
        *fleets.get_mut(id) = FleetInfo::default();
        fleets.put(id);
    }
    let node = uqm_save::CannedNode {
        star: 1,
        planet: 0,
        moon: 0,
        node: 2,
        value: 3,
        x: 4,
        y: 5,
    };
    world.files.can_node(node);
    assert_eq!(world.files.canned_node(node.key()), Some(node));
    let images = [vec![1, 2, 3], vec![4, 5], vec![6, 7, 8, 9]];
    let expected = images.clone();
    let activity = save::apply_legacy(saved.clone(), &mut world, images, 543).unwrap();
    assert_eq!(activity, saved.global.current_activity);
    assert_eq!(world.activity(), 0x1000);
    assert_eq!(world.data.game.battle_group_ref, 543);
    for (index, image) in [0, 2, 1].into_iter().zip(expected) {
        assert_eq!(world.files.get_file(index).unwrap().contents(), image);
    }
    assert_eq!(world.files.canned_node(node.key()), None);
}

#[test]
fn snapshot_preserves_saved_location_and_normalizes_only_live_location() {
    let saved = uqm_save::decode_save(include_bytes!("fixtures/savegame/legacy-save.00")).unwrap();
    let mut sis = saved.summary.sis;
    sis.element_amounts = [1, 2, 3, 4, 5, 6, 7, 8];
    let summary = uqm_save::Summary {
        sis,
        activity: 0,
        flags: 0,
        month_index: 0,
        day_index: 0,
        year_index: 0,
        mcredit_lo: 0,
        mcredit_hi: 0,
        num_ships: 0,
        num_devices: 0,
        ship_list: [0; uqm_save::MAX_BUILT_SHIPS],
        device_list: [0; uqm_save::MAX_EXCLUSIVE_DEVICES],
        save_name: saved.summary.save_name,
    };
    let mut world = World::new();
    world.story = Some(uqm_engine::world::story::StoryState::new());
    world.data.flagship = (&summary.sis).into();
    world.data.game.ip_location.x = 91;
    world.data.game.ip_location.y = 92;
    world.data.game.in_orbit = 2;
    let view = save::SessionView {
        solar: save::summary::SessionSummary::None,
        star: saved.star,
        position: save::location::SavedPosition {
            in_orbit: None,
            ip_location: Some(uqm_engine::graphics::geometry::Point { x: 21, y: 31 }),
        },
    };
    let captured = save::snapshot(&mut world, view, summary.save_name.as_bytes()).unwrap();
    assert_eq!(
        captured.global.ip_location,
        uqm_save::Point { x: 21, y: 31 }
    );
    assert_eq!(captured.global.in_orbit, 2);
    assert_eq!(
        (world.data.game.ip_location.x, world.data.game.ip_location.y),
        (91, 92)
    );
    assert_eq!(world.data.game.in_orbit, 0);
    assert_eq!(captured.summary, summary);
}

#[test]
fn solar_scan_save_uses_unpublished_story_and_files_and_clears_the_flag_after_writing() {
    use uqm_engine::{
        save::location::{apply_solar_location, OrbitLocation, SolarLocation},
        world::planet_info::ScanRetrieveMask,
        StoryKey,
    };
    let mut world = World::new();
    world.story = Some(uqm_engine::world::story::StoryState::new());
    world.data.game.ip_planet = 2;
    world.data.game.ship_facing = 9;
    world.set_story_state(StoryKey::PLANETARY_CHANGE, 1);
    world.files.replace_contents(0, &[0; 4]).unwrap();
    let mut moon_counts = [0; 16];
    moon_counts[..3].copy_from_slice(&[1, 2, 0]);
    let position = apply_solar_location(
        &mut world,
        SolarLocation::Orbit(OrbitLocation {
            in_orbit: 3,
            star_index: 0,
            planet: 1,
            moon: 2,
            scan: ScanRetrieveMask::from_array(&[1, 2, 3]),
            planet_count: 3,
            moon_counts,
        }),
    )
    .unwrap();
    assert_eq!(position.in_orbit, Some(3));
    assert_eq!(position.ip_location, None);
    assert_eq!(world.data.game.in_orbit, 0);
    assert_eq!(world.data.game.ship_facing, 9);
    assert_eq!(world.story_state(StoryKey::PLANETARY_CHANGE), 0);
    let image = world.files.get_file(0).unwrap().contents();
    assert_eq!(image.len(), 4 + 6 * 12);
    assert_eq!(&image[..4], &4u32.to_le_bytes());
    assert_eq!(&image[52..64], &[1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0]);
}

#[test]
fn hyper_save_uses_unpublished_owners_and_leaves_absent_flagship_state_unchanged() {
    let mut game = uqm_engine::Game::new();
    game.world.data.game.ship_facing = 42;
    game.world.data.game.ip_location.x = 91;
    game.world.data.game.in_orbit = 3;
    assert_eq!(
        save::hyper_save::prepare_hyper_state(&mut game.world, &game.kernel),
        Ok(save::hyper_save::HyperFlagship::Absent)
    );
    assert_eq!(game.world.data.game.ship_facing, 42);
    assert_eq!(game.world.data.game.ip_location.x, 91);
    assert_eq!(game.world.data.game.in_orbit, 3);
}

mod late_restore_characterization {
    use super::*;
    use uqm_engine::{
        battle::link_queue::{LinkId, LinkQueue, QueueRecord},
        world::{queues::ShipFragment, story::get_state_32_raw},
        StoryKey,
    };

    fn rows<T: QueueRecord, const N: usize, R>(
        queue: LinkQueue<'_, T, N>,
        project: impl Fn(&T::Record) -> R,
    ) -> Vec<(LinkId<T>, R)> {
        let mut result = Vec::new();
        let mut next = queue.head();
        while let Some(id) = next {
            result.push((id, project(queue.record(id))));
            next = queue.succ(id);
        }
        result
    }

    fn ship_entry(ship: &ShipFragment) -> uqm_save::ShipFragmentEntry {
        uqm_save::ShipFragmentEntry {
            race_index: u16::from(ship.race_id),
            captains_name_index: ship.captains_name_index,
            race_id: ship.race_id,
            index: ship.index,
            crew_level: ship.crew_level,
            max_crew: ship.max_crew,
            energy_level: ship.energy_level,
            max_energy: ship.max_energy,
        }
    }

    #[test]
    fn late_statefile_rejection_keeps_files_and_sis_but_has_installed_earlier_owners() {
        let saved =
            uqm_save::decode_save(include_bytes!("fixtures/savegame/legacy-save.00")).unwrap();
        let first = StoryKey::SHOFIXTI_GRPOFFS0.start();
        let offsets: Vec<_> = (0..14)
            .map(|slot| get_state_32_raw(&saved.game_state, first + slot * 32))
            .collect();
        assert_eq!(offsets, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0]);
        assert_eq!(
            saved
                .battle_groups
                .iter()
                .map(|g| (g.encounter_id, g.current))
                .collect::<Vec<_>>(),
            [(0, false), (12, true)]
        );
        assert!(saved.group_list.is_some());
        assert_eq!(saved.ship_queue.len(), 1);
        assert_eq!(saved.ship_queue[0].race_id, 2);
        assert!(saved.npc_ship_queue.is_empty());
        assert!(saved.encounters.is_empty());

        // Populate real owners with a valid, distinguishable fixture-derived save.
        let mut occupied = saved.clone();
        occupied.game_state[0] ^= 1;
        occupied.global.crew_cost ^= 1;
        occupied.global.clock.day_index = 1;
        occupied.global.clock.month_index = 1;
        occupied.global.clock.year_index = 2156;
        occupied.global.clock.tick_count = 7;
        occupied.global.ip_location = uqm_save::Point { x: 91, y: 92 };
        occupied.events.truncate(1);
        occupied.events[0].year_index = 2156;
        occupied.race_queue[0].crew_level -= 1;
        occupied.ship_queue[0].crew_level -= 1;
        occupied.ip_group_queue[0].group_counter = 7;
        occupied.summary.sis.crew_enlisted -= 1;
        for group in &mut occupied.battle_groups {
            group.year_index = 2156;
            group.current = false;
        }
        occupied.canned_nodes.push(uqm_save::CannedNode {
            star: 1,
            planet: 0,
            moon: 0,
            node: 2,
            value: 3,
            x: 4,
            y: 5,
        });
        let mut world = World::new();
        world.set_activity(0x1000);
        world.next_activity = 3;
        world.current_star = Some(uqm_engine::world::StarId(0));
        for _ in 0..24 {
            let mut fleets = world.avail_races();
            let id = fleets.alloc().unwrap();
            *fleets.get_mut(id) = FleetInfo::default();
            fleets.put(id);
        }
        assert_eq!(
            save::apply(occupied, &mut world).unwrap(),
            saved.global.current_activity
        );
        let old_npc = {
            let mut queue = world.npc_built_ships();
            let id = queue.alloc().unwrap();
            *queue.get_mut(id) = ShipFragment {
                race_id: 0,
                crew_level: 1,
                max_crew: 1,
                ..Default::default()
            };
            queue.put(id);
            id
        };
        let old_encounter = {
            let mut queue = world.encounters();
            let id = queue.alloc().unwrap();
            *queue.get_mut(id) = uqm_engine::world::queues::EncounterRecord::default();
            queue.put(id);
            id
        };

        let clock = |world: &World| {
            let clock = &world.clock.phase;
            (
                clock.day_index,
                clock.month_index,
                clock.year_index,
                clock.tick_count,
                clock.day_in_ticks,
            )
        };
        let location =
            |world: &World| (world.data.game.ip_location.x, world.data.game.ip_location.y);
        let event = |event: &uqm_engine::clock::CEvent| uqm_save::EventEntry {
            day_index: event.day_index,
            month_index: event.month_index,
            year_index: event.year_index,
            func_index: event.func_index,
        };
        let fleet = |fleet: &FleetInfo| {
            (
                fleet.crew_level,
                fleet.species_id,
                fleet.race_strings,
                fleet.icons,
                fleet.melee_icon,
            )
        };
        let group = |group: &uqm_engine::world::queues::IpGroup| {
            (
                group.group_counter,
                group.race_id,
                group.group_id,
                group.loc.x,
                group.loc.y,
                group.melee_icon,
            )
        };
        let files =
            |world: &World| std::array::from_fn::<_, 3, _>(|i| world.files.contents(i).to_vec());
        let sis = |world: &World| {
            let sis = &world.data.flagship;
            (
                (
                    sis.log_x,
                    sis.log_y,
                    sis.res_units,
                    sis.fuel_on_board,
                    sis.crew_enlisted,
                    sis.total_element_mass,
                    sis.total_bio_mass,
                ),
                (
                    sis.module_slots,
                    sis.drive_slots,
                    sis.jet_slots,
                    sis.num_landers,
                    sis.element_amounts,
                ),
                (sis.ship_name, sis.commander_name, sis.planet_name),
            )
        };
        let handoff = |world: &World| {
            (
                world.activity(),
                world.next_activity,
                world.current_star,
                world.clock.initialized(),
            )
        };
        let before_story = world.story.as_ref().unwrap().packed();
        let before_clock = clock(&world);
        let before_location = location(&world);
        let before_cost = world.data.game.crew_cost;
        let before_events = rows(world.clock.events_ref(), event);
        let before_fleets = rows(world.avail_races_ref(), fleet);
        let before_ships = rows(world.built_ships_ref(), ship_entry);
        let before_groups = rows(world.ip_groups_ref(), group);
        let before_files = files(&world);
        let before_nodes = world.files.canned_nodes.clone();
        let before_ref = world.data.game.battle_group_ref;
        let before_sis = sis(&world);
        let before_handoff = handoff(&world);
        assert_ne!(before_story, saved.game_state);
        assert_eq!(before_location, (91, 92));
        assert_eq!(before_events.len(), 1);
        assert_eq!(before_ships.len(), 1);
        assert_eq!(before_groups.len(), 1);
        assert_eq!(before_ref, 0);
        assert!(!before_nodes.is_empty());
        assert_ne!(
            world.data.flagship.crew_enlisted,
            saved.summary.sis.crew_enlisted
        );

        let mut rejected = saved.clone();
        rejected
            .battle_groups
            .retain(|group| group.encounter_id != 12);
        assert_eq!(rejected.battle_groups.len(), 1);
        assert_eq!(rejected.battle_groups[0].encounter_id, 0);
        let error = save::apply(rejected, &mut world).unwrap_err();
        assert_eq!(
            error.downcast_ref::<save::RuntimeError>(),
            Some(&save::RuntimeError::StateFiles(
                save::statefiles::StateSectionError::StaleDefinedGroupOffset {
                    encounter_id: 12,
                    offset: 1
                }
            ))
        );

        // Characterize the partial install, not the future rollback contract.
        assert_eq!(world.story.as_ref().unwrap().packed(), saved.game_state);
        assert_ne!(clock(&world), before_clock);
        let incoming = &saved.global.clock;
        assert_eq!(
            clock(&world),
            (
                incoming.day_index,
                incoming.month_index,
                incoming.year_index,
                incoming.tick_count,
                incoming.day_in_ticks
            )
        );
        assert_ne!(location(&world), before_location);
        assert_eq!(
            location(&world),
            (saved.global.ip_location.x, saved.global.ip_location.y)
        );
        assert_ne!(world.data.game.crew_cost, before_cost);
        assert_eq!(world.data.game.crew_cost, saved.global.crew_cost);
        let after_events = rows(world.clock.events_ref(), event);
        assert_eq!(
            after_events
                .iter()
                .map(|(_, value)| value.clone())
                .collect::<Vec<_>>(),
            saved.events
        );
        for (id, _) in before_events {
            assert!(!world.clock.events_ref().contains(id));
        }
        let after_fleets = rows(world.avail_races_ref(), fleet);
        assert_eq!(after_fleets.len(), before_fleets.len());
        assert_ne!(after_fleets[0].1 .0, before_fleets[0].1 .0);
        for ((id, before), (after_id, after)) in before_fleets.iter().zip(&after_fleets) {
            assert_eq!(id, after_id);
            assert!(world.avail_races_ref().contains(*id));
            assert_eq!(
                (before.1, before.2, before.3, before.4),
                (after.1, after.2, after.3, after.4)
            );
        }
        for entry in &saved.race_queue {
            assert_eq!(
                after_fleets[usize::from(entry.index)].1 .0,
                entry.crew_level
            );
        }
        let after_ships = rows(world.built_ships_ref(), ship_entry);
        assert_eq!(
            after_ships
                .iter()
                .map(|(_, value)| value.clone())
                .collect::<Vec<_>>(),
            saved.ship_queue
        );
        assert_ne!(after_ships[0].1, before_ships[0].1);
        for (id, _) in before_ships {
            assert!(!world.built_ships_ref().contains(id));
        }
        for (id, _) in &after_ships {
            let ships = world.built_ships_ref();
            let ship = ships.get(*id);
            let fleets = world.avail_races_ref();
            let template = fleets.get(fleets.at(usize::from(ship.race_id)).unwrap());
            assert_eq!(
                (
                    ship.species_id,
                    ship.race_strings,
                    ship.icons,
                    ship.melee_icon
                ),
                (
                    template.species_id,
                    template.race_strings,
                    template.icons,
                    template.melee_icon
                )
            );
        }
        assert_eq!(world.npc_built_ships_ref().count(), 0);
        assert!(!world.npc_built_ships_ref().contains(old_npc));
        let after_groups = rows(world.ip_groups_ref(), group);
        let icon = before_fleets[0].1 .4;
        assert_eq!(
            after_groups
                .iter()
                .map(|(_, value)| *value)
                .collect::<Vec<_>>(),
            saved
                .ip_group_queue
                .iter()
                .map(|g| (
                    g.group_counter,
                    g.race_id,
                    g.group_id,
                    g.loc.x,
                    g.loc.y,
                    icon
                ))
                .collect::<Vec<_>>()
        );
        assert_ne!(after_groups[0].1, before_groups[0].1);
        for (id, _) in before_groups {
            assert!(!world.ip_groups_ref().contains(id));
        }
        assert_eq!(world.encounters_ref().count(), 0);
        assert!(!world.encounters_ref().contains(old_encounter));

        assert_eq!(files(&world), before_files);
        assert_eq!(world.files.canned_nodes, before_nodes);
        assert_eq!(world.data.game.battle_group_ref, before_ref);
        assert_eq!(sis(&world), before_sis);
        assert_eq!(handoff(&world), before_handoff);
    }
}
