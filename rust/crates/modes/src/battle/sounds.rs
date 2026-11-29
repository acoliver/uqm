//! Battle sound queue, effect-channel reuse and positional-object tracking.

use uqm_engine::battle::Cx;
use uqm_engine::battle::ElementId;

use uqm_engine::battle::kernel::Channels;
#[cfg(test)]
use uqm_engine::battle::kernel::SoundQueue;

use uqm_engine::sound::heart_ffi::{
    get_positional_object, set_positional_object, update_sound_position,
};

pub mod engine {
    use super::*;

    use crate::ui::settings::GAME_SOUND_PRIORITY;
    const FIRST_SFX_CHANNEL: u32 = 0;
    const LAST_SFX_CHANNEL: u32 = 4;
    const MIN_FX_CHANNEL: u32 = 1;

    /// # Safety
    /// Called while the game-thread battle context is published.
    pub(crate) fn position(
        cx: &mut Cx<'_>,
        object: Option<ElementId>,
    ) -> uqm_engine::sound::types::SoundPosition {
        let Some(id) = object.filter(|id| cx.elements().contains(*id)) else {
            return uqm_engine::sound::types::SoundPosition::non_positional();
        };
        let point = cx.sound_point(id);
        let (width, height) = cx.screen_dimensions();
        uqm_engine::sound::types::SoundPosition {
            positional: true,
            x: i32::from(point.x) - ((width - 64) >> 1),
            y: i32::from(point.y) - (height >> 1),
        }
    }

    pub(crate) fn update_positions(cx: &mut Cx<'_>) {
        for i in FIRST_SFX_CHANNEL..=LAST_SFX_CHANNEL {
            if uqm_engine::sound::heart_ffi::channel_playing(i) == 0 {
                continue;
            }
            if let Some(object) = cx.elements().sound_source(get_positional_object(i)) {
                let pos = position(cx, Some(object));
                if pos.positional {
                    update_sound_position(i, pos);
                } else {
                    set_positional_object(i, 0);
                }
            }
        }
    }

    pub(crate) fn play_sound(
        world: &uqm_engine::World,
        channels: &mut Channels,
        sound: &uqm_engine::sound::owned_bank::SoundClip,
        pos: uqm_engine::sound::types::SoundPosition,
        object: Option<ElementId>,
        priority: u8,
    ) {
        let channel = channels.select(sound.identity(), |c| {
            uqm_engine::sound::heart_ffi::channel_playing(c as u32 + MIN_FX_CHANNEL) != 0
        });
        world.play_sound_effect(
            sound,
            channel + MIN_FX_CHANNEL as usize,
            pos,
            encode_object(object),
            priority,
        );
    }

    pub(crate) fn flush_sounds(cx: &mut Cx<'_>) {
        let mut i = 0;
        while cx.kernel.sounds.count > 0 {
            let sound = cx.kernel.sounds.sounds[i].take();
            let object = cx.kernel.sounds.objects[i];
            let pos = position(cx, object);
            if let Some(sound) = sound {
                play_sound(
                    cx.world,
                    &mut cx.kernel.channels.borrow_mut(),
                    &sound,
                    pos,
                    object,
                    GAME_SOUND_PRIORITY,
                );
            }
            i += 1;
            cx.kernel.sounds.count -= 1;
        }
    }

    pub fn unlink(cx: &mut uqm_engine::battle::Cx<'_>, id: uqm_engine::battle::ElementId) {
        assert!(cx.elements().linked(id), "element is not linked");
        if cx.kernel.configuration.preferences().stereo_sfx != 0 {
            remove_sounds(cx.kernel, Some(id));
        }
        cx.unlink_storage(id);
    }

    pub(crate) fn remove_sounds(kernel: &mut uqm_engine::Kernel, object: Option<ElementId>) {
        for i in FIRST_SFX_CHANNEL..=LAST_SFX_CHANNEL {
            if kernel.element_sound_source(get_positional_object(i)) == object {
                set_positional_object(i, 0);
            }
        }
        kernel.sounds.remove_object(object);
    }

    #[cfg(test)]
    mod unlink_tests {
        use super::FIRST_SFX_CHANNEL;
        use uqm_engine::sound::heart_ffi::{get_positional_object, set_positional_object};
        use uqm_engine::{
            battle::{Battle, Cx},
            Game,
        };

        #[test]
        #[serial_test::serial]
        fn unlink_preserves_queue_order_and_detaches_only_stereo_sources() {
            for stereo in [0, 1] {
                let mut game = Game::new();
                let mut preferences = game.kernel.configuration.preferences();
                preferences.stereo_sfx = stereo;
                game.kernel.configuration.set_preferences(preferences);
                let mut battle = Battle::new();
                let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
                let first = cx.alloc_element().unwrap();
                let second = cx.alloc_element().unwrap();
                cx.put(first);
                cx.put(second);
                let bank = uqm_engine::sound::owned_bank::LoadedSoundBank::from_samples(vec![
                    uqm_engine::sound::sample::DecodedSample::default(),
                    uqm_engine::sound::sample::DecodedSample::default(),
                ]);
                cx.kernel.sounds.push(Some(bank.clip(0)), Some(first));
                cx.kernel.sounds.push(Some(bank.clip(1)), Some(second));
                set_positional_object(FIRST_SFX_CHANNEL, first.sound_token());
                set_positional_object(FIRST_SFX_CHANNEL + 1, second.sound_token());
                super::unlink(&mut cx, first);
                assert!(!cx.elements().linked(first));
                assert!(cx.elements().contains(first));
                assert_eq!(cx.elements().head(), Some(second));
                assert_eq!(cx.elements().tail(), Some(second));
                assert_eq!(cx.kernel.sounds.count, 2);
                let retained = if stereo == 0 { Some(first) } else { None };
                assert_eq!(&cx.kernel.sounds.objects[..2], &[retained, Some(second)]);
                assert_eq!(
                    get_positional_object(FIRST_SFX_CHANNEL),
                    retained.map_or(0, |id| id.sound_token())
                );
                assert_eq!(
                    get_positional_object(FIRST_SFX_CHANNEL + 1),
                    second.sound_token()
                );
                for index in 0..2 {
                    assert_eq!(
                        cx.kernel.sounds.sounds[index].as_ref().unwrap().identity(),
                        bank.clip(index as u16).identity()
                    );
                }
                set_positional_object(FIRST_SFX_CHANNEL, 0);
                set_positional_object(FIRST_SFX_CHANNEL + 1, 0);
            }
        }

        #[test]
        #[should_panic(expected = "element is not linked")]
        fn unlink_rejects_an_allocated_but_unlinked_element() {
            let mut game = Game::new();
            let mut battle = Battle::new();
            let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
            let id = cx.alloc_element().unwrap();
            super::unlink(&mut cx, id);
        }
    }
}

fn encode_object(object: Option<ElementId>) -> usize {
    object.map_or(0, ElementId::sound_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_bank() -> uqm_engine::sound::owned_bank::LoadedSoundBank {
        uqm_engine::sound::owned_bank::LoadedSoundBank::from_samples(
            (0..12)
                .map(|_| uqm_engine::sound::sample::DecodedSample::default())
                .collect(),
        )
    }

    #[test]
    #[serial_test::serial]
    fn real_sound_queue_operations_accept_an_empty_unpublished_campaign() {
        let mut game = uqm_engine::Game::new();
        let mut battle = uqm_engine::battle::Battle::new();
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        assert!(!engine::position(&mut cx, None).positional);
        engine::update_positions(&mut cx);
        engine::flush_sounds(&mut cx);
        engine::remove_sounds(cx.kernel, None);
        assert_eq!(cx.kernel.sounds.count, 0);
    }

    #[test]
    #[serial_test::serial]
    fn retired_source_reuse_does_not_retarget_queued_audio_or_drop_clips() {
        use uqm_engine::graphics::geometry::Point;
        use uqm_engine::sound::types::SoundPosition;

        for stereo in [0, 1] {
            let mut game = uqm_engine::Game::new();
            let mut preferences = game.kernel.configuration.preferences();
            preferences.stereo_sfx = stereo;
            game.kernel.configuration.set_preferences(preferences);
            let mut battle = uqm_engine::battle::Battle::new();
            let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
            let retired = cx.alloc_element().unwrap();
            let survivor = cx.alloc_element().unwrap();
            cx.put(retired);
            cx.put(survivor);
            cx.project_display_stamp(retired, Point { x: 17, y: 23 });
            assert!(engine::position(&mut cx, Some(retired)).positional);
            let stale_token = encode_object(Some(retired));
            assert_eq!(cx.kernel.element_sound_source(stale_token), Some(retired));
            let bank = fixture_bank();
            let identities = [0, 1, 2].map(|i| bank.clip(i).identity());
            cx.kernel.sounds.push(Some(bank.clip(0)), Some(retired));
            cx.kernel.sounds.push(Some(bank.clip(1)), Some(survivor));

            engine::unlink(&mut cx, retired);
            assert!(cx.elements().contains(retired));
            cx.dispose(retired);
            let replacement = cx.alloc_element().unwrap();
            cx.put(replacement);
            assert_eq!(replacement.slot(), retired.slot());
            assert_ne!(replacement.generation(), retired.generation());
            assert!(!cx.elements().contains(retired));
            assert!(cx.elements().linked(replacement));
            assert_ne!(encode_object(Some(replacement)), stale_token);
            cx.project_display_stamp(replacement, Point { x: 101, y: 73 });
            cx.kernel.sounds.push(Some(bank.clip(2)), Some(replacement));
            drop(bank);

            assert_eq!(cx.kernel.element_sound_source(stale_token), None);
            assert_eq!(cx.elements().sound_source(stale_token), None);
            assert_eq!(
                engine::position(&mut cx, Some(retired)),
                SoundPosition::non_positional()
            );
            let retained = if stereo == 0 { Some(retired) } else { None };
            assert_eq!(cx.kernel.sounds.objects[0], retained);
            let queued_source = cx.kernel.sounds.objects[0];
            assert_eq!(
                engine::position(&mut cx, queued_source),
                SoundPosition::non_positional()
            );
            let live = cx
                .kernel
                .element_sound_source(encode_object(Some(replacement)));
            assert_eq!(live, Some(replacement));
            let (width, height) = cx.screen_dimensions();
            assert_eq!(
                engine::position(&mut cx, live),
                SoundPosition {
                    positional: true,
                    x: 101 - ((width - 64) >> 1),
                    y: 73 - (height >> 1),
                }
            );

            engine::remove_sounds(cx.kernel, Some(retired));
            assert_eq!(cx.kernel.sounds.count, 3);
            assert_eq!(
                &cx.kernel.sounds.objects[..3],
                &[None, Some(survivor), Some(replacement)]
            );
            assert_eq!(
                cx.kernel.sounds.sounds[..3]
                    .iter()
                    .map(|clip| clip.as_ref().unwrap().identity())
                    .collect::<Vec<_>>(),
                identities
            );
        }
    }

    #[test]
    fn positional_tokens_keep_generation_and_owner_without_pointer_identity() {
        let mut elements = uqm_engine::battle::ElementTable::with_capacity(1);
        assert_eq!(elements.sound_source(encode_object(None)), None);
        let old = elements.alloc().unwrap();
        let token = encode_object(Some(old));
        assert_ne!(token, 0);
        assert_eq!(elements.sound_source(token), Some(old));
        elements.free(old);
        let replacement = elements.alloc().unwrap();
        assert_eq!(elements.sound_source(token), None);
        assert_ne!(encode_object(Some(replacement)), token);
        let mut other = uqm_engine::battle::ElementTable::with_capacity(1);
        other.alloc().unwrap();
        assert_eq!(other.sound_source(token), None);
    }

    #[test]
    fn channel_reuse_precedes_idle_search_and_lru_eviction() {
        let mut channels = Channels::new();
        for i in 0..4 {
            assert_eq!(channels.select(i + 1, |_| true), i);
        }
        assert_eq!(
            channels.select(2, |_| panic!("reused channel must not query playback")),
            1
        );
        assert_eq!(channels.select(5, |_| true), 0);
        assert_eq!(channels.select(6, |i| i != 2), 2);
        assert_eq!(channels.lru, [3, 1, 0, 2]);
    }

    #[test]
    fn queue_preserves_order_caps_at_eight_and_silence_suppresses_sounds() {
        let mut queue = SoundQueue::new();
        let bank = fixture_bank();
        for i in 1..=10 {
            queue.push(Some(bank.clip(i - 1)), Some(ElementId::fixture(i as u8, 0)));
        }
        assert_eq!(queue.count, 8);
        assert_eq!(
            queue.sounds[7].as_ref().unwrap().identity(),
            bank.clip(7).identity()
        );
        queue.silence();
        queue.push(Some(bank.clip(11)), None);
        assert_eq!(queue.count, 8);
        assert!(queue.sounds.iter().all(Option::is_none));
        assert!(queue.objects.iter().all(Option::is_none));
    }
    #[test]
    fn queued_clip_retains_its_allocation_after_admission_owner_drops() {
        let bank = uqm_engine::sound::owned_bank::LoadedSoundBank::from_samples(vec![
            uqm_engine::sound::sample::DecodedSample::default(),
        ]);
        let clip = bank.clip(0);
        let identity = clip.identity();
        let mut queue = SoundQueue::new();
        queue.push(Some(clip), None);
        drop(bank);
        assert_eq!(queue.sounds[0].as_ref().unwrap().identity(), identity);
    }

    #[test]
    fn freeing_a_source_detaches_only_its_generation_without_removing_sounds() {
        let old = ElementId::fixture(2, 7);
        let replacement = ElementId::fixture(2, 8);
        let mut queue = SoundQueue::new();
        let bank = fixture_bank();
        queue.push(Some(bank.clip(0)), Some(old));
        queue.push(Some(bank.clip(1)), Some(replacement));
        queue.push(Some(bank.clip(2)), None);
        queue.remove_object(Some(old));
        assert_eq!(queue.count, 3);
        assert_eq!(
            queue.sounds[..3]
                .iter()
                .map(|s| s.as_ref().unwrap().identity())
                .collect::<Vec<_>>(),
            (0..3).map(|i| bank.clip(i).identity()).collect::<Vec<_>>()
        );
        assert_eq!(&queue.objects[..3], &[None, Some(replacement), None]);
    }
}
