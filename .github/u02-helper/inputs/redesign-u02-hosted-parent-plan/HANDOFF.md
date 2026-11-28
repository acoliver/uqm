# U02 parent characterization: hosted launch handoff

**Prepared, not launched.** This directory contains a static plan for use after U01 PR #1036 actually merges. No landing SHA has been selected. Nothing here establishes parent-green, intended-red, U02 correction acceptance, or U03 admission. Review skipped per Andrew 2026-10-09.

## Inputs and scope

Read inputs:

- `tmp/orch/redesign-u02-executor-bundle-e315632f/{run_parent_offhost.py,check_source.py,launch_probe.rs,parent-characterization.patch,PLAN-U02-U03.md,RESULT-ADMISSION.md}`.
- `tmp/orch/redesign-u02-source-fit-c176d042.wQjl06sB/source-checks.json`.
- `.github/workflows/ci.yaml` and `rust/Cargo.toml` for provisioning/features.

The latest source-fit receipt checks published U01 `c176d04247c318464949f9473e4e1ab4da1551a9`, tree `6be766741ee75eda69f2c0aa3827999860f77579`. It establishes exact declared preimages for ten hunks across five paths, strict private-index applicability, unchanged ownership premises, and absence of `MountSession`. It is source-only. Its eleven published-versus-projected changed paths do not make its revision a landed parent or supply runtime evidence.

Both supplied Python files still default to `f925aa3175226c427a1583de2995c6406212e609`. Passing a newer revision to the source checker does not update the runner or the checker's default. The runner invokes that checker without `--revision`, so both default PIN assignments must be rebound in a disposable COPY after fresh source checks. Do not modify the retained bundle or replace its checks with the old receipt.

The probe covers one real application return after display acquisition and before input acquisition. It uses the production platform, dummy SDL, a temporary content/version fixture and real directory/mount ownership observations. It does not cover U02's other failure boundaries, retries, full option/CLI behavior, worker finalization, real windows, gameplay, or U03's input/frame requirements. The combined U03 patch is only source-checked by the source checker; it must not be applied or executed here.

## Exact post-landing order

1. Obtain actual PR #1036 merge metadata only after it merges. Required fields: `number,state,baseRefName,mergedAt,mergeCommit`. Require number 1036, state MERGED, nonempty mergedAt, base main. Use its actual `mergeCommit.oid` as `LANDED_U01_SHA`. Do not substitute the published U01 tip, a projected tree, or latest main. If unmerged, return this handoff without polling or starting a waiter.
2. Provision one disposable GitHub-hosted Ubuntu job. Use `actions/checkout@v4`, full history (`fetch-depth: 0`) and main, then create a dedicated local characterization branch at that actual SHA. This is a future-job operation, not an operation performed in this preparation. Ensure `refs/remotes/origin/main` exists and contains the merge commit; retain metadata and checkout/tree identity. Full history must contain retained base `14457423848a780f89a1384929b8a92e1a2639a5`, which the checker reads. Do not use an auto-generated PR merge ref or a shared worker checkout.
3. Stage the original bundle, latest receipt, these two shell files and actual landing metadata in ignored paths of that hosted checkout. Transport their bytes as job inputs, not a tracked source change. No remote transport is performed by this handoff. Start with a clean index/worktree and a non-main, non-U01 local branch. The destination `tmp/orch/u02-hosted-parent` must not exist. Do not import old private indexes/objects, old build outputs, result directories or synthetic logs as new evidence.
4. Run `rebind-hosted.sh` on Linux. It copies only required inputs to `tmp/orch/u02-hosted-parent/rebound-bundle`, then runs the UNMODIFIED checker with explicit `--revision "$LANDED_U01_SHA"`. This must establish exact hunk positions and preimages, strict application without offset/fuzz/warnings, unchanged ownership sources and expected source snippets, no MountSession, unchanged real checkout/index/refs, and the source-only U03 check. The checker's output files and private storage are confined to the hosted copy.
5. If this fails, do not rebind or launch. Reconcile actual source/premise changes as separate scratch preparation; do not waive checks or infer equivalence from patch applicability alone. An unavailable retained object is a checkout/history prerequisite failure. A changed intended behavior may invalidate this parent probe and must not be renamed into the expected failure.
6. Only after success, the script changes the single PIN assignment in EACH copied Python file to the actual landing SHA. No other code/guard/patch change is permitted. It retains originals and `pin-only-rebind.diff`, reruns the checker with NO revision argument (the same default path used by the runner), and prints the rebound system-SDL plan without executing Cargo. Inspect the two source receipts, pin-only diff, generated U02/U03 plan text and unchanged probe before launch. If the landed design changes the scope, stop and reconcile rather than admitting this plan unchanged.
7. Provision the dependencies/toolchain below, then run `launch-hosted.sh`. The runner rechecks Linux, exact HEAD, dedicated clean branch, lockfile, patch hash and source checks before applying the overlay. It then checks toolchain, Cargo, system SDL, exact overlay paths/probe bytes, compilation, exact parent/intended selection, parent-green and intended-red in that order. It leaves the overlay uncommitted for inspection. Do not run a U02 fix or a broad test suite.
8. Retain artifacts even if the launch fails. Examine parent and red logs independently as described below. A zero Python-runner exit is necessary but not sufficient for admission. Return a handoff with observed outcomes or a specific prerequisite failure, without claiming unexecuted behavior.

## Hosted provisioning and static invocation

Use `ubuntu-24.04`, matching the explicit Linux runner in the build/parity jobs. The `rust` and `coverage` jobs use `ubuntu-latest` and provide the established system SDL dependency recipe:

```yaml
# Future job skeleton only. This is not a workflow installation or dispatch.
runs-on: ubuntu-24.04
steps:
  - uses: actions/checkout@v4
    with:
      ref: main
      fetch-depth: 0
  # Stage the ignored input files and actual landing.json here.
  # Set LANDED_U01_SHA from actual merge metadata, not a hard-coded value.
  - run: sudo apt-get update && sudo apt-get install --yes libasound2-dev libsdl2-dev pkg-config
  - uses: dtolnay/rust-toolchain@1.98.0
  # Run the shell sequence below after staging inputs/checking actual merge metadata.
  # Upload the listed evidence with actions/upload-artifact@v4 and if: always().
```

An actual future metadata query, if needed by the executor, is `gh pr view 1036 --repo acoliver/uqm --json number,state,baseRefName,mergedAt,mergeCommit`. It was NOT run here. Resolve its mergeCommit.oid into the required environment variable, then check out that commit on a dedicated branch. Avoid checkout credentials/global auth changes. No dispatch, push, branch creation or publication was performed in this preparation.

The job's staged input paths and actual merge metadata must be provided before this static sequence is used:

```bash
# Future disposable Ubuntu job ONLY. Required env: LANDED_U01_SHA,
# LANDING_JSON, INPUT_BUNDLE, SOURCE_FIT_JSON, PLAN_DIR (absolute paths).
set -euo pipefail
: "${LANDED_U01_SHA:?Actual merge SHA required}"
: "${LANDING_JSON:?Actual PR metadata required}"
: "${INPUT_BUNDLE:?}"
: "${SOURCE_FIT_JSON:?}"
: "${PLAN_DIR:?}"
[[ "$RUNNER_OS" == Linux && "$(uname -s)" == Linux ]]
git -C "$GITHUB_WORKSPACE" switch -c u02-parent-characterization --no-track "$LANDED_U01_SHA"
bash "$PLAN_DIR/rebind-hosted.sh"
# Inspect receipts/diff/scope before advancing. This may be a separate job step.
bash "$PLAN_DIR/launch-hosted.sh"
```

This is system SDL only: `cargo +1.98.0 test --locked -p uqm --lib --features test-support`, without `--no-default-features`. The default `audio_heart` stays enabled. No debug-process/native feature substitutions, target overrides, coverage instrumentation or feature unification through a workspace test invocation. The runner separately uses `--no-run`, exact parent listing, exact ignored intended listing, exact parent execution, then exact ignored intended execution with `--nocapture --test-threads=1`. Use its commands unchanged.

Use a fresh job without injected Git/Cargo configuration, fixture-changing overrides, Python optimization, ambient `UQM_*`, an existing process under test, or shared target cache. The runner removes inherited `UQM_*` and the named Rust flags/target variables, sets local `CARGO_TARGET_DIR`, two build jobs, no incremental build, dummy SDL audio/video, serial harness execution, local TMPDIR and CMake policy. Preserve these settings and the child isolation code. Do not preload a child marker, launch the child directly, bypass the exact-list stages, or make an empty selection pass.

No external content download is needed for this boundary: the unchanged child creates its own `content/version` containing exactly `0.8.0\n` and config directories. It verifies their VFS visibility, the acquired display checkpoint and later surviving directories. Do not replace the fixture with installed content, use a stub platform, remove asset assertions, or disable source/compile prerequisites. The exact failure boundary precedes media/input/kernel asset consumption. A compile-time missing tracked asset is a prerequisite failure, not the intended red. No native/GUI execution or Mac execution is part of this plan.

Bundled SDL is a separate optional parent-characterization job using the runner's `--sdl bundled`, `test-support,bundled-sdl` and the CI bundled dependencies (`cmake libasound2-dev pkg-config`, plus Linux platform packages where required by the existing game-build recipe). This system-only launch script must not silently switch modes. Use a fresh checkout/job for that mode: the runner requires a clean initial checkout and leaves an overlay, so invoking it again in the same dirty checkout is invalid. System success alone does not satisfy U02's broader system/bundled/no-device acceptance.

## One job, two independent tests

Yes, one disposable Ubuntu job can safely run parent-green and intended-red sequentially through ONE runner invocation. Each Cargo invocation starts a new test harness process. Each selected outer Rust test then starts the same test in a fresh child process, with a unique temporary cwd/HOME and the exact CHILD marker. The child observes the returned application while it remains alive, then exits. The parent characterization intentionally leaves the display live inside its child, which ends before intended-red starts. Sharing compiled artifacts between these two invocations does not share display/platform globals or fixture roots. Do not combine them into one in-process run, remove the child boundary, run them concurrently, or infer restart support.

There is no subprocess timeout in this retained runner. Use an ordinary hosted-job timeout for containment; a timeout/cancellation is incomplete evidence, never expected red. Do not add retries or repeat test executions to seek the desired outcome.

## Independent admission and log framing

### Parent-green

Require the parent stage's actual exit 0 and exact selection of:

`mainloop::launch_probe::tests::parent_error_return_keeps_display_but_retires_mounts`

The outer harness must run one selected test, name it as passing, and summarize `1 passed; 0 failed;`. Its child must return success. In successful isolation, child stdout is captured but NOT forwarded; only child stderr is forwarded after the isolation assertion succeeds. Therefore do not demand a second visible child success summary in parent.log. Require this exact child diagnostic in the raw parent log:

```text
U02 parent status=1, events=[ThreadAcquired, DirectoriesPrepared, DisplayAcquired, MountOwnersRetired], display_live=true, mounts_retired=true, directories_survive=true
```

The application return status is 1, while the child, outer harness and Cargo succeed. The diagnostic occurs after event sequence/same-thread/display checkpoint checks, live internal display, retired observed disk owners and surviving fixture-directory/version assertions. It observes dummy SDL state, not a visible window or OS unmount.

### Intended-red

Require the intended-red stage's actual Cargo exit **101**, exact ignored selection of:

`mainloop::launch_probe::tests::failed_launch_retires_only_acquired_services`

Require outer `running 1 test`, that named test's FAILED line/failure listing, and `0 passed; 1 failed;`. Inspect the outer isolation panic's embedded `child ...`, `stdout:` and `stderr:` sections. Child stdout contains its own one-test harness/failure summary. Child stderr must locate the failing equality assertion at `scope.events()` in the retained intended test, with these vectors:

```text
left: [ThreadAcquired, DirectoriesPrepared, DisplayAcquired, MountOwnersRetired]
right: [ThreadAcquired, DirectoriesPrepared, DisplayAcquired, TeardownStarted, GraphicsUninitReturned, DispatchClearReturned, MountOwnersRetired, ThreadRetirementReturned]
```

Preserve raw framing: nested child and outer summaries describe one selected test executed through isolation, not two separate selected tests. Do not sum their counts or parse the first summary without locating its harness. The child's failed event assertion causes the outer successful-child assertion to fail, which causes Cargo's 101. Build errors also yield 101, so the code alone is not evidence. Reject missing display checkpoint, compile/adapter failures, wrong selection, wrong failed assertion, or unrelated failure vectors. The runner rejects several of these but does not independently check red failed-test identity/count; human/raw-log inspection remains required.

The red child reaches and passes its application status-1 assertion and obtains events. It fails before display-absence, mount-retirement and surviving-directory assertions. Do not credit those later checks to red. Parent-green supplies its own separate mount/directory observations.

The Python runner internally accepts 101 only for intended-red and exits 0 if its own validations finish. `launch-hosted.sh` records the Python exit in runner-exit.txt; it must be 0 for completion. A Python exit 1, missing receipt, timeout, or missing log is not an expected 101. No `|| true` or whole-job `continue-on-error` should convert those failures into a successful characterization. A successful runner summary still requires the independent red examination above.

## Bounded artifact retention

Use `actions/upload-artifact@v4`, `if: always()`, `if-no-files-found: error`, short retention (the existing diagnostic convention is 3 days). Upload these paths, not target trees, Cargo caches, private Git objects or the whole checkout:

1. `tmp/orch/u02-hosted-parent/`: retain landing.json, prior-source-fit.json, pre-rebind-source.stdout, pre-rebind-source-checks.{json,md}, original Python files, pin-only-rebind.diff, print-only-plan.log, rebound-source.stdout, host-and-checkout.log, Cargo.toml, Cargo.lock, landed-ci.yaml, runner.log and runner-exit.txt.
2. From its `rebound-bundle/`, retain both rebound Python files, parent-characterization.patch, launch_probe.rs, retained-projected-receipt.json, u03-combined-characterization.patch, PLAN-U02-U03.md, RESULT-ADMISSION.md and generated source-checks.{json,md}. Exclude `rebound-bundle/private/`: those private objects/index are rebuildable. The launch reruns the checker, so preserve the separate pre-rebind receipt as well as the final checker receipt.
3. `tmp/u02-parent-characterization/system/result.json` and every stage log: `toolchain.log`, `cargo-version.log`, `sdl-version.log`, `overlay-check.log`, `overlay-apply.log`, `compile.log`, `parent-list.log`, `intended-list.log`, `parent.log`, `intended-red.log`. Do not upload the empty/rebuildable temp directory or rust/target. Keep failed/incomplete stage logs too.
4. This HANDOFF.md and both static shell files, plus a short executor admission note naming the actual landed SHA, SDL mode, separate parent/red verdicts and exact raw log references. Do not populate verdicts in advance.

The receipt's stages are written BEFORE their text is validated, so a recorded stage is not an admitted result. The final status must be `PARENT CHARACTERIZED; intended regression failed at the expected event-order assertion`, with runner exit 0 and independent evidence as above. Preserve raw files rather than rewritten or synthetic success excerpts. Successful print-only or syntax checks belong to preparation records only.

## Local preparation verification

See `static-verification.txt` for shell syntax, embedded Python AST checks and original-runner print-only validation. That print uses the original, stale PIN deliberately; it is not a rebound launch and proves no source fit or runtime outcome. No Cargo, builds, tests, native/GUI runs, remote operations, tracked edits, U02 fixes or merge waiting were performed. The pre-existing tracked `.llxprt/LLXPRT.md` modification was left untouched.
