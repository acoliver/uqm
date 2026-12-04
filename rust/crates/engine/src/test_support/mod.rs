//! Safe fixtures over the native graphics and resource state, for tests in this
//! crate's dependents. Gated behind `test-support`.

pub mod campaign_display;
pub mod conversation_display;
pub mod native_probe;
pub mod native_process;
pub mod native_session;

/// Current music-fade interval, exposed to dependent test fixtures.
pub fn music_fade_interval() -> u32 {
    crate::sound::stream::music_fade_interval()
}

/// Clear the scheduled music fade before an isolated dependent test.
pub fn clear_music_fade() {
    crate::sound::stream::clear_music_fade();
}
