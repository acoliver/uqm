//! Outfit installation, fuel transactions and menu callbacks, ported from outfit.c.
use super::menu::choice::{self, Outfit};
use super::session::{draw_piece, MenuAssets};
use crate::starbase::ids::{self, LANDER_WIDTH, LANDER_X, LANDER_Y};
use crate::starbase::module_chooser::{SlotKind, LAST_PURCHASE_MODULE};
use crate::starbase::module_guard;
use crate::starbase::sis_modules::ModuleType;
use crate::starbase::MenuPulses;
use crate::ui::sis;
use sis::{
    clear_flash, clear_sis_rect, delta_sis_gauges, draw_campaign_message, draw_flagship_name,
    draw_flagship_stats, draw_title, highlight_rect, set_menu_flash,
};
use uqm_engine::graphics::{
    context::ContextLease, drawable::ContextFrame, drawable::FrameId, drawable::LoadedDrawable,
    geometry::Color, geometry::Extent, geometry::Point, geometry::Rect, geometry::TextAlign,
    intersection::Stamp,
};
use uqm_engine::observe::Io;
use uqm_engine::state::game_state_keys::get_game_state;
use uqm_engine::time::counter_abi::ONE_SECOND;
use uqm_engine::world::activity::activity_flags;
use uqm_engine::World;
use uqm_engine::{battle::Cx, input::InputSession, StoryKey};

use super::outfit_state::{apply_piece, can_install, EMPTY_SLOT};
const LANDER_DISASTERS: [crate::planet_side::hazards::HazardKind; 4] = [
    crate::planet_side::hazards::HazardKind::Earthquake,
    crate::planet_side::hazards::HazardKind::Biological,
    crate::planet_side::hazards::HazardKind::Lightning,
    crate::planet_side::hazards::HazardKind::Lava,
];
const SOUND_ARROWS: u16 = 0x0f;
const SOUND_SELECT: u16 = 1 << 4;
const SOUND_CANCEL: u16 = 1 << 5;
const SOUND_FUEL: u16 = (1 << 0) | (1 << 1) | (1 << 7) | (1 << 8);

use super::rgb15;
const BLACK: Color = rgb15(0, 0, 0);

fn draw_module_strings(cx: &mut Cx<'_>, menu: &mut OutfitSession, module: u8) {
    let status = ContextLease::require(&cx.kernel.renderer, cx.kernel.status_context);
    let mut r = status.clip_rect();
    let mut s = Stamp {
        origin: Point {
            x: (4 + cx.screen_dimensions().0 - ids::STATUS_WIDTH - ids::SAFE_X as i32) as i16
                - r.corner.x,
            y: (ids::SIS_ORG_Y + cx.screen_dimensions().1
                - ids::SAFE_Y as i32 * 2
                - 13
                - ids::RADAR_HEIGHT) as i16
                - r.corner.y,
        },
        frame: uqm_engine::graphics::drawable::FrameId::NULL,
    };
    r.corner.x = s.origin.x - 1;
    r.corner.y = s.origin.y - 11;
    r.extent.width = ids::RADAR_WIDTH as i16 + 2;
    r.extent.height = 11;
    let batch = status.batch();
    status.fill_rectangle(rgb15(0x0a, 0x0a, 0x0a), r);
    if module >= EMPTY_SLOT {
        r.corner = s.origin;
        r.extent.width = ids::RADAR_WIDTH as i16;
        r.extent.height = ids::RADAR_HEIGHT as i16;
        status.fill_rectangle(BLACK, r);
    } else if !menu.assets.art().is_null() {
        s.frame = menu.assets.art().at(module as u16);
        status.stamp_frame(s.frame, s.origin);
        let buffer = format!(
            "{}",
            cx.world.data.game.module_cost[module as usize] as u32
                * module_guard::MODULE_COST_SCALE
        );
        status.replace_font(cx.kernel.tiny_font_lease());
        status.set_foreground(rgb15(0, 0x1f, 0));
        super::session::text(
            &status,
            &buffer,
            Point {
                x: s.origin.x + ids::RADAR_WIDTH as i16 - 2,
                y: s.origin.y + ids::RADAR_HEIGHT as i16 - 2,
            },
            TextAlign::Right,
        );
    }
    drop(batch);
}

/// The flagship pieces' view: the space context.
fn space_graphics(cx: &Cx<'_>) -> crate::starbase::graphics::Graphics {
    let space = ContextLease::require(&cx.kernel.renderer, cx.kernel.space_context);
    crate::starbase::graphics::Graphics::new(cx.kernel, cx.screen_dimensions(), &space)
}

/// Draw the landers through the space context.
fn display_landers(cx: &mut Cx<'_>, menu: &mut OutfitSession) {
    let space = ContextLease::require(&cx.kernel.renderer, cx.kernel.space_context);
    let mut s = Stamp {
        origin: Point { x: 0, y: 0 },
        frame: menu.assets.modules(),
    };
    if get_game_state(cx.world, StoryKey::CHMMR_BOMB_STATE) == 3 {
        s.frame = s.frame.relative(-1);
        space.stamp_frame(s.frame, s.origin);
    } else {
        s.origin = Point {
            x: LANDER_X,
            y: LANDER_Y,
        };
        let mut i = 0;
        while i < cx.world.data.flagship.num_landers as u16 {
            space.stamp_frame(s.frame, s.origin);
            s.origin.x += LANDER_WIDTH;
            i += 1;
        }
        space.set_foreground(BLACK);
        let lander = ContextFrame::retain(&cx.kernel.renderer, s.frame);
        while i < ids::MAX_LANDERS as u16 {
            space.draw_filled_stamp(&lander, s.origin, BLACK);
            s.origin.x += LANDER_WIDTH;
            i += 1;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fitting {
    Slot(SlotKind),
    Offer(ModuleType),
}

impl Fitting {
    fn kind(self) -> SlotKind {
        match self {
            Self::Slot(kind) => kind,
            Self::Offer(piece) => SlotKind::holding(piece),
        }
    }
}

fn slot_piece(world: &World, kind: SlotKind, item: i16) -> u8 {
    let flagship = &world.data.flagship;
    match kind {
        SlotKind::Lander if item < i16::from(flagship.num_landers) => {
            ModuleType::PlanetLander as u8
        }
        SlotKind::Lander => kind.empty_piece(),
        SlotKind::Drive => flagship.drive_slots[item as usize],
        SlotKind::Jet => flagship.jet_slots[item as usize],
        SlotKind::Module => flagship.module_slots[item as usize],
    }
}

fn init_flash(cx: &mut Cx<'_>, menu: &mut OutfitSession, piece: u8) {
    menu.flash_rect = menu.fitting.kind().flash_rect(menu.delta_item);
    draw_module_strings(cx, menu, piece);
    if matches!(menu.fitting, Fitting::Offer(_)) {
        set_menu_flash(cx.kernel, cx.screen_dimensions(), true);
    } else {
        let space = ContextLease::require(&cx.kernel.renderer, cx.kernel.space_context);
        highlight_rect(cx.kernel, &space, menu.flash_rect);
    }
}

fn finish_module_transaction(
    cx: &mut Cx<'_>,
    menu: &mut OutfitSession,
    input: &InputSession,
    new_piece: u8,
    old_piece: u8,
    cost: i32,
) {
    delta_sis_gauges(
        cx.kernel,
        cx.world,
        sis::UNDEFINED_DELTA,
        sis::UNDEFINED_DELTA,
        cost,
    );
    if menu.fitting.kind() == SlotKind::Lander {
        display_landers(cx, menu);
    } else {
        draw_piece(
            &space_graphics(cx),
            &cx.world.data.flagship,
            menu.assets.modules(),
            new_piece as u16,
            menu.delta_item as u16,
            false,
        );
        if new_piece > ModuleType::TurningJets as u8 && old_piece > ModuleType::TurningJets as u8 {
            sis::capacity::draw_fuel_bars(
                &uqm_engine::graphics::context::ContextLease::require(
                    &cx.kernel.renderer,
                    cx.kernel.space_context,
                ),
                &cx.world.data.flagship,
            );
        }
        if input.preferences().fonts == crate::ui::settings::OPT_PC {
            draw_flagship_stats(cx.kernel, cx.world, cx.screen_dimensions());
        }
    }
}

fn do_install_module(cx: &mut Cx<'_>, menu: &mut OutfitSession, input: &InputSession) -> bool {
    if cx.world.activity() & activity_flags::CHECK_ABORT != 0 {
        menu.page = OutfitPage::Main;
        return true;
    }
    let keys = MenuPulses::read(input);
    input.set_menu_sounds(SOUND_ARROWS, SOUND_SELECT);
    let old_piece = slot_piece(cx.world, menu.fitting.kind(), menu.delta_item);
    if !menu.initialized {
        menu.initialized = true;
        menu.page = OutfitPage::Install;
        clear_sis_rect(
            cx.kernel,
            cx.world,
            cx.screen_dimensions(),
            sis::CLEAR_RADAR,
        );
        clear_flash(cx.kernel);
        init_flash(cx, menu, old_piece);
    } else if keys.select {
        select_fitting(cx, menu, input, old_piece);
    } else if keys.cancel {
        cancel_fitting(cx, menu);
    } else if keys.previous() || keys.next() {
        move_fitting(cx, menu, keys);
    }
    true
}

fn select_fitting(cx: &mut Cx<'_>, menu: &mut OutfitSession, input: &InputSession, old_piece: u8) {
    let kind = menu.fitting.kind();
    let new_piece = match menu.fitting {
        Fitting::Slot(kind) => kind.empty_piece(),
        Fitting::Offer(piece) => piece as u8,
    };
    if !can_install(cx.world, menu.delta_item as usize, new_piece) {
        crate::ui::settings::play_menu_failure(cx.kernel, cx.world);
        return;
    }
    clear_flash(cx.kernel);
    if new_piece >= EMPTY_SLOT && old_piece >= EMPTY_SLOT {
        let offer = kind.first_offer();
        menu.fitting = Fitting::Offer(offer);
        init_flash(cx, menu, offer as u8);
        return;
    }
    let cost = apply_piece(cx.world, menu.delta_item, new_piece, old_piece);
    finish_module_transaction(cx, menu, input, new_piece, old_piece, cost);
    menu.fitting = Fitting::Slot(kind);
    init_flash(cx, menu, new_piece);
}

fn cancel_fitting(cx: &mut Cx<'_>, menu: &mut OutfitSession) {
    clear_flash(cx.kernel);
    if let Fitting::Offer(piece) = menu.fitting {
        let kind = SlotKind::holding(piece);
        menu.fitting = Fitting::Slot(kind);
        init_flash(cx, menu, kind.empty_piece());
    } else {
        let size = cx.screen_dimensions();
        menu.choice = Outfit::Modules;
        choice::draw(cx, menu.choice);
        set_menu_flash(cx.kernel, size, false);
        menu.page = OutfitPage::Main;
        clear_sis_rect(cx.kernel, cx.world, size, sis::DRAW_DISPLAY);
    }
}

fn move_fitting(cx: &mut Cx<'_>, menu: &mut OutfitSession, keys: MenuPulses) {
    match menu.fitting {
        Fitting::Slot(kind) => move_slot(cx, menu, kind, keys),
        Fitting::Offer(old) => {
            let new = next_offer(cx.world, old, menu.delta_item, keys.previous());
            if new != old {
                menu.fitting = Fitting::Offer(new);
                cx.kernel.sis_highlight.pre_update_flash_rect();
                draw_module_strings(cx, menu, new as u8);
                cx.kernel.sis_highlight.post_update_flash_rect();
            }
        }
    }
}

fn move_slot(cx: &mut Cx<'_>, menu: &mut OutfitSession, kind: SlotKind, keys: MenuPulses) {
    let bomb = cx.world.story_state(StoryKey::CHMMR_BOMB_STATE) == 3;
    let (next, item) = if keys.up || keys.down {
        let next = kind.turn(keys.up, bomb);
        (next, next.range(bomb).0)
    } else {
        (
            kind,
            step_item(menu.delta_item, kind.range(bomb), keys.previous()),
        )
    };
    if kind == next && menu.delta_item == item {
        return;
    }
    let piece = slot_piece(cx.world, next, item);
    menu.delta_item = item;
    menu.fitting = Fitting::Slot(next);
    if next != kind {
        init_flash(cx, menu, piece);
    } else {
        menu.flash_rect = next.flash_rect(item);
        draw_module_strings(cx, menu, piece);
        let space = ContextLease::require(&cx.kernel.renderer, cx.kernel.space_context);
        highlight_rect(cx.kernel, &space, menu.flash_rect);
    }
}

fn step_item(item: i16, (first, last): (i16, i16), previous: bool) -> i16 {
    match previous {
        true if item == first => last,
        false if item == last => first,
        true => item - 1,
        false => item + 1,
    }
}

fn next_offer(world: &World, old: ModuleType, slot: i16, previous: bool) -> ModuleType {
    if SlotKind::holding(old) != SlotKind::Module {
        return old;
    }
    let first = ModuleType::CrewPod as i16;
    let last = LAST_PURCHASE_MODULE as i16;
    let mut item = old as i16;
    for _ in first..=last {
        item = step_item(item, (first, last), previous);
        let weapon =
            (ModuleType::GunWeapon as i16..=ModuleType::CannonWeapon as i16).contains(&item);
        if world.data.game.module_cost[item as usize] != 0 && !(weapon && (1..13).contains(&slot)) {
            return ModuleType::from_u8(item as u8).unwrap_or_else(|| panic!("purchasable module"));
        }
    }
    old
}

fn change_fuel_quantity(cx: &mut Cx<'_>, input: &InputSession) {
    let highlight = cx.kernel.sis_highlight.clone();
    let Some(key) = crate::starbase::FuelKey::from_pulses(crate::starbase::MenuPulses::read(input))
    else {
        return;
    };
    let flagship = &cx.world.data.flagship;
    let change = crate::starbase::change_fuel_quantity(
        crate::starbase::FuelRuState {
            fuel_on_board: flagship.fuel_on_board,
            res_units: flagship.res_units,
        },
        sis::capacity::fuel_capacity(flagship),
        cx.world.data.game.fuel_cost,
        key,
    )
    .unwrap_or_else(|error| panic!("outfit fuel transaction: {error}"));
    if let crate::starbase::FuelChange::Apply(delta) = change {
        {
            highlight.pre_update_flash_rect();
            delta_sis_gauges(cx.kernel, cx.world, 0, delta.fuel, delta.res_units);
            highlight.post_update_flash_rect();
        };
        sis::capacity::draw_fuel_bars(
            &uqm_engine::graphics::context::ContextLease::require(
                &cx.kernel.renderer,
                cx.kernel.space_context,
            ),
            &cx.world.data.flagship,
        );
    } else {
        crate::ui::settings::play_menu_failure(cx.kernel, cx.world);
    }
    let status = ContextLease::require(&cx.kernel.renderer, cx.kernel.status_context);
    highlight_rect(cx.kernel, &status, sis::gauges::gauge_rect(false));
}

fn on_naming_done(kernel: &uqm_engine::Kernel, world: &uqm_engine::World, width: i32) {
    sis::gauges::draw_flagship_name(kernel, world, width, false);
}

fn exit_outfit(kernel: &mut uqm_engine::Kernel, menu: &mut OutfitSession) -> bool {
    menu.assets.art = None;
    menu.assets.modules = None;
    kernel.naming_callback = None;
    false
}

/// Process an Outfit input frame, retaining installation state in `OutfitSession`.
///
fn initialize_outfit(cx: &mut Cx<'_>, menu: &mut OutfitSession, input: &InputSession) {
    let size = cx.screen_dimensions();
    menu.page = OutfitPage::Main;
    menu.initialized = true;
    cx.kernel.naming_callback = Some(on_naming_done);
    let load = |key| LoadedDrawable::load(&cx.kernel.renderer, &cx.kernel.content(), key);
    menu.assets.art = load(c"graphics.modulesmenu").ok();
    menu.assets.music =
        uqm_engine::sound::resource_types::LoadedMusic::load(&cx.kernel.content(), c"music.outfit")
            .ok();
    menu.choice = Outfit::Fuel;
    menu.assets.modules = load(c"graphics.outfitmodules").ok();
    let background = load(c"graphics.outfit")
        .unwrap_or_else(|error| panic!("outfit background missing: {error}"));
    let mut s = Stamp {
        origin: Point { x: 0, y: 0 },
        frame: background
            .lease()
            .frame(0)
            .unwrap_or_else(|| panic!("outfit background has no frame")),
    };
    // Entered from the starbase menu, which draws through the screen context.
    let screen = ContextLease::require(&cx.kernel.renderer, cx.kernel.screen_context);
    screen.transition_source(None);
    let batch = screen.batch();

    crate::ui::border::draw_sis_frame(cx.kernel, cx.world, size);
    let message = cx
        .kernel
        .game_text((ids::STARBASE_STRING_BASE + 2) as usize);
    let title = cx.kernel.game_text(ids::STARBASE_STRING_BASE as usize);
    draw_campaign_message(cx.kernel, cx.world, size.0, Some(message));
    draw_title(cx.kernel, size.0, title);
    let space = ContextLease::require(&cx.kernel.renderer, cx.kernel.space_context);
    space.stamp_frame(s.frame, s.origin);
    drop(background);
    draw_installed_modules(cx, menu.assets.modules());
    sis::capacity::draw_fuel_bars(&space, &cx.world.data.flagship);
    display_landers(cx, menu);
    if cx.world.story_state(StoryKey::CHMMR_BOMB_STATE) < 3 {
        let shields = cx.world.story_state(StoryKey::LANDER_SHIELDS);
        s.frame = menu.assets.modules().at(menu.assets.modules().count() - 5);
        for (index, disaster) in LANDER_DISASTERS.into_iter().enumerate() {
            if index != 0 {
                s.frame = s.frame.relative(1);
            }
            if shields & u32::from(disaster.shield_bit()) != 0 {
                space.stamp_frame(s.frame, s.origin);
            }
        }
    }
    {
        choice::draw(cx, menu.choice);
        draw_flagship_name(cx.kernel, cx.world, size.0, false);
    };
    if input.preferences().fonts == crate::ui::settings::OPT_PC {
        draw_flagship_stats(cx.kernel, cx.world, size);
    }
    {
        screen.transition(input, None);
        crate::ui::settings::play_loaded_music(cx.world, menu.assets.music.as_ref(), 1, 1);
        drop(batch);
        set_menu_flash(cx.kernel, size, false);
    };
    let fuel = &mut cx.world.data.flagship.fuel_on_board;
    *fuel = crate::starbase::round_fuel_on_outfit_entry(*fuel)
        .unwrap_or_else(|error| panic!("outfit entry: {error}"));
}

fn do_outfit(
    cx: &mut Cx<'_>,
    menu: &mut OutfitSession,
    input: &InputSession,
    io: &mut Io<'_>,
    services: &super::MenuServices,
) -> bool {
    if cx.world.activity() & activity_flags::CHECK_ABORT != 0 {
        return exit_outfit(cx.kernel, menu);
    }
    if !menu.initialized {
        initialize_outfit(cx, menu, input);
        return true;
    }
    let keys = MenuPulses::read(input);
    let size = cx.screen_dimensions();
    if matches!(menu.page, OutfitPage::Fuel) {
        if keys.select || keys.cancel {
            menu.page = OutfitPage::Main;
            set_menu_flash(cx.kernel, size, false);
        } else {
            input.set_menu_sounds(SOUND_FUEL, SOUND_SELECT | SOUND_CANCEL);
            change_fuel_quantity(cx, input);
            cx.kernel.input_runtime().sleep(cx, ONE_SECOND / 30);
        }
    } else if keys.cancel || (keys.select && menu.choice == Outfit::Exit) {
        return exit_outfit(cx.kernel, menu);
    } else if keys.select {
        return select_outfit_item(cx, menu, input, io, services);
    } else {
        input.set_menu_sounds(SOUND_ARROWS, SOUND_SELECT);
        choice::update(cx, input, &mut menu.choice);
    }
    true
}

fn select_outfit_item(
    cx: &mut Cx<'_>,
    menu: &mut OutfitSession,
    input: &InputSession,
    io: &mut Io<'_>,
    services: &super::MenuServices,
) -> bool {
    match menu.choice {
        Outfit::Fuel => {
            menu.page = OutfitPage::Fuel;
            let status = ContextLease::require(&cx.kernel.renderer, cx.kernel.status_context);
            highlight_rect(cx.kernel, &status, sis::gauges::gauge_rect(false));
        }
        Outfit::Modules => {
            menu.fitting = Fitting::Slot(SlotKind::Module);
            menu.delta_item = SlotKind::Module
                .range(cx.world.story_state(StoryKey::CHMMR_BOMB_STATE) == 3)
                .0;
            menu.initialized = false;
            do_install_module(cx, menu, input);
        }
        Outfit::Options => {
            if !(services.game_options)(cx, io).resumes() {
                return exit_outfit(cx.kernel, menu);
            }
            choice::draw(cx, menu.choice);
            set_menu_flash(cx.kernel, cx.screen_dimensions(), false);
        }
        Outfit::Exit => return exit_outfit(cx.kernel, menu),
    }
    true
}

#[derive(Default)]
enum OutfitPage {
    #[default]
    Main,
    Fuel,
    Install,
}
struct OutfitSession {
    initialized: bool,
    choice: Outfit,
    fitting: Fitting,
    delta_item: i16,
    flash_rect: Rect,
    assets: MenuAssets,
    page: OutfitPage,
}
impl Default for OutfitSession {
    fn default() -> Self {
        Self {
            initialized: false,
            choice: Outfit::Fuel,
            fitting: Fitting::Slot(SlotKind::Module),
            delta_item: 0,
            flash_rect: Rect {
                corner: Point { x: 0, y: 0 },
                extent: Extent {
                    width: 0,
                    height: 0,
                },
            },
            assets: MenuAssets::default(),
            page: OutfitPage::Main,
        }
    }
}
pub fn run(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    services: &super::MenuServices,
) -> Option<uqm_engine::sound::resource_types::LoadedMusic> {
    let runtime = cx.kernel.input_runtime();
    let input = runtime.input();
    let mut menu = OutfitSession::default();
    cx.run_input(io, true, |cx, io| match menu.page {
        OutfitPage::Main | OutfitPage::Fuel => do_outfit(cx, &mut menu, input, io, services),
        OutfitPage::Install => do_install_module(cx, &mut menu, input),
    });
    cx.kernel.naming_callback = None;
    menu.assets.music.take()
}

fn draw_installed_modules(cx: &Cx<'_>, module_frame: FrameId) {
    let slots = cx.world.data.flagship;
    for pieces in [
        slots.drive_slots.as_slice(),
        slots.jet_slots.as_slice(),
        slots.module_slots.as_slice(),
    ] {
        for (slot, &piece) in pieces.iter().enumerate() {
            if piece < EMPTY_SLOT {
                draw_piece(
                    &space_graphics(cx),
                    &cx.world.data.flagship,
                    module_frame,
                    piece as u16,
                    slot as u16,
                    false,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uqm_engine::{
        graphics::drawable::ContextFrame, input::frames::*, state::game_state::StoryState,
    };

    #[test]
    #[serial_test::serial]
    fn outfit_fuel_pulses_respect_room_balance_and_empty_tank() {
        if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
            module_path!(),
            "::outfit_fuel_pulses_respect_room_balance_and_empty_tank"
        )) {
            return;
        }
        let mut game = crate::test_support::native_game();
        let display =
            uqm_engine::test_support::campaign_display::CampaignDisplay::install(&mut game)
                .unwrap();
        game.kernel.space_context = game.kernel.status_context;
        game.kernel.screen_context = game.kernel.status_context;
        ContextLease::require(&game.kernel.renderer, game.kernel.status_context).set_frame(
            ContextFrame::retain(&game.kernel.renderer, game.kernel.screen),
        );
        game.kernel
            .set_status_message_mode(sis::status::StatusMessageMode::ResUnits as u32);
        game.world.story = Some(StoryState::new());
        game.world.data.game.fuel_cost = 20;
        let flagship = &mut game.world.data.flagship;
        flagship
            .module_slots
            .fill(crate::starbase::sis_modules::EMPTY_MODULE_SLOT);
        flagship.fuel_on_board = 900;
        flagship.res_units = 20;
        let input = InputSession::default();
        let mut battle = uqm_engine::battle::Battle::new();
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        for (key, fuel, ru) in [
            (KEY_MENU_PAGE_UP, 1000, 0),
            (KEY_MENU_UP, 1000, 0),
            (KEY_MENU_PAGE_DOWN, 0, 200),
            (KEY_MENU_DOWN, 0, 200),
        ] {
            input.clear_menu_state();
            let mut pressed = InputState::default();
            pressed.menu[key as usize] = 1;
            input.advance(pressed, pressed, 1);
            change_fuel_quantity(&mut cx, &input);
            let actual = &cx.world.data.flagship;
            assert_eq!((actual.fuel_on_board, actual.res_units), (fuel, ru));
        }
        display.finish(game);
    }
}
