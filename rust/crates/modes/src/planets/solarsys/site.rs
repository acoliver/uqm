//! The live host for content generation. No system or RNG borrow is retained across effects.

use uqm_engine::StoryKey;
mod contacts;
pub mod dispatch;
mod npcs;
mod resources;

use crate::battle::gendef::*;
use crate::comm::dispatch::Conversation;
use crate::planets::generate::special::Story;
use std::ffi::CStr;
use uqm_engine::battle::Cx;
use uqm_engine::observe::Io;
use uqm_engine::species::ship;
use uqm_engine::world::generation::{ReportDisposition, SolarSys};
use uqm_engine::world::StarId;

pub struct Site<'a, 'game, 'observer> {
    #[cfg(test)]
    pub(crate) on_surface_load: Option<&'a mut dyn FnMut(uqm_engine::world::generation::Body)>,
    content: Option<uqm_engine::resource::Content>,
    pub(crate) game: &'a mut Cx<'game>,
    io: &'a mut Io<'observer>,
    pickup: &'a mut crate::planet_side::special_effects::PickupContext,
    star: StarId,
    index: u8,
    in_orbit: bool,
    presentation: Option<crate::planets::orbit::presentation::OrbitPresentation>,
    background: Option<uqm_engine::graphics::drawable::ContextFrame>,
    report_context: Option<crate::planets::report::typography::ReportContext>,
    report_resources: crate::planets::report::typography::ReportResources,
}

impl<'a, 'game, 'observer> Site<'a, 'game, 'observer> {
    fn content(&self) -> &uqm_engine::resource::Content {
        self.content
            .as_ref()
            .unwrap_or_else(|| panic!("site content not admitted"))
    }

    pub fn new(
        game: &'a mut Cx<'game>,
        io: &'a mut Io<'observer>,
        star: StarId,
        index: u8,
        in_orbit: bool,
        pickup: &'a mut crate::planet_side::special_effects::PickupContext,
        report_context: Option<crate::planets::report::typography::ReportContext>,
    ) -> Self {
        let content = game.kernel.admitted_content();
        Self {
            #[cfg(test)]
            on_surface_load: None,
            content,
            game,
            io,
            pickup,
            star,
            index,
            in_orbit,
            presentation: None,
            background: None,
            report_resources: report_context
                .as_ref()
                .map_or_else(Default::default, |context| context.resources.clone()),
            report_context,
        }
    }

    pub fn report_typography(
        &self,
    ) -> Option<std::rc::Rc<crate::planets::report::typography::ReportTypography>> {
        self.report_resources.snapshot()
    }

    fn contact(&self) -> (u8, Conversation, &'static CStr) {
        match self.index {
            ILWRATH_DEFINED => (ship::ILWRATH_SHIP, Conversation::Ilwrath, c"text.ruins"),
            TALKING_PET_DEFINED => (ship::UMGAH_SHIP, Conversation::Umgah, c"text.ruins"),
            PKUNK_DEFINED => (ship::PKUNK_SHIP, Conversation::Pkunk, c"text.spindle"),
            SUPOX_DEFINED => (ship::SUPOX_SHIP, Conversation::Supox, c"text.ultron"),
            DRUUGE_DEFINED => (ship::DRUUGE_SHIP, Conversation::Druuge, c"text.sphere"),
            AQUA_HELIX_DEFINED | THRADD_DEFINED => {
                (ship::THRADDASH_SHIP, Conversation::Thradd, c"text.ruins")
            }
            TAALO_PROTECTOR_DEFINED | ORZ_DEFINED => {
                (ship::ORZ_SHIP, Conversation::Orz, c"text.ruins")
            }
            ZOQFOT_DEFINED => (ship::ZOQFOTPIK_SHIP, Conversation::Zoqfotpik, c"text.ruins"),
            BOMB_DEFINED | UTWIG_DEFINED => (ship::UTWIG_SHIP, Conversation::Utwig, c"text.ruins"),
            SUN_DEVICE_DEFINED | MYCON_DEFINED | EGG_CASE0_DEFINED | EGG_CASE1_DEFINED
            | EGG_CASE2_DEFINED => (ship::MYCON_SHIP, Conversation::Mycon, c"text.ruins"),
            MAIDENS_DEFINED | VUX_BEAST_DEFINED | VUX_DEFINED => {
                (ship::VUX_SHIP, Conversation::Vux, c"text.ruins")
            }
            SAMATRA_DEFINED => (
                ship::BLACK_URQUAN_SHIP,
                Conversation::Blackurq,
                c"text.ruins",
            ),
            _ => panic!("generator {} has no race-home contact", self.index),
        }
    }

    fn communicate(&mut self, conversation: Conversation) {
        let game = &mut *self.game;
        let io = &mut *self.io;
        crate::comm::dispatch::init_communication(game, io, conversation);
    }

    fn load_report(&self, system: &mut SolarSys<'_>, strings: &CStr, report: u16) {
        use uqm_engine::{strings::owned_table::LoadedTextTable, world::generation::ReportSlot};
        self.report_resources
            .load(&self.game.kernel.renderer, self.content());
        {
            system.report = ReportSlot::new(
                LoadedTextTable::load(self.content(), strings)
                    .ok()
                    .and_then(|table| table.entry(report)),
            );
        };
    }

    fn load_scene(&self, system: &mut SolarSys<'_>, graphics: &CStr, strings: &CStr, report: u16) {
        use uqm_engine::graphics::drawable::LoadedDrawable;
        use uqm_engine::strings::owned_table::LoadedTextTable;
        use uqm_engine::world::generation::ReportSlot;
        self.report_resources
            .load(&self.game.kernel.renderer, self.content());
        {
            system.frames[1] =
                LoadedDrawable::load(&self.game.kernel.renderer, self.content(), graphics).ok();
            system.report = ReportSlot::new(
                LoadedTextTable::load(self.content(), strings)
                    .ok()
                    .and_then(|table| table.entry(report)),
            );
        };
    }
}

impl Story for Site<'_, '_, '_> {
    fn flag(&self, name: StoryKey) -> u32 {
        self.game.world.flag(name)
    }
    fn set_flag(&mut self, name: StoryKey, value: u32) {
        self.game.world.set_flag(name, value);
    }
    fn word(&self, name: uqm_engine::world::story::StoryWordKey) -> u32 {
        self.game.world.word(name)
    }
    fn set_word(&mut self, name: uqm_engine::world::story::StoryWordKey, value: u32) {
        self.game.world.set_word(name, value);
    }
}
