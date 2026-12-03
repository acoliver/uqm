#![forbid(unsafe_code)]
#[path = "support/battle.rs"]
mod battle;
#[path = "support/battle_context.rs"]
mod battle_context;

use battle::{Battle, Ship};
use uqm_engine::battle::flags::PLAYER_SHIP;
use uqm_engine::battle::{Cx, Selection, ShipHook, ShipId, WeaponHook, WeaponOrigin, WeaponSpawn};
use uqm_engine::collections::observation::Event;
use uqm_engine::graphics::geometry::Point;
use uqm_engine::species::species_id::{SPECIES_ID_ARILOU_ID, SPECIES_ID_VUX_ID};
use uqm_engine::world::activity::activity_flags::IN_BATTLE;
use uqm_engine::world::activity::activity_kinds::{IN_ENCOUNTER, SUPER_MELEE};

#[test]
fn ship_teardown_is_idempotent_without_an_arena_and_preserves_encounter_recovery() {
    battle_context::run(|_| {
        let _owner = Battle::new(4);
        {
            crate::battle_context::with(|cx| {
                let element = cx.alloc_element().unwrap();
                cx.put(element);
                cx.world.set_activity(SUPER_MELEE);
                uqm_rust::game_init::space_resources::uninit_ships(cx);
                uqm_rust::game_init::space_resources::uninit_ships(cx);
                assert_eq!(cx.elements().head(), Some(element));
                assert_eq!(cx.world.activity(), SUPER_MELEE);
                uqm_modes::battle::sounds::engine::unlink(cx, element);
                cx.dispose(element);

                cx.world.set_activity(IN_ENCOUNTER | IN_BATTLE);
                uqm_rust::game_init::space_resources::uninit_ships(cx);
                assert_eq!(cx.world.activity(), IN_ENCOUNTER);
                uqm_rust::game_init::space_resources::uninit_ships(cx);
                assert_eq!(cx.world.activity(), IN_ENCOUNTER);
                assert!(cx.elements().head().is_none());
            });
        }
    });
}

fn alternate_pre(cx: &mut Cx<'_>, ship: ShipId) {
    cx.ship_state_mut(ship).energy_counter = 71;
}
fn alternate_post(cx: &mut Cx<'_>, ship: ShipId) {
    cx.ship_state_mut(ship).energy_counter = 39;
}

#[test]
fn escaped_frame_retains_drawable_after_last_array_and_resource_owner_drop() {
    battle_context::run(|_| {
        let renderer = battle_context::renderer();
        let resource = battle::FrameSet::new(1);
        let original = resource.array();
        let view = original.view(0).to_owned();
        drop(original);
        drop(resource);
        let retained = uqm_engine::battle::frames::FrameArray::retain(&renderer, [view.view(); 3]);
        let raw = view.raw();
        drop(view);
        {
            crate::battle_context::with(|cx| {
                assert_eq!(cx.frame_count(retained.view(0)), 1);
            });
        }
        drop(retained);
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            uqm_engine::graphics::drawable::retain_frames(&renderer, &[raw]);
        }))
        .is_err());
    });
}

fn alternate_weapon(cx: &mut Cx<'_>, ship: ShipId, subject: WeaponOrigin) -> WeaponSpawn {
    cx.ship_state_mut(ship).weapon_counter = subject.turn_wait();
    vec![cx.alloc_element()]
}

#[test]
fn callback_modes_control_dispatch_metadata_and_observations() {
    battle_context::run(|_| {
        let owner = Battle::new(8);
        let ship = Ship::bare(&owner, SPECIES_ID_VUX_ID, 0);
        {
            crate::battle_context::with(|cx| {
                cx.kernel.ensure_trace();
                cx.set_preprocess(ship.ship_id, Selection::Disabled);
                cx.kernel.trace().drain();
                assert!(!cx.invoke_ship_process(ship.ship_id, false));
                assert!(!cx
                    .kernel
                    .trace()
                    .drain()
                    .iter()
                    .any(|e| matches!(e, Event::Hook { .. })));
                cx.set_preprocess(
                    ship.ship_id,
                    Selection::Override(ShipHook::new("test::alternate_pre", alternate_pre)),
                );
                cx.set_postprocess(
                    ship.ship_id,
                    Selection::Override(ShipHook::new("test::alternate_post", alternate_post)),
                );
                assert!(cx.invoke_ship_process(ship.ship_id, false));
                assert_eq!(cx.ship_state(ship.ship_id).energy_counter, 71);
                assert!(cx.invoke_ship_process(ship.ship_id, true));
                assert_eq!(cx.ship_state(ship.ship_id).energy_counter, 39);
                cx.set_weapon(
                    ship.ship_id,
                    Selection::Override(WeaponHook::new(
                        "test::alternate_weapon",
                        alternate_weapon,
                    )),
                );
                let mut projected = cx.weapon_origin(ship.id);
                projected.set_turn_wait(23);
                let outputs = cx.spawn_weapons(ship.ship_id, projected.clone());
                assert_eq!(cx.ship_state(ship.ship_id).weapon_counter, 23);
                cx.dispose(outputs[0].unwrap());
                cx.set_weapon(ship.ship_id, Selection::Disabled);
                assert!(cx.spawn_weapons(ship.ship_id, projected).is_empty());
                cx.set_preprocess(ship.ship_id, Selection::Default);
            });
            assert_ne!(ship.snapshot().flags & PLAYER_SHIP as u16, 0);
        }
    });
}

#[test]
fn ordered_lifecycle_preserves_reverse_order_exhaustion_and_primitive_reuse() {
    battle_context::run(|_| {
        let _owner = Battle::new(3);
        {
            crate::battle_context::with(|cx| {
                let a = cx.alloc_element().unwrap();
                let b = cx.alloc_element().unwrap();
                let c = cx.alloc_element().unwrap();
                assert!(cx.alloc_element().is_none());
                cx.put(a);
                cx.insert_before(b, Some(a));
                cx.insert_before(c, Some(a));
                assert_eq!(cx.elements().head(), Some(b));
                assert_eq!(cx.elements().succ(b), Some(c));
                assert_eq!(cx.elements().succ(c), Some(a));
                assert_eq!(cx.elements().tail(), Some(a));
                assert_eq!(cx.elements().pred(a), Some(c));
                assert_eq!(cx.elements().pred(c), Some(b));
                for id in [b, c, a] {
                    uqm_modes::battle::sounds::engine::unlink(cx, id);
                    cx.dispose(id);
                    assert!(!cx.elements().contains(id));
                }
                assert!(cx.elements().head().is_none());
                for _ in 0..400 {
                    let id = cx.alloc_element().unwrap();
                    assert_ne!(id, a);
                    cx.dispose(id);
                }
            });
        }
    });
}

#[test]
fn projected_autoaim_uses_both_positions_without_mutating_live_target() {
    battle_context::run(|_| {
        let owner = Battle::new(8);
        {
            let ship = Ship::new(&owner, SPECIES_ID_ARILOU_ID, 0);
            let enemy = Ship::new(&owner, SPECIES_ID_VUX_ID, 1);
            crate::battle_context::with(|cx| {
                cx.element_mut(enemy.id).current.location = Point { x: 4000, y: 4300 };
                cx.element_mut(enemy.id).next.location = Point { x: 4000, y: 4300 };
                cx.set_target(ship.id, Some(enemy.id));
                let live = cx.element(ship.id);
                let mut subject = cx.weapon_origin(ship.id);
                subject.current.location = Point { x: 3800, y: 4300 };
                subject.next.location = Point { x: 3800, y: 4300 };
                let mut facing = 0;
                assert_eq!(cx.track_subject(&mut subject, &mut facing), 4);
                assert_eq!(facing, 1);
                let weapons = cx.spawn_weapons(ship.ship_id, subject);
                let laser = cx.element(weapons[0].unwrap());
                let (dx, dy) = laser.velocity.get_current_components();
                assert!(dx > 0);
                assert_eq!(dy, 0);
                assert_eq!(laser.current.location.y, 4300);
                assert_eq!(cx.target(ship.id), Some(enemy.id));
                assert_eq!(
                    cx.element(ship.id).current.location.x,
                    live.current.location.x
                );
                assert_eq!(
                    cx.element(ship.id).current.location.y,
                    live.current.location.y
                );
                assert_eq!(cx.element(ship.id).next.location.x, live.next.location.x);
                assert_eq!(cx.element(ship.id).next.location.y, live.next.location.y);
                cx.dispose(weapons[0].unwrap());
            });
        }
    });
}

#[test]
fn native_races_cannot_escape_the_real_accessor_boundary() -> Result<(), Box<dyn std::error::Error>>
{
    use std::process::Command;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let executable = std::env::current_exe()?;
    let deps = executable
        .parent()
        .ok_or("test executable has no directory")?;
    let profile = deps.parent().ok_or("deps has no profile directory")?;
    let scratch = tempfile::Builder::new()
        .prefix("native-boundary-")
        .tempdir_in(profile)?;
    let source = std::fs::read_to_string(root.join("src/lib.rs"))?;
    let mut actual_modules = String::new();
    for line in source.lines() {
        if let Some(module) = line
            .strip_prefix("pub mod ")
            .and_then(|s| s.strip_suffix(';'))
        {
            let file = root.join(format!("src/{module}.rs"));
            let file = if file.exists() {
                file
            } else {
                root.join(format!("src/{module}/mod.rs"))
            };
            actual_modules.push_str(&format!("#[path = {file:?}]\n"));
        }
        actual_modules.push_str(line);
        actual_modules.push('\n');
    }
    // Build the production graph separately so dev-dependency feature unification
    // cannot expose test-support APIs or mix incompatible dependency artifacts.
    let library = production_metadata(root, &profile.join("native-boundary-production"))?;
    let deps = library
        .parent()
        .ok_or("production metadata has no directory")?;
    let profile = deps
        .parent()
        .ok_or("production deps have no profile directory")?;
    let hash = library
        .file_stem()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("libuqm_rust-"))
        .ok_or("production metadata has no Cargo hash")?;
    let fingerprints = profile.join(".fingerprint");
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(
        fingerprints.join(format!("uqm-{hash}/lib-uqm_rust.json")),
    )?)?;
    let libraries = std::fs::read_dir(&fingerprints)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    let mut externs = Vec::new();
    for dependency in manifest["deps"]
        .as_array()
        .ok_or("missing Cargo dependencies")?
    {
        let name = dependency[1].as_str().ok_or("dependency has no name")?;
        if name == "uqm_rust" {
            continue;
        }
        let fingerprint: String = dependency[3]
            .as_u64()
            .ok_or("dependency has no fingerprint")?
            .to_le_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let library = libraries
            .iter()
            .find(|p| {
                std::fs::read_to_string(p.join(format!("lib-{name}")))
                    .is_ok_and(|value| value == fingerprint)
            })
            .ok_or_else(|| format!("missing Cargo fingerprint for {name}"))?;
        let hash = library
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.rsplit_once('-'))
            .ok_or("dependency has no Cargo hash")?
            .1;
        externs.push(format!(
            "{name}={}",
            deps.join(format!("lib{name}-{hash}.rmeta")).display()
        ));
    }
    let probes = [
        ("control", "fn probe(cx: &mut Cx<'_>, ship: ShipId, id: ElementId) { cx.ship_state_mut(ship).crew = 1; cx.element_mut(id).life = 1; }", ""),
        ("context_free_world_read", "fn probe() { let _ = uqm_modes::battle::flagship_config(); }", "E0425"),
        ("context_free_world_write", "fn probe() { uqm_modes::battle::set_flagship_crew(1); }", "E0425"),
        ("untyped_story", "fn probe(cx: &mut Cx<'_>) { let _ = cx.story_state(\"SHOFIXTI_RECRUITED\"); }", "E0308"),
        ("ship_record", "fn probe(cx: &mut Cx<'_>, ship: ShipId) { cx.ship_state_mut(ship).descriptor = None; let _ = cx.race_stats(ship); }", "E0609"),
        ("element_record", "fn probe(cx: &mut Cx<'_>, id: ElementId) { cx.element_mut(id).parent = uqm_engine::battle::Parent::None; let _ = cx.element_frame_set_first(id, true).to_owned(); }", "E0609"),
        ("table", "fn probe(cx: &mut Cx<'_>, id: ElementId) { cx.kernel.elements[id].state.next.image.frames = std::ptr::NonNull::dangling().as_ptr(); let _ = cx.element_frame_set_first(id, true).to_owned(); }", "E0616"),
        ("frame", "fn probe() { let _ = uqm_engine::battle::views::FrameRef { raw: uqm_engine::graphics::drawable::FrameId::NULL, owner: &uqm_engine::battle::frames::FrameArray::EMPTY, resolution: 0, identity: uqm_engine::battle::frames::FrameOwner::Drawable }; }", "E0451"),
        ("frames", "fn probe() { let _ = uqm_engine::battle::views::Frames(None); }", "E0423"),
        ("descriptor", "fn probe() { let _ = uqm_engine::battle::RaceDesc::from_storage(Box::new(uqm_engine::battle::record::RaceDescriptor::EMPTY)); }", "E0624"),
        ("projection", "fn probe(cx: &mut Cx<'_>, p: std::ptr::NonNull<u8>) { let _ = cx.project(p); }", "E0599"),
        ("primitive", "fn probe(cx: &mut Cx<'_>, id: ElementId) { cx.primitive(id).kind = 0; }", "E0624"),
        ("raw_frame", "fn probe(cx: &mut Cx<'_>) { cx.abs_frame(std::ptr::NonNull::dangling().as_ptr(), 0); }", "E0624"),
        ("element_operand", "fn probe() { let _ = uqm_engine::battle::record::ElementOperand(std::ptr::null_mut::<u8>()); }", "E0425"),
        ("collision_operands", "fn probe() { let _ = uqm_engine::battle::record::CollisionOperands(std::ptr::null_mut::<u8>(), std::ptr::null_mut::<u8>(), std::ptr::null_mut::<u8>(), std::ptr::null_mut::<u8>()); }", "E0425"),
        ("legacy_table", "fn probe(cx: &mut Cx<'_>, id: ElementId) { cx.records()[id].next.image.frames = uqm_engine::battle::views::Frames::ABSENT; }", "E0599"),
        ("legacy_subject", "fn probe(cx: &mut Cx<'_>, raw: &uqm_engine::battle::record::ElementRecord) { let _ = cx.legacy_subject(raw); }", "E0599"),
        ("sound", "fn probe(cx: &mut Cx<'_>) { cx.queue_sound(1, None); }", "E0599"),
        ("sound_operations", "use uqm_engine::battle::race_ops;", "E0603"),
        ("subject", "fn probe(mut subject: uqm_engine::battle::Subject) { subject.intersect.intersect_stamp.frame = std::ptr::NonNull::dangling().as_ptr(); }", "E0616"),
    ];
    let probes = probes.into_iter().chain([
        ("escaped_frame", "fn probe(r: &uqm_engine::graphics::renderer::Renderer, a: uqm_engine::battle::frames::FrameArray) { let frame = a.view(0); drop(a); let _ = uqm_engine::battle::frames::FrameArray::retain(r, [frame; 3]); }", "E0505"),
        ("pool_id_fields", "fn probe() { let _=uqm_engine::collections::pool::Id::<u8> { ix:0, generation:0, owner:0, marker:std::marker::PhantomData }; }", "E0451"),
        ("production_fixture", "fn probe(f: uqm_engine::battle::views::FrameRef) { let _=uqm_engine::battle::frames::FrameArray::fixture([f;3], ()); }", "E0599"),
        ("picker_icons", "fn probe(b: &mut uqm_engine::Kernel) { let mut q = b.ships(0); let id=q.build(1).unwrap(); let mut v=q.get(id); v.icons=1; q.set(id,v); }", "E0609"),
        ("picker_strings", "fn probe(b: &mut uqm_engine::Kernel) { let mut q = b.ships(0); let id=q.build(1).unwrap(); let mut v=q.get(id); v.strings=1; q.set(id,v); }", "E0609"),
        ("picker_backing", "fn probe(b: &mut uqm_engine::Kernel) { let mut q=b.ships(0); let _=&mut q.queue; }", "E0616"),
        ("picker_get_mut", "fn probe(b: &mut uqm_engine::Kernel) { let mut q=b.ships(0); let id=q.build(1).unwrap(); q.get_mut(id).icons=std::ptr::NonNull::dangling().as_ptr(); }", "E0599"),
        ("picker_into_record_mut", "fn probe(b: &mut uqm_engine::Kernel) { let mut q=b.ships(0); let id=q.build(1).unwrap(); q.into_record_mut(id).race_strings=std::ptr::NonNull::dangling().as_ptr(); }", "E0599"),
        ("mutable_table", "fn probe(t: &mut uqm_engine::battle::ElementTable, id: ElementId) { t[id].state.current.image.frame=uqm_engine::battle::frames::FrameSelection::ABSENT; }", "E0594"),
        ("raw_subject", "fn probe(r: &uqm_engine::battle::record::ElementRecord) { let _=uqm_engine::battle::Subject::from(r); }", "E0308"),
        ("lease_free_array", "fn probe(r: &uqm_engine::graphics::renderer::Renderer, f: uqm_engine::battle::views::FrameRef) { let _=uqm_engine::battle::frames::FrameArray::retain(r, [f;3], ()); }", "E0061"),
        ("unchecked_array", "fn probe(a: &uqm_engine::battle::frames::FrameArray, f: uqm_engine::battle::views::FrameRef) { a.set_view(0,f); }", "E0624"),
        ("element_id_fields", "fn probe(id: uqm_engine::collections::pool::Id<uqm_engine::battle::record::ElementRecord>) { let _=ElementId { id }; }", "E0451"),
        ("ship_id_fields", "fn probe(id: uqm_engine::collections::pool::Id<uqm_engine::battle::record::ShipRecord>) { let _=ShipId { side:0, id }; }", "E0451"),
        ("link_id_fields", "fn probe(id: uqm_engine::collections::pool::Id<uqm_engine::battle::record::ShipRecord>) { let _=uqm_engine::battle::link_queue::LinkId::<uqm_engine::battle::link_queue::Starship> { id }; }", "E0451"),
        ("read_only_view", "fn probe(w: &uqm_engine::World, id: uqm_engine::battle::link_queue::LinkId<uqm_engine::world::queues::Group>) { w.ip_groups_ref().get_mut(id).task = 0; }", "E0599"),
        ("caller_selected_side", "fn probe(b: &mut uqm_engine::Kernel) { let mut q=b.ships(0); let id=q.build(1).unwrap(); let _=q.ship_id(id,9); }", "E0061"),
    ]);
    for (name, probe, error) in probes {
        let input = scratch.path().join(format!("{name}.rs"));
        let output = scratch.path().join(format!("{name}.rmeta"));
        std::fs::write(&input, format!("{actual_modules}\nmod native_race_probe {{ use uqm_engine::battle::{{Cx, ElementId, ShipId}}; {probe} }}"))?;
        let mut command = Command::new("rustc");
        command
            .args([
                "--edition=2021",
                "--crate-name=uqm_rust",
                "--crate-type=lib",
                "--emit=metadata",
                "--cap-lints=allow",
            ])
            .arg("--cfg")
            .arg("feature=\"audio_heart\"")
            .arg("--cfg")
            .arg("feature=\"debug-process\"")
            .arg("-L")
            .arg(format!("dependency={}", deps.display()))
            .arg("-o")
            .arg(output)
            .arg(input);
        for dependency in &externs {
            command.arg("--extern").arg(dependency);
        }
        let result = command.output()?;
        let errors = String::from_utf8(result.stderr)?;
        assert_eq!(
            result.status.success(),
            error.is_empty(),
            "{name}: {errors}"
        );
        if !error.is_empty() {
            assert!(
                errors.contains(&format!("error[{error}]")),
                "{name}: {errors}"
            );
            assert_eq!(errors.matches("error[E").count(), 1, "{name}: {errors}");
        }
    }
    Ok(())
}

fn production_metadata(
    root: &std::path::Path,
    target: &std::path::Path,
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let result = std::process::Command::new(env!("CARGO"))
        .args([
            "check",
            "--locked",
            "--lib",
            "--no-default-features",
            "--features",
            "audio_heart,debug-process",
            "--message-format=json",
        ])
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(target)
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8(result.stderr)?
    );
    for line in String::from_utf8(result.stdout)?.lines() {
        let artifact: serde_json::Value = serde_json::from_str(line)?;
        if artifact["reason"] == "compiler-artifact" && artifact["target"]["name"] == "uqm_rust" {
            let library = artifact["filenames"]
                .as_array()
                .ok_or("root artifact has no filenames")?
                .iter()
                .filter_map(|name| name.as_str())
                .find(|name| name.ends_with(".rmeta"))
                .ok_or("root artifact has no Rust metadata")?;
            return Ok(library.into());
        }
    }
    Err("Cargo did not emit the production root artifact".into())
}
