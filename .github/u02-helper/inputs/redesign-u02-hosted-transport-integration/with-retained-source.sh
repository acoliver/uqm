#!/usr/bin/env bash
# Wrap the unchanged hosted scripts with a verified, process-local source alternate.
set -euo pipefail
[[ $# == 1 && ( "$1" == rebind || "$1" == launch ) ]]
: "${GITHUB_ACTIONS:?Use a disposable GitHub-hosted Ubuntu job}"
: "${RUNNER_OS:?}"
: "${GITHUB_WORKSPACE:?}"
: "${PLAN_DIR:?Absolute path to the original hosted-parent-plan directory}"
: "${TRANSPORT_DIR:?Absolute path to the retained-source-transport directory}"
[[ "$GITHUB_ACTIONS" == true && "$RUNNER_OS" == Linux ]]
[[ "$(uname -s)" == Linux ]]
repo="$(cd "$GITHUB_WORKSPACE" && pwd -P)"
[[ "$repo" != /Volumes/XS1000/acoliver/projects/uqm ]]
[[ "$(git -C "$repo" rev-parse --show-toplevel)" == "$repo" ]]
# The installer rejects inherited object/index/worktree redirects in both modes.
transport_out="$repo/tmp/orch/u02-retained-transport"
objects="$transport_out/objects"
unset PYTHONOPTIMIZE
export GIT_OPTIONAL_LOCKS=0 GIT_NO_REPLACE_OBJECTS=1 GIT_NO_LAZY_FETCH=1 GIT_TERMINAL_PROMPT=0
if [[ "$1" == rebind ]]; then
  : "${INPUT_BUNDLE:?Absolute path to the original executor bundle}"
  # Bind this transport to the unchanged retained checker, before PIN-only rebinding.
  python3 - "$TRANSPORT_DIR/manifest.json" "$INPUT_BUNDLE/check_source.py" <<'PY'
import hashlib, json, sys
from pathlib import Path
manifest = json.loads(Path(sys.argv[1]).read_bytes())
assert hashlib.sha256(Path(sys.argv[2]).read_bytes()).hexdigest() == manifest['checker_sha256']
PY
  mkdir "$transport_out"
  python3 "$TRANSPORT_DIR/install-and-check.py" --repo "$repo" --objects "$objects" --install > "$transport_out/install.json"
else
  python3 "$TRANSPORT_DIR/install-and-check.py" --repo "$repo" --objects "$objects" > "$transport_out/read-only.json"
fi
# Do not persist this in Git config or objects/info/alternates. Private checker
# commands deliberately replace it with the candidate checkout's own objects.
export GIT_ALTERNATE_OBJECT_DIRECTORIES="$objects"
exec bash "$PLAN_DIR/$1-hosted.sh"
