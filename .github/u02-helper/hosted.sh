#!/usr/bin/env bash
set -euo pipefail
[[ $# == 1 && ( "$1" == rebind || "$1" == launch ) ]]
: "${GITHUB_WORKSPACE:?}"
: "${LANDED_U01_SHA:?}"
: "${HELPER_BRANCH:?}"
: "${GITHUB_RUN_ATTEMPT:?}"
[[ "$LANDED_U01_SHA" =~ ^[0-9a-f]{40}$ && ! "$LANDED_U01_SHA" =~ ^0+$ ]]
[[ "$HELPER_BRANCH" =~ ^ir/u02-hosted-parent-[a-z0-9][a-z0-9-]*$ ]]
[[ "$GITHUB_RUN_ATTEMPT" == 1 && "${GITHUB_REF:?}" == "refs/heads/$HELPER_BRANCH" ]]
[[ "${GITHUB_ACTIONS:?}" == true && "${RUNNER_OS:?}" == Linux && "$(uname -s)" == Linux ]]
# Keep the helper checkout separate from the exact, clean candidate checkout.
export GITHUB_WORKSPACE="$GITHUB_WORKSPACE/candidate"
inputs="$GITHUB_WORKSPACE/tmp/orch/inputs"
export LANDING_JSON="$inputs/landing.json"
export INPUT_BUNDLE="$inputs/redesign-u02-executor-bundle-e315632f"
export SOURCE_FIT_JSON="$inputs/source-checks-c176d042.json"
export PLAN_DIR="$inputs/redesign-u02-hosted-parent-plan"
export TRANSPORT_DIR="$inputs/redesign-u02-retained-source-transport"
export INTEGRATION_DIR="$inputs/redesign-u02-hosted-transport-integration"
[[ -z "${PYTHONOPTIMIZE:-}" ]]
# Both phases must install/verify their process-scoped source alternate.
exec bash "$INTEGRATION_DIR/with-retained-source.sh" "$1"
