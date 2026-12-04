//! Navigation for menus whose rows are the same in both art styles.
use super::draw_campaign_menu;
use crate::starbase::MenuPulses;
use crate::ui::menu_state::*;
use uqm_engine::{battle::Cx, input::InputSession, time::counter_abi::ONE_SECOND};

pub(crate) trait Choice: Copy + PartialEq + 'static {
    const BASE: u8;
    const ITEMS: &'static [Self];

    fn art_offset(self) -> i16;

    fn step(self, previous: bool, _flags: u8) -> Self {
        cycle(Self::ITEMS, self, previous)
    }
}

fn cycle<T: Copy + PartialEq>(items: &[T], current: T, previous: bool) -> T {
    let index = items
        .iter()
        .position(|&item| item == current)
        .unwrap_or_else(|| panic!("menu selection must be in its group"));
    let delta = if previous { items.len() - 1 } else { 1 };
    items[(index + delta) % items.len()]
}

pub(crate) fn draw<T: Choice>(cx: &Cx<'_>, choice: T) {
    draw_campaign_menu(cx, T::BASE, choice.art_offset());
}

pub(crate) fn update<T: Choice>(cx: &mut Cx<'_>, input: &InputSession, selection: &mut T) -> bool {
    let keys = MenuPulses::read(input);
    if !keys.previous() && !keys.next() {
        return false;
    }
    let next = selection.step(keys.previous(), cx.world.data.game.glob_flags);
    draw(cx, next);
    *selection = next;
    cx.kernel.input_runtime().sleep(cx, ONE_SECOND / 20);
    true
}

macro_rules! menu {
    ($name:ident, $base:ident, $($item:ident => $frame:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum $name { $($item),+ }
        impl Choice for $name {
            const BASE: u8 = $base;
            const ITEMS: &'static [Self] = &[$(Self::$item),+];
            fn art_offset(self) -> i16 {
                match self { $(Self::$item => i16::from($frame - Self::BASE)),+ }
            }
        }
    };
}

menu!(Outfit, PM_FUEL, Fuel => PM_FUEL, Modules => PM_MODULE,
    Options => PM_OUTFIT_GAME_MENU, Exit => PM_EXIT_OUTFIT);
menu!(Shipyard, PM_CREW, Crew => PM_CREW, Options => PM_SHIPYARD_GAME_MENU,
    Exit => PM_EXIT_SHIPYARD);
menu!(Game, PM_SAVE_GAME, Save => PM_SAVE_GAME, Load => PM_LOAD_GAME,
    Quit => PM_QUIT_GAME, Settings => PM_CHANGE_SETTINGS, Exit => PM_EXIT_GAME_MENU);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Settings {
    Sound(bool),
    Music(bool),
    CombatSpeed(CombatSpeed),
    Captain,
    Flagship,
    Exit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CombatSpeed {
    Off,
    Normal,
    Double,
    Super,
}

impl CombatSpeed {
    pub(crate) fn from_bits(speed: u8) -> Self {
        match speed {
            0 => Self::Off,
            1 => Self::Normal,
            2 => Self::Double,
            _ => Self::Super,
        }
    }
}

impl Choice for Settings {
    const BASE: u8 = PM_SOUND_ON;
    const ITEMS: &'static [Self] = &[
        Self::Sound(true),
        Self::Music(true),
        Self::CombatSpeed(CombatSpeed::Off),
        Self::Captain,
        Self::Flagship,
        Self::Exit,
    ];

    fn art_offset(self) -> i16 {
        let frame = match self {
            Self::Sound(true) => PM_SOUND_ON,
            Self::Sound(false) => PM_SOUND_OFF,
            Self::Music(true) => PM_MUSIC_ON,
            Self::Music(false) => PM_MUSIC_OFF,
            Self::CombatSpeed(CombatSpeed::Off) => PM_CYBORG_OFF,
            Self::CombatSpeed(CombatSpeed::Normal) => PM_CYBORG_NORMAL,
            Self::CombatSpeed(CombatSpeed::Double) => PM_CYBORG_DOUBLE,
            Self::CombatSpeed(CombatSpeed::Super) => PM_CYBORG_SUPER,
            Self::Captain => PM_CHANGE_CAPTAIN,
            Self::Flagship => PM_CHANGE_SHIP,
            Self::Exit => PM_EXIT_SETTINGS,
        };
        i16::from(frame - Self::BASE)
    }

    fn step(self, previous: bool, flags: u8) -> Self {
        use uqm_engine::world::{MUSIC_DISABLED, SOUND_DISABLED};
        let row = match self {
            Self::Sound(_) => Self::Sound(true),
            Self::Music(_) => Self::Music(true),
            Self::CombatSpeed(_) => Self::CombatSpeed(CombatSpeed::Off),
            other => other,
        };
        match cycle(Self::ITEMS, row, previous) {
            Self::Sound(_) => Self::Sound(flags & SOUND_DISABLED == 0),
            Self::Music(_) => Self::Music(flags & MUSIC_DISABLED == 0),
            Self::CombatSpeed(_) => Self::CombatSpeed(CombatSpeed::from_bits((flags & 0xc0) >> 6)),
            other => other,
        }
    }
}
