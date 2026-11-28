# U02 hosted retained-source integration

Prepared only. No hosted job, Cargo, native run, review, push or U01 merge lookup was performed. This wrapper adds the retained source transport to the original hosted plan; it does not establish a landed parent or runtime result.

## Files and mechanism

`with-retained-source.sh rebind` installs and verifies the original bounded source pack in the disposable hosted checkout's ignored `tmp/orch/u02-retained-transport/objects`. It checks the original checker against the transport manifest, then delegates to the original `rebind-hosted.sh` with a process-scoped `GIT_ALTERNATE_OBJECT_DIRECTORIES`. The original script retains its actual-merge-metadata checks, fresh source check, PIN-only rebinding of both Python copies, default-revision check and print-only plan.

`with-retained-source.sh launch` runs the original installer's read-only verification on the same object directory, then delegates to the original `launch-hosted.sh` with the same process-scoped alternate. Its runner and the runner's checker inherit that alternate. Invoking each mode through the wrapper matters: an environment export in the rebind subprocess does not survive into a separate launch step.

No Git configuration or `objects/info/alternates` is changed. The checker's private commands deliberately override the inherited alternate with the candidate checkout's own objects, exactly as before. OLD is needed by its normal `OLD:path` comparisons, not by private patch application. The installer rejects inherited Git object/index/worktree redirects. Both wrapper modes enforce actual Linux before installation; the original scripts and runner retain their own guards.

The pack contains 21 objects and supports eight exact retained source reads. It supplies neither OLD's parent history nor a complete OLD tree. Its pack SHA-256 is `01f9e9d13d3cc528f22ce5f6de8e8b922214d9287e4b988a62b430182d368469`. The original installer checks the manifest digest, pack digest, Git checksum, exact inventory and every transported object's bytes. Missing projected-tree diagnostics remain optional in the unchanged checker; their absence supplies no comparison evidence.

## Future hosted steps

Follow the original `tmp/orch/redesign-u02-hosted-parent-plan/HANDOFF.md` for the complete provisioning, admission and raw-log requirements. Replace only its two shell invocations with the wrapper calls below. Keep its full-history Ubuntu checkout and dedicated branch, actual PR #1036 merge metadata, clean checkout/index, original source-fit receipt, feature/toolchain requirements and independent parent/red inspection. An unmerged U01 returns this handoff immediately; do not poll or start a waiter.

Stage these inputs under ignored paths in that disposable checkout:

- Original executor bundle `redesign-u02-executor-bundle-e315632f`, with the eight files enumerated by the original rebind script.
- Original hosted-parent-plan directory, including its unchanged two shell files and HANDOFF.md.
- Original retained-source-transport `manifest.json`, `retained-source.pack`, `install-and-check.py`. Its local `isolated-objects` and old receipts are not needed on the runner.
- This integration directory's `with-retained-source.sh` and HANDOFF.md.
- Retained c176d042 source-fit receipt and actual post-merge `landing.json`.

Use absolute staged paths. The snippets below are future Ubuntu commands, not commands executed during this preparation:

```bash
set -euo pipefail
# GITHUB_ACTIONS, RUNNER_OS and GITHUB_WORKSPACE come from the hosted job.
export LANDED_U01_SHA='<actual mergeCommit.oid from PR 1036>'
export LANDING_JSON="$GITHUB_WORKSPACE/tmp/orch/inputs/landing.json"
export INPUT_BUNDLE="$GITHUB_WORKSPACE/tmp/orch/inputs/redesign-u02-executor-bundle-e315632f"
export SOURCE_FIT_JSON="$GITHUB_WORKSPACE/tmp/orch/inputs/source-checks-c176d042.json"
export PLAN_DIR="$GITHUB_WORKSPACE/tmp/orch/inputs/redesign-u02-hosted-parent-plan"
export TRANSPORT_DIR="$GITHUB_WORKSPACE/tmp/orch/inputs/redesign-u02-retained-source-transport"
export INTEGRATION_DIR="$GITHUB_WORKSPACE/tmp/orch/inputs/redesign-u02-hosted-transport-integration"
# No inherited GIT_OBJECT_DIRECTORY, GIT_ALTERNATE_OBJECT_DIRECTORIES,
# GIT_INDEX_FILE, GIT_DIR, GIT_COMMON_DIR or GIT_WORK_TREE.
# tmp/orch must exist; both output directories below must be absent.
git -C "$GITHUB_WORKSPACE" switch -c u02-parent-characterization --no-track "$LANDED_U01_SHA"
bash "$INTEGRATION_DIR/with-retained-source.sh" rebind
# Inspect both fresh source receipts, PIN-only diff, unchanged probe and plan.
# Only after that inspection and the original dependency provisioning:
bash "$INTEGRATION_DIR/with-retained-source.sh" launch
```

The wrapper invokes the staged original scripts by `PLAN_DIR`, without copying or modifying them. Do not directly source the wrapper or substitute its own installation success for fresh source-fit checks. A failed install/rebind is a preparation failure. A failed launch still requires the original failed/incomplete-log handling, never an inferred expected red.

Retain `tmp/orch/u02-retained-transport/{install.json,read-only.json}` alongside the bounded artifacts listed in the original handoff. Do not upload its rebuildable objects directory. Keep this wrapper and instructions with the original scripts. The hosted checker receipts identify private objects as usual; they are not a reason to retain build caches or a complete checkout.

## Local verification and limits

`static-validation.json` records shell syntax checks, Python AST parsing and rejection of both wrapper modes on actual Darwin, even when the requested runner label says Linux. No Linux guard was bypassed. The wrapper's hosted delegation was not executed locally.

`rehearse.py` is a separate source-only verification driver. It uses the existing published candidate `c176d04247c318464949f9473e4e1ab4da1551a9`, not a landing pin. It transports that real commit plus its complete tree into an independent Git repository, with no ancestors and no object alternate back to the main checkout. It runs the original installer in install/read-only modes and the byte-unchanged checker with explicit `--revision`, first without and then with the process alternate. It does not invoke either hosted script or the Rust runner, construct merge metadata, change either PIN, or apply patches to the real checkout.

Its results are `rehearsal.json`, `rehearsal.log`, `install.json`, `read-only.json`, `without-alternate.log`, `with-alternate.log`, and `source-checks.{json,md}` in this directory. The disposable candidate checkout and all candidate/private object storage are removed after success. Paths inside those receipts describe the completed rehearsal and are not live hosted evidence. Running the driver again replaces these small local result files, not the original inputs.

Observed rehearsal result: PASS. Without the alternate, the unchanged checker exited 1 at its first `OLD:path` preimage comparison. With the verified pack alternate, it exited 0: ten exact hunks, five overlay paths, ten source checks, unchanged ownership premises and successful strict private-index checks. OLD remained unavailable in both candidate-only and checker-private object environments after the run; it was readable through the process alternate. The projected-tree summary was unavailable and remained unset. All original input files and the main checkout's HEAD, refs, index, status and diff were unchanged. The disposable checkout was removed, leaving this integration directory at 64 KB on disk.

No result here proves parent-green, intended-red, actual merged-source fit, U02 correction acceptance, U03 admission or full OLD history availability. The future hosted execution must still obtain actual merge metadata, pass every unchanged check and independently inspect the exact nested parent/red logs.
