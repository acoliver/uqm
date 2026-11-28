#!/usr/bin/env bash
# Static future-hosted preparation. Never run this on the reserved Mac.
set -euo pipefail
: "${GITHUB_ACTIONS:?Use a disposable GitHub-hosted Ubuntu job}"
: "${RUNNER_OS:?}"
: "${GITHUB_WORKSPACE:?}"
: "${LANDED_U01_SHA:?Supply the actual merge commit after PR 1036 lands}"
: "${LANDING_JSON:?Path to actual PR 1036 merge metadata}"
: "${INPUT_BUNDLE:?Absolute path to the staged original executor bundle}"
: "${SOURCE_FIT_JSON:?Path to the retained c176d042 source-checks.json}"
[[ "$GITHUB_ACTIONS" == true && "$RUNNER_OS" == Linux ]]
[[ "$(uname -s)" == Linux ]]
[[ "$LANDED_U01_SHA" =~ ^[0-9a-f]{40}$ ]]
repo="$(cd "$GITHUB_WORKSPACE" && pwd -P)"
[[ "$repo" != /Volumes/XS1000/acoliver/projects/uqm ]]
[[ "$(git -C "$repo" rev-parse --show-toplevel)" == "$repo" ]]
[[ "$(git -C "$repo" rev-parse HEAD)" == "$LANDED_U01_SHA" ]]
branch="$(git -C "$repo" branch --show-current)"
[[ -n "$branch" && "$branch" != main && "$branch" != ir/redesign-u01-owners ]]
[[ -z "$(git -C "$repo" status --porcelain)" ]]
git -C "$repo" merge-base --is-ancestor "$LANDED_U01_SHA" refs/remotes/origin/main
# The source checker compares committed sources with this retained base.
git -C "$repo" cat-file -e '14457423848a780f89a1384929b8a92e1a2639a5^{commit}'
export GIT_OPTIONAL_LOCKS=0 GIT_NO_REPLACE_OBJECTS=1
unset PYTHONOPTIMIZE
out="$repo/tmp/orch/u02-hosted-parent"
mkdir "$out"
export U02_PLAN_OUT="$out"
python3 - <<'PY'
import json, os
from pathlib import Path
out = Path(os.environ['U02_PLAN_OUT'])
landing = json.loads(Path(os.environ['LANDING_JSON']).read_text())
sha = os.environ['LANDED_U01_SHA']
assert landing['number'] == 1036
assert landing['state'] == 'MERGED' and landing['mergedAt']
assert landing['baseRefName'] == 'main'
assert landing['mergeCommit']['oid'] == sha
prior = json.loads(Path(os.environ['SOURCE_FIT_JSON']).read_text())
assert prior['published_u01_commit'] == 'c176d04247c318464949f9473e4e1ab4da1551a9'
assert prior['patch_sha256'] == '27bc5b5dc49fe6d62f4c7893c9469f0f005ceba5ccef8d63faaa15b620a770ed'
(out / 'landing.json').write_text(json.dumps(landing, indent=2) + '\n')
(out / 'prior-source-fit.json').write_text(json.dumps(prior, indent=2) + '\n')
PY
bundle="$out/rebound-bundle"
mkdir "$bundle"
for file in run_parent_offhost.py check_source.py parent-characterization.patch launch_probe.rs retained-projected-receipt.json u03-combined-characterization.patch PLAN-U02-U03.md RESULT-ADMISSION.md; do
  cp "$INPUT_BUNDLE/$file" "$bundle/$file"
done
cp "$bundle/run_parent_offhost.py" "$out/original-run_parent_offhost.py"
cp "$bundle/check_source.py" "$out/original-check_source.py"
# All checker writes, including private Git storage, now belong to the hosted copy.
# This is the required fresh check BEFORE changing either default revision.
python3 "$bundle/check_source.py" --repo "$repo" --revision "$LANDED_U01_SHA" > "$out/pre-rebind-source.stdout" 2>&1
cp "$bundle/source-checks.json" "$out/pre-rebind-source-checks.json"
cp "$bundle/source-checks.md" "$out/pre-rebind-source-checks.md"
export U02_REBOUND_BUNDLE="$bundle"
python3 - <<'PY'
import difflib, json, os
from pathlib import Path
out = Path(os.environ['U02_PLAN_OUT'])
bundle = Path(os.environ['U02_REBOUND_BUNDLE'])
sha = os.environ['LANDED_U01_SHA']
receipt = json.loads((out / 'pre-rebind-source-checks.json').read_text())
assert receipt['published_u01_commit'] == sha
assert receipt['real_state_unchanged']
assert receipt['MountSession_absent']
assert all(receipt['ownership_sources_unchanged_from_retained_pin'].values())
old = "PIN = 'f925aa3175226c427a1583de2995c6406212e609'"
new = f"PIN = '{sha}'"
diffs = []
for name in ['check_source.py', 'run_parent_offhost.py']:
    path = bundle / name
    text = path.read_text()
    assert text.count(old) == 1
    rebound = text.replace(old, new, 1)
    diffs.extend(difflib.unified_diff(text.splitlines(True), rebound.splitlines(True),
                                     fromfile='original/' + name, tofile='rebound/' + name))
    path.write_text(rebound)
(out / 'pin-only-rebind.diff').write_text(''.join(diffs))
PY
# Runner invokes check_source.py WITHOUT --revision; its default must also be rebound.
python3 "$bundle/check_source.py" --repo "$repo" > "$out/rebound-source.stdout" 2>&1
python3 "$bundle/run_parent_offhost.py" --repo "$repo" --sdl system > "$out/print-only-plan.log" 2>&1
printf '%s\n' "Source preparation only. Inspect $out before invoking launch-hosted.sh. No runtime outcome established."
