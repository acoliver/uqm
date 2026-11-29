//! Equipment statistics drawn through retained campaign resources.
use super::*;
use crate::starbase::ids;
use crate::starbase::sis_modules as equipment;
use crate::starbase::sis_modules::ModuleType;
use std::ffi::CString;
use uqm_engine::graphics::{
    drawable::ContextFrame, font::FontLease, geometry::Extent, geometry::Point, geometry::Rect,
    geometry::TextAlign,
};
use uqm_engine::time::counter_abi::ONE_SECOND;

fn weapon_name(kernel: &Kernel, module: u8) -> CString {
    let offset = match ModuleType::from_u8(module) {
        Some(ModuleType::GunWeapon) => 8,
        Some(ModuleType::BlasterWeapon) => 9,
        Some(ModuleType::CannonWeapon) => 10,
        Some(
            ModuleType::BombModule0
            | ModuleType::BombModule1
            | ModuleType::BombModule2
            | ModuleType::BombModule3
            | ModuleType::BombModule4
            | ModuleType::BombModule5,
        ) => 11,
        _ => 12,
    };
    let mut bytes = kernel
        .game_text((ids::FLAGSHIP_STRING_BASE + offset) as usize)
        .to_bytes()
        .to_vec();
    bytes.truncate(7);
    bytes.resize(7, b' ');
    CString::new(bytes).unwrap_or_else(|error| panic!("invalid equipment label: {error}"))
}

fn numbers(stats: &crate::ui::flagship_stats::Stats) -> [CString; 4] {
    let energy = ((100 * ONE_SECOND * u32::from(stats.energy_regen)
        / ((1 + u32::from(stats.energy_wait)) * (ONE_SECOND / 24)))
        + 5)
        / 10;
    [
        format!("{:>4}", i32::from(stats.thrust) * 4),
        format!("{:>4}", 1 + 17 - i32::from(stats.turn_wait)),
        format!("{:>2}.{}", energy / 10, energy % 10),
        format!("{:>4}", stats.fuel / equipment::FUEL_TANK_SCALE),
    ]
    .map(|value| {
        CString::new(value).unwrap_or_else(|error| panic!("invalid equipment statistic: {error}"))
    })
}

fn column(
    context: &ContextLease,
    font: &FontLease,
    position: (i16, i16, i16),
    align: TextAlign,
    labels: [&CStr; 4],
) {
    let (x, top, leading) = position;
    for (row, text) in labels.into_iter().enumerate() {
        context.draw_text(
            font,
            text.to_bytes(),
            Point {
                x,
                y: top + leading * row as i16,
            },
            align,
            rgb15(0, 0, 0),
        );
    }
}

pub fn draw_flagship_stats(kernel: &Kernel, world: &World, dimensions: (i32, i32)) {
    let state = &world.data.flagship;
    let stats = crate::ui::flagship_stats::calculate(state);
    let context = ContextLease::require(&kernel.renderer, kernel.space_context);
    let font = kernel
        .battle_font()
        .unwrap_or_else(|| panic!("equipment display requires its font"));
    let gradient = ContextFrame::retain(&kernel.renderer, kernel.font_grad_frame);
    let leading = font.leading();
    let rect = Rect {
        corner: Point {
            x: 0,
            y: (dimensions.1 - 13 - 4 * i32::from(leading)) as i16,
        },
        extent: Extent {
            width: (dimensions.0 - 78) as i16,
            height: 4 * leading,
        },
    };
    let top = rect.corner.y + leading;
    let leading = leading - 3;
    let label_x = rect.extent.width / 6;
    let weapons = [15, 14, 13, 0].map(|slot| weapon_name(kernel, state.module_slots[slot]));
    let values = numbers(&stats);
    context.with_text_state(|| {
        context.set_font(&font);
        context.with_font_effect(None, || {
            context.fill_rectangle(rgb15(0, 0, 0), rect);
            context.with_font_effect(Some(&gradient.indexed_frame(4)), || {
                column(
                    &context,
                    &font,
                    (label_x, top, leading),
                    TextAlign::Right,
                    std::array::from_fn(|row| {
                        kernel.game_text(ids::FLAGSHIP_STRING_BASE as usize + row)
                    }),
                );
                column(
                    &context,
                    &font,
                    (label_x + 5, top, leading),
                    TextAlign::Left,
                    weapons.each_ref().map(|text| text.as_c_str()),
                );
            });
            context.with_font_effect(Some(&gradient.indexed_frame(5)), || {
                column(
                    &context,
                    &font,
                    (rect.extent.width - 25, top, leading),
                    TextAlign::Right,
                    std::array::from_fn(|row| {
                        kernel.game_text(ids::FLAGSHIP_STRING_BASE as usize + row + 4)
                    }),
                );
                column(
                    &context,
                    &font,
                    (rect.extent.width - 2, top, leading),
                    TextAlign::Right,
                    values.each_ref().map(|text| text.as_c_str()),
                );
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equipment_text_preserves_legacy_padding_and_tenths() {
        let state = uqm_engine::Game::new().world.data.flagship;
        let stats = crate::ui::flagship_stats::calculate(&state);
        assert_eq!(
            numbers(&stats).map(|text| text.to_bytes().to_vec()),
            [
                b"  40".to_vec(),
                b"   1".to_vec(),
                b" 2.2".to_vec(),
                b"  10".to_vec()
            ]
        );
        let mut kernel = Kernel::new();
        let mut strings = vec![b"\0".to_vec(); ids::FLAGSHIP_STRING_BASE as usize + 13];
        for (offset, label) in [
            (8, b"GUN\0".as_slice()),
            (9, b"BLASTER!\0".as_slice()),
            (10, b"CANNON\0".as_slice()),
            (11, b"BOMB\0".as_slice()),
            (12, b"\0".as_slice()),
        ] {
            strings[ids::FLAGSHIP_STRING_BASE as usize + offset] = label.to_vec();
        }
        kernel.install_game_text(uqm_engine::strings::owned_table::LoadedTextTable::fixture(
            strings,
        ));
        for (module, label) in [
            (ModuleType::GunWeapon as u32, c"GUN    "),
            (ModuleType::BlasterWeapon as u32, c"BLASTER"),
            (ModuleType::CannonWeapon as u32, c"CANNON "),
            (ModuleType::BombModule0 as u32, c"BOMB   "),
            (ModuleType::BombModule5 as u32, c"BOMB   "),
            (0, c"       "),
        ] {
            assert_eq!(weapon_name(&kernel, module as u8), label.to_owned());
        }
    }
}
