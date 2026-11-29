use super::super::{planet_mass, scan_value};
use super::*;
use crate::starbase::gfx::{Align, Point, TextDraw};
use uqm_engine::graphics::{drawable::DrawableLease, font::FontLease};

pub(super) fn text(g: &Graphics, x: i16, y: i16, align: Align, text: String) {
    g.draw_text(&TextDraw {
        baseline: Point { x, y },
        align,
        text,
    });
}

fn title(solar: &SolarSystem, g: &Graphics) -> String {
    if let Some(index) = solar.named_body_index() {
        return g.game_string(i32::from(index));
    }
    let world_type = solar.sys.descriptor(solar.require_body()).data_index & !0x80;
    if world_type >= 50 {
        g.game_string(305 + 4 + 51)
    } else {
        format!(
            "{} {}",
            g.game_string(305 + 4 + i32::from(world_type)),
            g.game_string(305 + 4 + 50)
        )
    }
}

fn pc_value(g: &Graphics, planet: &ContextLease, x: i16, y: i16, label: i32, value: String) {
    let title = g.game_string(486 + label);
    g.set_fg_color(Rgba::rgb15(0, 0, 21));
    text(g, x, y, Align::Left, title.clone());
    let string = CString::new(title).unwrap_or_else(|_| panic!("a game string has no NUL byte"));
    let measured = planet
        .font_lease()
        .unwrap_or_else(|| panic!("scan label font is not selected"))
        .measure(
            string.to_bytes(),
            uqm_engine::graphics::geometry::Point { x, y },
            uqm_engine::graphics::geometry::TextAlign::Left,
            u16::MAX,
        );
    g.set_fg_color(Rgba::rgb15(15, 0, 25));
    text(g, x + measured.rect.extent.width, y, Align::Left, value);
}

pub(super) fn coarse(cx: &mut Cx<'_>, solar: &SolarSystem, planet: &ContextLease, style: i32) {
    let g = Graphics::new(cx.kernel, cx.screen_dimensions(), planet);
    let micro = FontLease::retain(
        &cx.kernel.renderer,
        cx.kernel
            .micro_font
            .unwrap_or_else(|| panic!("scan micro font is not loaded")),
    );
    if style == 2 {
        let tiny = FontLease::retain(
            &cx.kernel.renderer,
            cx.kernel
                .tiny_font
                .unwrap_or_else(|| panic!("scan tiny font is not loaded")),
        );
        pc(solar, &g, planet, &micro, &tiny);
    } else {
        let junk = cx
            .kernel
            .solar_presentation
            .assets
            .as_ref()
            .unwrap_or_else(|| panic!("interplanetary resources are not loaded"))
            .junk
            .lease();
        three_do(solar, &g, planet, &micro, &junk);
    }
}

fn pc(
    solar: &SolarSystem,
    g: &Graphics,
    planet: &ContextLease,
    micro: &FontLease,
    tiny: &FontLease,
) {
    let info = solar.sys.info.planet_info;
    let map_width = width(g.screen_size().0);
    let gas_giant = solar.sys.planet_definition(solar.require_body()).type_ & 3 == 2;
    g.set_fg_color(Rgba::rgb15(0, 0, 21));
    planet.set_font(micro);
    text(g, map_width >> 1, 13, Align::Center, title(solar, g));
    planet.set_font(tiny);
    let orbit = (i64::from(info.planet_to_sun_dist) * 100 + 256) / 512;
    pc_value(g, planet, 5, 40, 0, scan_value(orbit, &g.game_string(487)));
    let atmosphere = if info.atmo_density == u16::MAX {
        g.game_string(489)
    } else if info.atmo_density == 0 {
        g.game_string(490)
    } else {
        scan_value(
            (i64::from(info.atmo_density) * 100 + 25) / 50,
            &g.game_string(491),
        )
    };
    pc_value(g, planet, 5, 54, 2, atmosphere);
    pc_value(g, planet, 5, 68, 6, format!("{}° c", info.temperature));
    pc_value(
        g,
        planet,
        5,
        82,
        7,
        pc_class(g, info.atmo_density == 0, info.weather),
    );
    pc_value(g, planet, 5, 96, 10, pc_class(g, gas_giant, info.tectonics));
    let right = map_width - 75;
    pc_value(
        g,
        planet,
        right,
        40,
        11,
        scan_value(
            i64::from(planet_mass(info.planet_radius, info.planet_density)),
            &g.game_string(498),
        ),
    );
    pc_value(
        g,
        planet,
        right,
        54,
        13,
        scan_value(i64::from(info.planet_radius), &g.game_string(498)),
    );
    pc_value(
        g,
        planet,
        right,
        68,
        14,
        scan_value(i64::from(info.gravity.max(1)), &g.game_string(501)),
    );
    pc_value(
        g,
        planet,
        right,
        82,
        16,
        scan_value(
            i64::from(info.rotation_period) * 10 / 24,
            &g.game_string(503),
        ),
    );
    pc_value(
        g,
        planet,
        right,
        96,
        18,
        format!("{}°", i32::from(info.axial_tilt).abs()),
    );
}

fn three_do(
    solar: &SolarSystem,
    g: &Graphics,
    planet: &ContextLease,
    micro: &FontLease,
    junk: &DrawableLease,
) {
    let info = solar.sys.info.planet_info;
    let map_width = width(g.screen_size().0);
    let gas_giant = solar.sys.planet_definition(solar.require_body()).type_ & 3 == 2;
    g.set_fg_color(Rgba::rgb15(15, 0, 25));
    planet.set_font(micro);
    text(g, map_width >> 1, 13, Align::Center, title(solar, g));
    planet.draw_stamp(
        &junk.context_frame(0).wrapped_frame(20),
        uqm_engine::graphics::geometry::Point { x: 16, y: 0 },
    );
    let orbit = (i64::from(info.planet_to_sun_dist) * 100 + 256) / 512;
    text(g, 43, 25, Align::Left, scan_value(orbit, "♁"));
    text(
        g,
        43,
        44,
        Align::Left,
        if info.atmo_density == u16::MAX {
            "∞".into()
        } else {
            scan_value((i64::from(info.atmo_density) * 100 + 25) / 50, "♁")
        },
    );
    text(g, 43, 63, Align::Left, format!("{}°", info.temperature));
    text(
        g,
        43,
        82,
        Align::Left,
        three_do_class(info.atmo_density == 0, info.weather),
    );
    text(
        g,
        43,
        101,
        Align::Left,
        three_do_class(gas_giant, info.tectonics),
    );
    let right = map_width - 43;
    text(
        g,
        right,
        25,
        Align::Right,
        scan_value(
            i64::from(planet_mass(info.planet_radius, info.planet_density)),
            "♁",
        ),
    );
    text(
        g,
        right,
        44,
        Align::Right,
        scan_value(i64::from(info.planet_radius), "♁"),
    );
    text(
        g,
        right,
        63,
        Align::Right,
        scan_value(i64::from(info.gravity.max(1)), "♁"),
    );
    text(
        g,
        right,
        82,
        Align::Right,
        format!("{}°", i32::from(info.axial_tilt).abs()),
    );
    text(
        g,
        right,
        101,
        Align::Right,
        scan_value(i64::from(info.rotation_period) * 10 / 24, "♁"),
    );
}

fn pc_class(g: &Graphics, none: bool, level: u16) -> String {
    if none {
        g.game_string(494)
    } else {
        format!("{} {}", g.game_string(495), level + 1)
    }
}

fn three_do_class(none: bool, level: u16) -> String {
    format!("<{}>", if none { 0 } else { level + 1 })
}
