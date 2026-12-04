const prefixes = [
  'rust/tests/golden/',
  'rust/xtask/src/parity',
  'rust/scripts/',
  'rust/tests/fixtures/',
  'rust/src/automation/',
  'rust/crates/process-support/',
  // Hook dispatch and race IDs live here; registry deletions also select recordings.
  'rust/crates/modes/src/battle/',
  'rust/crates/content/src/ships/',
  '.github/scripts/parity-policy',
];
const files = new Set([
  'rust/xtask/parity-corpus.toml',
  'rust/tests/save_runtime_capture.rs',
  'rust/crates/engine/src/host/clock.rs',
  'rust/crates/platform/src/host.rs',
  'rust/crates/engine/src/sound/replay_audio.rs',
  'rust/crates/modes/src/input/frame.rs',
  'rust/crates/modes/src/input/driver.rs',
  'rust/crates/engine/src/threading/pacing.rs',
  'rust/crates/engine/src/battle/hooks.rs',
  'rust/crates/engine/src/battle/race.rs',
  'rust/crates/engine/src/battle/weapon.rs',
  'rust/crates/engine/src/battle/world_elements.rs',
  'rust/crates/engine/src/collections/observation.rs',
  'rust/crates/engine/src/battle/observation.rs',
  '.github/workflows/ci.yaml',
]);

function needsRecording(event, paths) {
  return event === 'schedule' || (event === 'pull_request' && paths.some(path =>
    files.has(path) || prefixes.some(prefix => path.startsWith(prefix))));
}

module.exports = { needsRecording, files, prefixes };
