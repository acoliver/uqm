//! The owner retained through setup, nested pickers and battle handoff.

use super::{
    netplay::session::NetplaySession,
    types::{FleetSlot, MeleeShip},
};
use std::ffi::CStr;

#[derive(Clone, Copy)]
pub(crate) enum EditSource {
    Local,
    Peer(usize),
}

pub(crate) struct EditOutcome {
    pub changed: bool,
    pub send: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuPhase {
    Menu,
    Confirm,
    Connecting,
    Editing,
    Loading,
    Building,
}

pub(crate) struct MeleeFiles {
    pub config: uqm_engine::io::Dir,
    pub teams: uqm_engine::io::Dir,
}

pub struct MeleeSession {
    pub(crate) files: Option<MeleeFiles>,
    pub(crate) build_picker: Option<crate::supermelee::native::build_picker::live::BuildPicker>,
    pub(crate) fleet_picker: Option<crate::supermelee::native::battle_picker::live::FleetPicker>,
    pub(crate) menu_graphic: Option<uqm_engine::graphics::drawable::LoadedDrawable>,
    pub(crate) menu_context: Option<uqm_engine::graphics::context::ContextLease>,
    pub(crate) menu_target: Option<uqm_engine::graphics::drawable::ContextFrame>,
    pub(crate) menu_font: Option<uqm_engine::graphics::font::FontLease>,
    next_selection_flash: u32,
    selection_highlighted: bool,
    pub activity: uqm_engine::world::activity::ActivityControl,
    pub phase: MenuPhase,
    pub initialized: u32,
    pub melee_started: u32,
    pub melee_option: u8,
    pub side: u16,
    pub row: u16,
    pub col: u16,
    pub melee_setup: crate::supermelee::setup::team::MeleeSetup,
    pub load: crate::supermelee::setup::browser::TeamBrowser,
    pub current_ship: u32,
    pub cur_index: u16,
    pub build_pick_confirmed: u32,
    pub last_input_time: u32,
    pub h_music: Option<uqm_engine::sound::resource_types::LoadedMusic>,
    pub netplay: NetplaySession,
    pub(crate) catalog: Vec<uqm_content::ships::catalog::ShipChoice>,
}

pub fn validate_fleets(ships: &[[u8; 7]; 2]) -> Result<(), String> {
    for (side, fleet) in ships.iter().enumerate() {
        if !fleet.iter().any(|ship| *ship < 25) {
            return Err(format!("parity fleet {side} is empty"));
        }
        for &ship in fleet {
            if ship >= 25 && ship != 255 {
                return Err(format!("invalid melee index {ship}; expected 0..24 or 255"));
            }
        }
    }
    Ok(())
}

impl MeleeSession {
    pub fn configure_fleets(
        &mut self,
        controls: &mut [u8; 2],
        battle_active: bool,
        ships: [[u8; 7]; 2],
        cyborg: bool,
    ) -> Result<(), String> {
        validate_fleets(&ships)?;
        if battle_active || self.melee_started != 0 {
            return Err("cannot replace a fleet during battle".into());
        }
        controls.fill(if cyborg { 2 | 64 } else { 1 | 16 });
        self.melee_option = 4;
        self.phase = MenuPhase::Menu;
        for (side, fleet) in ships.into_iter().enumerate() {
            for (slot, ship) in FleetSlot::all().zip(fleet.into_iter().chain([255; 7])) {
                self.set_ship(
                    1 - side,
                    slot,
                    MeleeShip::from_u8(ship).unwrap_or_else(|| panic!("validated fixture ship")),
                );
            }
        }
        Ok(())
    }

    fn set_ship(&mut self, side: usize, slot: FleetSlot, ship: MeleeShip) -> bool {
        self.melee_setup
            .set_ship(side, slot, ship, |ship| {
                uqm_content::ships::catalog::choice_cost(
                    &self.catalog,
                    uqm_content::ships::catalog::CatalogIndex::new(ship as u16),
                )
            })
            .unwrap_or_else(|_| panic!("melee side"))
    }

    pub(crate) fn edit_ship(
        &mut self,
        source: EditSource,
        side: usize,
        slot: FleetSlot,
        ship: MeleeShip,
    ) -> EditOutcome {
        let index = slot.index();
        let sent = self.melee_setup.sent[side].ships[index];
        match source {
            EditSource::Local => {
                let changed = self.set_ship(side, slot, ship);
                let send = changed && sent == MeleeShip::MeleeUnset;
                if send {
                    self.melee_setup.sent[side].ships[index] = ship;
                }
                EditOutcome { changed, send }
            }
            EditSource::Peer(_) if sent == MeleeShip::MeleeUnset => EditOutcome {
                changed: self.set_ship(side, slot, ship),
                send: true,
            },
            EditSource::Peer(peer) => {
                self.melee_setup.sent[side].ships[index] = MeleeShip::MeleeUnset;
                if ship != sent && peer == side {
                    return EditOutcome {
                        changed: self.set_ship(side, slot, ship),
                        send: false,
                    };
                }
                let send = self.melee_setup.teams[side].ships[index] != sent;
                if send {
                    // Resend the live value, but retain the peer's value as the pending ack.
                    self.melee_setup.sent[side].ships[index] = ship;
                }
                EditOutcome {
                    changed: false,
                    send,
                }
            }
        }
    }

    pub(crate) fn edit_name(
        &mut self,
        source: EditSource,
        side: usize,
        value: &CStr,
    ) -> EditOutcome {
        let setup = &mut self.melee_setup;
        match (source, setup.sent[side].name.as_deref()) {
            (EditSource::Local, pending) => {
                let can_send = pending.is_none();
                let changed = setup
                    .rename_team(side, value.to_bytes())
                    .unwrap_or_else(|_| panic!("melee side"));
                let send = changed && can_send;
                if send {
                    setup.sent[side].set_name(Some(value));
                }
                EditOutcome { changed, send }
            }
            (EditSource::Peer(_), None) => EditOutcome {
                changed: setup
                    .rename_team(side, value.to_bytes())
                    .unwrap_or_else(|_| panic!("melee side")),
                send: true,
            },
            (EditSource::Peer(peer), Some(sent)) => {
                if value == sent && peer == side {
                    let changed = setup
                        .rename_team(side, value.to_bytes())
                        .unwrap_or_else(|_| panic!("melee side"));
                    setup.sent[side].set_name(None);
                    return EditOutcome {
                        changed,
                        send: false,
                    };
                }
                let send = setup.teams[side].c_name() != sent;
                setup.sent[side].set_name(send.then_some(value));
                EditOutcome {
                    changed: false,
                    send,
                }
            }
        }
    }

    pub(crate) fn bootstrap_team(&mut self, side: usize) {
        let team = &self.melee_setup.teams[side];
        let sent = &mut self.melee_setup.sent[side];
        self.netplay.notify_fleet(side, &team.ships);
        for slot in FleetSlot::all() {
            let index = slot.index();
            assert_eq!(sent.ships[index], MeleeShip::MeleeUnset);
            sent.ships[index] = team.ships[index];
        }
        let name = team.c_name();
        self.netplay.notify_name(side, name);
        sent.set_name(Some(name));
    }

    pub(crate) fn selection_flash(&mut self, now: u32) -> Option<bool> {
        if now < self.next_selection_flash {
            return None;
        }
        self.next_selection_flash = now.wrapping_add(840 / 9);
        self.selection_highlighted = !self.selection_highlighted;
        Some(self.selection_highlighted)
    }

    pub(crate) fn menu_frames(&self) -> uqm_engine::graphics::drawable::DrawableLease {
        self.menu_graphic
            .as_ref()
            .unwrap_or_else(|| panic!("menu graphics not admitted"))
            .lease()
    }

    pub(crate) fn can_start_battle(&self) -> bool {
        self.melee_setup
            .fleet_value
            .into_iter()
            .all(|value| value != 0)
    }

    pub(crate) fn read_config(
        &mut self,
        input: &mut impl std::io::Read,
        length: Option<u64>,
        controls: &mut [u8; 2],
    ) -> bool {
        if length != Some(((1 + uqm_save::mle::Team::SERIALIZED_LEN) * 2) as u64) {
            return false;
        }
        use super::types::PlayerControl;
        for (side, control_slot) in controls.iter_mut().enumerate() {
            let mut control = [0];
            if input.read_exact(&mut control).is_err() {
                return false;
            }
            *control_slot = control[0];
            let Ok(record) = uqm_save::mle::Team::read_from(&mut *input) else {
                return false;
            };
            self.melee_setup
                .replace_team(side, record.into())
                .unwrap_or_else(|_| panic!("config side"));
            if control[0] & PlayerControl::NETWORK_CONTROL.bits() != 0 {
                *control_slot = PlayerControl::HUMAN_CONTROL.bits() | 16;
            }
        }
        true
    }

    pub(crate) fn write_config(
        &self,
        output: &mut impl std::io::Write,
        controls: [u8; 2],
    ) -> std::io::Result<()> {
        for (side, control) in controls.into_iter().enumerate() {
            output.write_all(&[control])?;
            uqm_save::mle::Team::from(&self.melee_setup.teams[side]).write_to(&mut *output)?;
        }
        Ok(())
    }

    pub(crate) fn load_config(&mut self, controls: &mut [u8; 2]) -> bool {
        let Ok(mut stream) = self.files().config.open(c"melee.cfg") else {
            return false;
        };
        let length = stream.len().ok();
        self.read_config(&mut stream, length, controls)
    }

    pub(crate) fn save_config(&self, controls: [u8; 2]) -> bool {
        let directory = &self.files().config;
        let Ok(mut stream) = directory.create(c"melee.cfg") else {
            return false;
        };
        let result = self.write_config(&mut stream, controls);
        let closed = stream.finish();
        if result.and(closed).is_err() {
            let _ = directory.remove_named(c"melee.cfg");
            false
        } else {
            true
        }
    }

    pub(crate) fn build_picker(
        &self,
    ) -> &crate::supermelee::native::build_picker::live::BuildPicker {
        self.build_picker
            .as_ref()
            .unwrap_or_else(|| panic!("popup resources not admitted"))
    }

    pub(crate) fn files(&self) -> &MeleeFiles {
        self.files
            .as_ref()
            .unwrap_or_else(|| panic!("melee file resources are not admitted"))
    }

    pub fn new(
        activity: uqm_engine::world::activity::ActivityControl,
        catalog: Vec<uqm_content::ships::catalog::ShipChoice>,
    ) -> Self {
        Self {
            files: None,
            build_picker: None,
            fleet_picker: None,
            menu_graphic: None,
            menu_context: None,
            menu_target: None,
            menu_font: None,
            next_selection_flash: 0,
            selection_highlighted: false,
            activity,
            phase: MenuPhase::Menu,
            initialized: 0,
            melee_started: 0,
            melee_option: 0,
            side: 0,
            row: 0,
            col: 0,
            melee_setup: crate::supermelee::setup::team::MeleeSetup::new(),
            load: crate::supermelee::setup::browser::TeamBrowser::new(
                crate::supermelee::setup::builtin::builtin_teams(),
            ),
            current_ship: 0,
            cur_index: 0,
            build_pick_confirmed: 0,
            last_input_time: 0,
            h_music: None,
            netplay: NetplaySession::default(),
            catalog,
        }
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
