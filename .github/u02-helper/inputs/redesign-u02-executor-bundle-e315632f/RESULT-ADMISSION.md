# Result admission: source-defined checks, no run evidence

Based only on `run_parent_offhost.py:18-48,78-135` and `launch_probe.rs:130-151,168-288`. No result.json or execution logs were inspected; nothing below claims an observed pass or failure.

## Prerequisites do not establish behavior

Without `--execute-off-host`, the runner prints `PLAN ONLY. No commands executed. Dedicated Linux checkout required at f925aa3175226c427a1583de2995c6406212e609` and returns. Printed commands are not execution evidence.

An executed `result.json` records each stage's `stage`, `argv`, `exit_code`, and `log` before validating its output. A row alone therefore does not establish admission. `toolchain`, `cargo-version`, conditional `sdl-version`, `overlay-check`, and `overlay-apply` are prerequisites. `compile` exit 0 means `--no-run` succeeded, not that a test ran. `parent-list` and `intended-list` exit 0 must each list exactly their selected fully qualified test followed by `: test`; listing the ignored intended test does not execute it.

## Green parent characterization

Require `parent` exit 0, `parent.log` containing `running 1 test`, `1 passed; 0 failed;`, and this exact diagnostic:

```text
U02 parent status=1, events=[ThreadAcquired, DirectoriesPrepared, DisplayAcquired, MountOwnersRetired], display_live=true, mounts_retired=true, directories_survive=true
```

The selected test is `mainloop::launch_probe::tests::parent_error_return_keeps_display_but_retires_mounts`. Its outer test requires the isolated child process to exit successfully. The diagnostic is emitted by that child only after asserting application return status 1 (not child exit status 1), the exact event sequence, same-thread events and a reached display checkpoint, `present::has_display()`, and retirement of the observed disk's strong owners. It also checks `content`, `config`, `config/save`, and `config/teams` remain directories and `content/version` remains `0.8.0\n`, before child exit and temporary-directory cleanup. The application remains alive during these observations.

“Live display” here is the internal `has_display()` observation under `SDL_VIDEODRIVER=dummy`, not a visible native window. Mount retirement is the weak-reference ownership assertion, not an OS-unmount claim. Directory survival is confined to this fixture and observation point.

## Intended red

Require `intended-red` exit 101 and inspect `intended-red.log` for the event equality assertion mismatch:

```text
left: [ThreadAcquired, DirectoriesPrepared, DisplayAcquired, MountOwnersRetired]
right: [ThreadAcquired, DirectoriesPrepared, DisplayAcquired, TeardownStarted, GraphicsUninitReturned, DispatchClearReturned, MountOwnersRetired, ThreadRetirementReturned]
```

The runner additionally rejects `1 passed; 0 failed;`, `display checkpoint was not reached`, and `could not compile`. These checks separate the expected event-order failure from some earlier failures, but are not a complete failed-test admission check.

**Check independently of the runner's summary:** the failed test must be `mainloop::launch_probe::tests::failed_launch_retires_only_acquired_services`, with `running 1 test`, its `... FAILED`/failure listing, and `0 passed; 1 failed;` in the applicable harness output. The runner does not assert that name or failed-test count in the red log. Confirm the left/right vectors belong to the child's event assertion, not unrelated text. The outer isolation assertion also fails and embeds child stdout/stderr, so both child and outer harness failure summaries may appear; do not add them as separate selected tests. Exit 101 alone is insufficient.

The red child's status-1 assertion precedes the event assertion. Its later assertions for display absence, mount retirement, and directory survival are not reached when that event assertion fails. They cannot be credited as red-run observations.

## Scope and later correction

The terminal result status `PARENT CHARACTERIZED; intended regression failed at the expected event-order assertion` means only that the runner's checks completed on its pinned parent. `FAILED OR INCOMPLETE: ...`, `NOT COMPLETED`, or an individual successful stage is not that result. Even the successful summary needs the independent red-log checks above.

Later U02 correction acceptance would require the intended test to execute and pass, including its teardown event order, display absence, mount retirement, and surviving-directory assertions. This parent-only runner explicitly expects that test to fail and is not a correction-acceptance runner. Broader failure boundaries, U02 acceptance, U03 admission, real-window behavior, and gameplay are outside this evidence. No actual execution or later correction acceptance is established by this note.
