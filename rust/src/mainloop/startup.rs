//! Subsystem startup on the SDL owner thread, replacing uqm.c's live init path.

/// Graphics flag bits shared with `gfx_common`.
const GFX_FLAG_FULLSCREEN: i32 = 1;
const GFX_FLAG_SHOW_FPS: i32 = 2;
const GFX_FLAG_SCANLINES: i32 = 4;

fn graphics_config(parsed: &super::options::ParsedOptions) -> (i32, i32) {
    let mut flags = parsed.scaler;
    if parsed.fullscreen {
        flags |= GFX_FLAG_FULLSCREEN;
    }
    if parsed.scanlines {
        flags |= GFX_FLAG_SCANLINES;
    }
    if parsed.show_fps {
        flags |= GFX_FLAG_SHOW_FPS;
    }
    (i32::from(!parsed.opengl), flags)
}

use crate::automation::input_ffi::graphics_options;
use crate::mainloop::{dir_prep, options, options_abi as globals};
use std::ffi::CString;
use uqm_engine::sound::volume_globals::update_sound_options;
use uqm_engine::{
    io::Dir,
    resource::settings::{Bindings, Settings},
};

pub struct Prepared {
    pub settings: Settings,
    pub bindings: Bindings,
    pub content: Dir,
    pub config: Dir,
    pub saves: Dir,
    pub teams: Dir,
    pub addons: Vec<CString>,
}

/// Bring every subsystem up on the SDL owner thread, once, after command-line
/// parsing. Returns the prepared run, or the startup failure status.
pub(crate) fn initialize(
    services: &mut crate::app::services::Services<'_>,
    input: &uqm_engine::input::InputSession,
    parsed: &options::ParsedOptions,
    args: &[String],
    observer: Option<std::sync::Arc<crate::automation::AutomationObserver>>,
) -> Result<(), i32> {
    start_services(args);
    services.thread = true;
    #[cfg(not(test))]
    let vfs = uqm_engine::io::Vfs::with_disk(services.platform.disk());
    #[cfg(test)]
    let vfs =
        uqm_engine::io::Vfs::with_disk(super::launch_probe::observe_disk(services.platform.disk()));
    let settings = Settings::default();
    let bindings = Bindings::default();
    apply_options(input, parsed);
    let addons = match prepare_directories(&vfs, parsed) {
        Some(addons) => addons,
        None => {
            return Err(1);
        }
    };
    let content = vfs
        .content_dir()
        .unwrap_or_else(|| panic!("prepared content"))
        .snapshot();
    let config = vfs
        .config_dir()
        .unwrap_or_else(|| panic!("prepared config"))
        .snapshot();
    let saves = vfs
        .save_dir()
        .unwrap_or_else(|| panic!("prepared saves"))
        .snapshot();
    let teams = vfs
        .melee_dir()
        .unwrap_or_else(|| panic!("prepared teams"))
        .snapshot();
    services.prepared = Some(Prepared {
        settings,
        bindings,
        content,
        config,
        saves,
        teams,
        addons,
    });
    #[cfg(test)]
    {
        let prepared = services.prepared.as_mut().unwrap();
        super::launch_probe::directories_prepared(
            &prepared.content,
            &prepared.config,
            &prepared.saves,
            &prepared.teams,
        );
        if super::launch_probe::checkpoint(
            &services.game.kernel.renderer,
            super::launch_probe::Event::DirectoriesPrepared,
        ) {
            return Err(1);
        }
    }
    start_media(services, input, parsed, observer)?;
    #[cfg(test)]
    if super::launch_probe::checkpoint(
        &services.game.kernel.renderer,
        super::launch_probe::Event::InputAcquired,
    ) {
        return Err(1);
    }
    Ok(())
}

fn start_services(args: &[String]) {
    for (i, arg) in args.iter().enumerate() {
        log::debug!("argv[{i}] = [{arg}]");
    }
    log::info!("The Ur-Quan Masters v{}", env!("CARGO_PKG_VERSION"));
    uqm_engine::threading::init_game_thread();
    #[cfg(test)]
    super::launch_probe::record(super::launch_probe::Event::ThreadAcquired);
}

/// The config, content, melee and save directories and the addon shadows.
fn prepare_directories(
    vfs: &uqm_engine::io::Vfs,
    parsed: &options::ParsedOptions,
) -> Option<Vec<CString>> {
    if let Err(error) = dir_prep::prepare_config_dir(vfs, parsed.config_dir.as_deref()) {
        log::error!("Config directory: {error:?}");
        return None;
    }
    let addons: Result<Vec<_>, _> = parsed
        .addons
        .iter()
        .map(|name| CString::new(name.as_str()))
        .collect();
    let addons = match addons {
        Ok(addons) => addons,
        Err(error) => {
            log::error!("Addon name: {error}");
            return None;
        }
    };
    if let Err(error) = dir_prep::prepare_content_dir(
        vfs,
        parsed.content_dir.as_deref(),
        parsed.addon_dir.as_deref(),
    ) {
        log::error!("Content directory: {error:?}");
        return None;
    }
    if let Err(error) = dir_prep::prepare_melee_dir(vfs) {
        log::error!("Melee directory: {error:?}");
        return None;
    }
    if let Err(error) = dir_prep::prepare_save_dir(vfs) {
        log::error!("Save directory: {error:?}");
        return None;
    }
    dir_prep::prepare_shadow_addons(vfs, &parsed.addons);
    Some(addons)
}

/// Copy the parsed options into the sound options, the player controls and the
/// preferences the game reads.
fn apply_options(input: &uqm_engine::input::InputSession, parsed: &options::ParsedOptions) {
    input.set_player_control(0, parsed.player1_control.unwrap_or(0) as u32);
    input.set_player_control(1, parsed.player2_control.unwrap_or(3) as u32);
    update_sound_options(|options| {
        options.driver = parsed.sound_driver;
        options.flags = parsed.sound_quality;
        options.music_scale = parsed.music_volume_scale;
        options.sfx_scale = parsed.sfx_volume_scale;
        options.speech_scale = parsed.speech_volume_scale;
    });
    input
        .configuration
        .set_preferences(uqm_engine::configuration::Preferences {
            music_3do: parsed.use_3do_music as u32,
            music_remix: parsed.use_remix_music as u32,
            speech: parsed.use_speech as u32,
            subtitles: parsed.subtitles as u32,
            stereo_sfx: parsed.stereo_sfx as u32,
            keep_aspect_ratio: parsed.keep_aspect_ratio as u32,
            coarse_scan: parsed.which_coarse_scan,
            menu: parsed.which_menu,
            fonts: parsed.which_fonts,
            intro: parsed.which_intro,
            shield: parsed.which_shield,
            smooth_scroll: parsed.smooth_scroll,
            melee_scale: parsed.melee_scale,
            ..Default::default()
        });
}

/// Graphics, colour maps and input.
fn start_media(
    services: &mut crate::app::services::Services<'_>,
    input: &uqm_engine::input::InputSession,
    parsed: &options::ParsedOptions,
    observer: Option<std::sync::Arc<crate::automation::AutomationObserver>>,
) -> Result<(), i32> {
    let (driver, flags) = graphics_config(parsed);
    services
        .game
        .kernel
        .renderer
        .init_graphics(
            services.platform,
            driver,
            flags,
            graphics_options(observer),
            parsed.resolution_width,
            parsed.resolution_height,
        )
        .map_err(|error| {
            log::error!("{error}");
            1
        })?;
    services.display = true;
    #[cfg(test)]
    if super::launch_probe::checkpoint(
        &services.game.kernel.renderer,
        super::launch_probe::Event::DisplayAcquired,
    ) {
        return Err(1);
    }
    let gamma = if globals::set_gamma_correction(parsed.gamma) {
        parsed.gamma
    } else {
        1.0
    };
    input
        .configuration
        .update_preferences(|preferences| preferences.gamma = gamma);
    #[cfg(test)]
    super::launch_probe::record(super::launch_probe::Event::InputAcquireStarted);
    services.input = true;
    let prepared = services
        .prepared
        .as_mut()
        .unwrap_or_else(|| panic!("launch directories not prepared"));
    if let Err(error) = uqm_engine::input_port::sdl_input::init_input(
        services.platform,
        input,
        &mut prepared.bindings,
        Some(&prepared.content),
        Some(&prepared.config),
    ) {
        log::error!("{error}");
        return Err(1);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn graphics_options_preserve_scaler_and_combine_independent_flags() {
        let options = crate::mainloop::options::ParsedOptions {
            scaler: 0x4000,
            fullscreen: true,
            scanlines: true,
            show_fps: true,
            opengl: false,
            ..Default::default()
        };
        let (driver, flags) = graphics_config(&options);
        assert_eq!(driver, 1);
        assert_eq!(flags, 0x4000 | 1 | 2 | 4);
        let options = crate::mainloop::options::ParsedOptions {
            opengl: true,
            scaler: 0x4000,
            ..Default::default()
        };
        assert_eq!(graphics_config(&options), (0, 0x4000));
    }
}
