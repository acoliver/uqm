//! Save slots and live session preparation for the owned engine snapshot.
use std::ffi::CStr;
use uqm_engine::battle::Cx;

use super::super::runtime::{self, groups, live};
use super::super::{SaveFile, SaveSlots, Summary};
use uqm_engine::save::location::SavedPosition;
use uqm_engine::save::Preparation;
use uqm_engine::world::generation::SolarSnapshot;
use uqm_engine::World;
use uqm_modes::navigation::groups::put_group_info;

/// A save captured from the running game. Its preparation of the campaign
/// stays applied unless the save is rejected.
pub(crate) struct Captured {
    pub(crate) save: SaveFile,
    before: Preparation,
}

impl Captured {
    pub(crate) fn accept(self) -> SaveFile {
        self.save
    }

    pub(crate) fn reject(self, world: &mut World) {
        self.before.reinstate(world);
    }
}

/// Capture the running game for a save; the game thread retains the active
/// solar session and initialized star catalog. A failed capture leaves the
/// campaign as it was.
pub(crate) fn capture(
    cx: &mut Cx<'_>,
    solar: Option<SolarSnapshot>,
    name: &[u8],
) -> anyhow::Result<Captured> {
    let before = Preparation::take(cx.world);
    match prepare_and_snapshot(cx, solar, name) {
        Ok(save) => Ok(Captured { save, before }),
        Err(error) => {
            before.reinstate(cx.world);
            Err(error)
        }
    }
}

fn prepare_and_snapshot(
    cx: &mut Cx<'_>,
    solar: Option<SolarSnapshot>,
    name: &[u8],
) -> anyhow::Result<SaveFile> {
    let star = live::capture_live_star(cx.world)?;
    let mut position = SavedPosition::default();
    if cx.world.in_hqspace() {
        uqm_engine::save::hyper_save::prepare_hyper_state(cx.world, cx.kernel)?;
    } else if let Some(solar) = solar {
        position = live::prepare_live_solar_location(cx.world, &solar)?;
    }
    if groups::saves_ip_group_queue(cx.world.activity()) {
        put_group_info(cx.world, 0, u8::MAX);
    }
    live::capture_prepared(cx.world, cx.kernel, star, position, name, solar)
}

/// Save the running game into `slot` and return the picker's preview of it.
/// A failed save leaves the campaign and the slot as they were.
pub fn save_game(
    files: &uqm_engine::io::Dir,
    cx: &mut Cx<'_>,
    solar: Option<SolarSnapshot>,
    slot: u16,
    name: &CStr,
) -> anyhow::Result<Summary> {
    let result = (|| -> anyhow::Result<Summary> {
        let mut captured = capture(cx, solar, name.to_bytes())?;
        let preview = captured.save.summary.clone();
        runtime::prepare_summary_for_write(&mut captured.save.summary);
        if let Err(error) = SaveSlots::new(files).write(usize::from(slot), &captured.save) {
            captured.reject(cx.world);
            return Err(error.into());
        }
        Ok(preview)
    })();
    super::complete(result, cx.kernel.trace(), "SaveGame", slot, false)
}
