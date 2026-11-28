#!/usr/bin/env bash
# Static future-hosted invocation. Run only after inspecting the source preparation.
set -euo pipefail
: "${GITHUB_ACTIONS:?}"
: "${RUNNER_OS:?}"
: "${GITHUB_WORKSPACE:?}"
: "${LANDED_U01_SHA:?Actual merge commit of PR 1036 required}"
[[ "$GITHUB_ACTIONS" == true && "$RUNNER_OS" == Linux ]]
[[ "$(uname -s)" == Linux ]]
[[ "$LANDED_U01_SHA" =~ ^[0-9a-f]{40}$ ]]
repo="$(cd "$GITHUB_WORKSPACE" && pwd -P)"
[[ "$repo" != /Volumes/XS1000/acoliver/projects/uqm ]]
out="$repo/tmp/orch/u02-hosted-parent"
bundle="$out/rebound-bundle"
export U02_REBOUND_BUNDLE="$bundle"
python3 - <<'PY'
import hashlib, json, os, tomllib
from pathlib import Path
repo = Path(os.environ['GITHUB_WORKSPACE']).resolve()
bundle = Path(os.environ['U02_REBOUND_BUNDLE'])
sha = os.environ['LANDED_U01_SHA']
receipt = json.loads((bundle / 'source-checks.json').read_text())
assert receipt['published_u01_commit'] == sha and receipt['real_state_unchanged']
for name in ['run_parent_offhost.py', 'check_source.py']:
    assert f"PIN = '{sha}'" in (bundle / name).read_text()
assert hashlib.sha256((bundle / 'launch_probe.rs').read_bytes()).hexdigest() == '548b5de8f5241979ec5efa59af768d3616fa35faf791a17618f566ba87f2b1e9'
manifest = tomllib.loads((repo / 'rust/Cargo.toml').read_text())
assert manifest['features']['default'] == ['audio_heart']
assert {'test-support', 'bundled-sdl'} <= manifest['features'].keys()
PY
[[ ! -e "$repo/tmp/u02-parent-characterization/system" ]]
# Record platform and committed build inputs, without dumping credentials/environment.
{
  uname -a
  cat /etc/os-release
  git -C "$repo" rev-parse HEAD 'HEAD^{tree}'
  git -C "$repo" branch --show-current
  git -C "$repo" status --porcelain
} > "$out/host-and-checkout.log"
git -C "$repo" show HEAD:rust/Cargo.toml > "$out/Cargo.toml"
git -C "$repo" show HEAD:rust/Cargo.lock > "$out/Cargo.lock"
git -C "$repo" show HEAD:.github/workflows/ci.yaml > "$out/landed-ci.yaml"
unset PYTHONOPTIMIZE
# No pipeline: preserve the Python runner's exit independently of any log viewer.
# The runner itself accepts ONLY 101 for intended-red and normally exits 0.
set +e
python3 "$bundle/run_parent_offhost.py" --repo "$repo" --sdl system --execute-off-host > "$out/runner.log" 2>&1
runner_exit=$?
set -e
printf '%s\n' "$runner_exit" > "$out/runner-exit.txt"
# The independent red-log examination in HANDOFF.md is still required on exit 0.
exit "$runner_exit"
