//! Typed PlanetSide asset ownership and lander sound indexing.

use super::hazards::SoundCue;
use super::runtime::{AdapterError, PlanetSideAudio};

/// Every sound clip retains the detached bank acquired with the graphics.
#[derive(Debug, Clone)]
pub struct LanderSoundTable(uqm_engine::sound::owned_bank::LoadedSoundBank);
impl LanderSoundTable {
    pub(crate) fn from_bank(bank: uqm_engine::sound::owned_bank::LoadedSoundBank) -> Self {
        Self(bank)
    }
    fn clip(&self, index: u16) -> uqm_engine::sound::owned_bank::SoundClip {
        self.0.clip(index)
    }
}

/// Concrete audio adapter for an already loaded lander sound table.
pub struct CffiPlanetSideAudio {
    sounds: LanderSoundTable,
    telemetry: std::rc::Rc<std::cell::RefCell<super::telemetry::TripTelemetry>>,
    channels: std::rc::Rc<std::cell::RefCell<uqm_engine::battle::kernel::Channels>>,
}

impl CffiPlanetSideAudio {
    #[must_use]
    pub(crate) const fn new(
        sounds: LanderSoundTable,
        channels: std::rc::Rc<std::cell::RefCell<uqm_engine::battle::kernel::Channels>>,
        telemetry: std::rc::Rc<std::cell::RefCell<super::telemetry::TripTelemetry>>,
    ) -> Self {
        Self {
            sounds,
            channels,
            telemetry,
        }
    }
}

impl PlanetSideAudio for CffiPlanetSideAudio {
    fn play(&mut self, world: &uqm_engine::World, cue: SoundCue) -> Result<(), AdapterError> {
        let sound = self.sounds.clip(sound_index(cue));
        {
            let priority = if matches!(cue, SoundCue::Returns | SoundCue::Destroyed) {
                3
            } else {
                2
            };
            crate::battle::sounds::engine::play_sound(
                world,
                &mut self.channels.borrow_mut(),
                &sound,
                uqm_engine::sound::types::SoundPosition::non_positional(),
                None,
                priority,
            );
        }
        self.telemetry.borrow_mut().sound(cue);
        Ok(())
    }
}

const fn sound_index(cue: SoundCue) -> u16 {
    match cue {
        SoundCue::BiologicalDisaster => 0,
        SoundCue::Earthquake => 1,
        SoundCue::Lightning => 2,
        SoundCue::Lava => 3,
        SoundCue::LanderInjured => 4,
        SoundCue::LanderShoots => 5,
        SoundCue::LanderHits => 6,
        SoundCue::LifeformCanned => 7,
        SoundCue::Pickup => 8,
        SoundCue::Full => 9,
        SoundCue::Departs => 10,
        SoundCue::Returns => 11,
        SoundCue::Destroyed => 12,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_bank() -> uqm_engine::sound::owned_bank::LoadedSoundBank {
        uqm_engine::sound::owned_bank::LoadedSoundBank::from_samples(
            (0..13)
                .map(|_| uqm_engine::sound::sample::DecodedSample::default())
                .collect(),
        )
    }

    #[test]
    fn audio_retains_the_supplied_kernel_channel_state() {
        let game = uqm_engine::Game::new();
        let channels = game.kernel.channels.clone();
        let audio = CffiPlanetSideAudio::new(
            LanderSoundTable::from_bank(fixture_bank()),
            channels.clone(),
            super::super::telemetry::tests::trip(),
        );
        assert!(std::rc::Rc::ptr_eq(&audio.channels, &channels));
        drop(game);
        assert_eq!(audio.channels.borrow_mut().select(1, |_| false), 0);
    }

    #[test]
    #[serial_test::serial]
    fn lander_audio_retains_its_bank_and_accepts_an_unpublished_world() {
        let bank = uqm_engine::sound::owned_bank::LoadedSoundBank::from_samples(
            (0..13)
                .map(|_| uqm_engine::sound::sample::DecodedSample::default())
                .collect(),
        );
        let identity = bank.clip(8).identity();
        let sounds = LanderSoundTable::from_bank(bank.clone());
        let channels = std::rc::Rc::new(std::cell::RefCell::new(
            uqm_engine::battle::kernel::Channels::new(),
        ));
        let mut audio =
            CffiPlanetSideAudio::new(sounds, channels, super::super::telemetry::tests::trip());
        drop(bank);
        assert_eq!(audio.sounds.clip(8).identity(), identity);
        audio
            .play(&uqm_engine::World::new(), SoundCue::Pickup)
            .unwrap();
    }

    #[test]
    fn cue_indices_match_planets_h_order() {
        let cues = [
            SoundCue::BiologicalDisaster,
            SoundCue::Earthquake,
            SoundCue::Lightning,
            SoundCue::Lava,
            SoundCue::LanderInjured,
            SoundCue::LanderShoots,
            SoundCue::LanderHits,
            SoundCue::LifeformCanned,
            SoundCue::Pickup,
            SoundCue::Full,
            SoundCue::Departs,
            SoundCue::Returns,
            SoundCue::Destroyed,
        ];
        for (expected, cue) in cues.into_iter().enumerate() {
            assert_eq!(sound_index(cue), expected as u16);
        }
    }

    #[test]
    #[serial_test::serial]
    fn retained_adapter_accepts_all_cues() {
        let mut audio = CffiPlanetSideAudio::new(
            LanderSoundTable::from_bank(fixture_bank()),
            uqm_engine::Game::new().kernel.channels,
            super::super::telemetry::tests::trip(),
        );
        let world = uqm_engine::World::new();
        for cue in [
            SoundCue::BiologicalDisaster,
            SoundCue::Earthquake,
            SoundCue::Lightning,
            SoundCue::Lava,
            SoundCue::LanderInjured,
            SoundCue::LanderShoots,
            SoundCue::LanderHits,
            SoundCue::LifeformCanned,
            SoundCue::Pickup,
            SoundCue::Full,
            SoundCue::Departs,
            SoundCue::Returns,
            SoundCue::Destroyed,
        ] {
            assert_eq!(audio.play(&world, cue), Ok(()));
        }
    }
}
