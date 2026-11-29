//! Save-slot reads and installation through explicit campaign and battle owners.
use super::super::{legacy, SaveSlots, SlotError};
use uqm_engine::battle::Cx;
use uqm_engine::save::slots::SlotPreview;
use uqm_modes::comm::dispatch::{IN_INTERPLANETARY, START_ENCOUNTER, START_INTERPLANETARY};

fn finish_load(cx: &mut Cx<'_>, star: &super::super::StarDesc, activity: u16) {
    uqm_modes::planets::c_api::reset_encounter(cx.world);
    // A load can run inside a ship callback. Retire the roster after its leases return.
    cx.kernel.request_ship_reset();
    let point = uqm_modes::comm::dispatch::CPoint {
        x: star.star_pt.x,
        y: star.star_pt.y,
    };
    cx.world.current_star =
        uqm_modes::planets::starmap::find_star_id(cx.world, cx.world.catalog(), None, point, 0, 0);
    cx.world.next_activity = activity;
    if activity & START_ENCOUNTER == 0 && activity & 0xff == IN_INTERPLANETARY {
        cx.world.next_activity |= START_INTERPLANETARY;
    }
}

/// Restore `slot`: a slot whose current summary reads loads the current file,
/// any other slot falls back to its pre-UMS file.
pub fn load_game(files: &uqm_engine::io::Dir, cx: &mut Cx<'_>, slot: u16) -> anyhow::Result<()> {
    let result = (|| -> anyhow::Result<()> {
        let slots = SaveSlots::new(files);
        let (star, activity) = if slots.read_summary(usize::from(slot)).is_ok() {
            let save = slots.read(usize::from(slot))?;
            (save.star, uqm_engine::save::apply(save, cx.world)?)
        } else {
            let decoded = legacy::read_legacy_game(&slots, slot)?;
            let star = decoded.save.star;
            let activity = uqm_engine::save::apply_legacy(
                decoded.save,
                cx.world,
                decoded.state_files,
                decoded.battle_group_ref,
            )?;
            (star, activity)
        };
        finish_load(cx, &star, activity);
        Ok(())
    })();
    super::complete(result, cx.kernel.trace(), "LoadGame", slot, true)
}

/// The picker preview of `slot`: the current file's summary, else the
/// pre-UMS file's summary, else empty when neither file exists.
fn read_preview(slots: &SaveSlots, slot: u16) -> SlotPreview {
    let modern = match slots.read_summary(usize::from(slot)) {
        Ok(summary) => return SlotPreview::Occupied(Box::new(summary)),
        Err(SlotError::Missing { .. }) => return SlotPreview::Empty,
        Err(error) => error,
    };
    match legacy::read_legacy_summary(slots, slot) {
        Ok(summary) => SlotPreview::Occupied(Box::new(summary)),
        Err(error) => {
            log::warn!("RUST_PICKER: slot={slot} unreadable: {modern}; legacy: {error}");
            SlotPreview::Unreadable
        }
    }
}

/// Enumerate the original 50-slot picker list synchronously.
pub fn load_game_descriptions(
    files: &uqm_engine::io::Dir,
) -> [SlotPreview; super::super::types::MAX_SAVED_GAMES] {
    let slots = SaveSlots::new(files);
    std::array::from_fn(|i| {
        let preview = read_preview(&slots, i as u16);
        log::info!(
            "RUST_PICKER: enumerated slot={i} state={}",
            if matches!(preview, SlotPreview::Occupied(_)) {
                "occupied"
            } else {
                "unavailable"
            },
        );
        preview
    })
}
