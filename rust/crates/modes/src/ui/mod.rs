//! In-game menus and flagship status display.

pub mod border;
pub mod util;

pub mod settings;

pub mod confirm;
pub mod getchar;
pub mod menu;
pub mod menu_state;
mod palette;

pub mod shipstat;
pub mod sis;

mod flagship_stats;
pub mod outfit;
mod outfit_state;
mod session;
pub use session::MenuServices;
pub mod shipyard;
pub(crate) mod shipyard_layout;
pub mod starbase;

pub mod save_problem;

pub(crate) const fn rgb15(r: u8, g: u8, b: u8) -> uqm_engine::graphics::geometry::Color {
    uqm_engine::graphics::geometry::Color {
        r: (r << 3) | (r >> 2),
        g: (g << 3) | (g >> 2),
        b: (b << 3) | (b >> 2),
        a: 255,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uqm_engine::{battle::Cx, observe::Io};

    #[test]
    fn starbase_modes_use_supplied_owners_without_an_unsafe_boundary() {
        let _: fn(&mut Cx<'_>, &mut Io<'_>, &MenuServices) = starbase::run_starbase_visit;
        let _: fn(&mut Cx<'_>) = starbase::install_bomb_at_earth;
    }
}
