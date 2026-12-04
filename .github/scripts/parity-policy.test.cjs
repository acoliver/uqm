const { test } = require('node:test');
const assert = require('node:assert/strict');
const { execFileSync } = require('node:child_process');
const { needsRecording, files, prefixes } = require('./parity-policy.cjs');

test('ordinary refactors keep the single full golden check', () => {
  assert.equal(needsRecording('pull_request', ['rust/crates/engine/src/battle/velocity.rs']), false);
  assert.equal(needsRecording('pull_request', []), false);
});

test('goldens, tooling, manifests, scenarios, saves and replay/trace owners require three recordings', () => {
  for (const path of [
    'rust/tests/golden/manifest.json',
    'rust/tests/golden/parity/comm/parity.fields',
    'rust/xtask/src/parity.rs',
    'rust/xtask/src/parity_helper.rs',
    'rust/xtask/src/parity/recording/replay.rs',
    'rust/xtask/parity-corpus.toml',
    'rust/scripts/comm-encounter-v1.json',
    'rust/scripts/saves/allied-starbase.sav',
    'rust/tests/fixtures/savegame/legacy-save.00',
    'rust/tests/save_runtime_capture.rs',
    'rust/src/automation/coordinator/native_ops.rs',
    'rust/crates/process-support/src/child_session/output.rs',
    'rust/crates/engine/src/host/clock.rs',
    'rust/crates/platform/src/host.rs',
    'rust/crates/engine/src/sound/replay_audio.rs',
    'rust/crates/modes/src/input/frame.rs',
    'rust/crates/modes/src/input/driver.rs',
    'rust/crates/engine/src/threading/pacing.rs',
    'rust/crates/modes/src/battle/hook_registry.rs',
    'rust/crates/modes/src/battle/hook_registry/ships/core.rs',
    'rust/crates/content/src/ships/hook_registry.rs',
    'rust/crates/content/src/ships/hook_registry/races.rs',
    'rust/crates/engine/src/collections/observation.rs',
    'rust/crates/engine/src/battle/observation.rs',
    '.github/workflows/ci.yaml',
    '.github/scripts/parity-policy.cjs',
  ]) {
    assert.equal(needsRecording('pull_request', ['README.md', path]), true, path);
  }
});

test('every listed owner file and prefix matches the tracked tree', () => {
  const root = execFileSync('git', ['rev-parse', '--show-toplevel'], { cwd: __dirname, encoding: 'utf8' }).trim();
  const tracked = execFileSync('git', ['ls-files', '-z'], { cwd: root, encoding: 'utf8' }).split('\0').filter(Boolean);
  const present = new Set(tracked);
  const stale = [
    ...[...files].filter(file => !present.has(file)),
    ...prefixes.filter(prefix => !tracked.some(path => path.startsWith(prefix))),
  ];
  assert.deepEqual(stale, [], `policy entries that match no tracked path: ${stale.join(', ')}`);
});

test('nightly records on main, ordinary main pushes do not duplicate PR recording', () => {
  assert.equal(needsRecording('schedule', []), true);
  assert.equal(needsRecording('push', ['rust/tests/golden/manifest.json']), false);
});
