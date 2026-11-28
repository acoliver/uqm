#!/usr/bin/env python3
"""Opt-in Linux executor for the unchanged U01 parent plus retained test overlay.

Not run during preparation. This deliberately leaves the test overlay in the
executor's dedicated checkout for inspection; it never commits or publishes it.
"""
if not __debug__:
    raise SystemExit('Python optimization is unsupported; safety checks require assertions.')

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

PIN = 'f925aa3175226c427a1583de2995c6406212e609'
HERE = Path(__file__).resolve().parent
PARENT = 'mainloop::launch_probe::tests::parent_error_return_keeps_display_but_retires_mounts'
INTENDED = 'mainloop::launch_probe::tests::failed_launch_retires_only_acquired_services'
EXPECTED_PATHS = {'rust/src/mainloop/mod.rs', 'rust/src/mainloop/startup.rs',
                  'rust/src/mainloop/teardown.rs', 'rust/src/app/runtime.rs'}
DIAGNOSTIC = ('U02 parent status=1, events=[ThreadAcquired, DirectoriesPrepared, '
              'DisplayAcquired, MountOwnersRetired], display_live=true, '
              'mounts_retired=true, directories_survive=true')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, required=True)
    parser.add_argument('--sdl', choices=['system', 'bundled'], default='system')
    parser.add_argument('--execute-off-host', action='store_true')
    args = parser.parse_args()
    repo = args.repo.resolve()
    features = 'test-support' + (',bundled-sdl' if args.sdl == 'bundled' else '')
    base = ['cargo', '+1.98.0', 'test', '--locked', '-p', 'uqm', '--lib', '--features', features]
    commands = [base + ['--no-run'],
                base + [PARENT, '--', '--exact', '--list'],
                base + [INTENDED, '--', '--exact', '--ignored', '--list'],
                base + [PARENT, '--', '--exact', '--nocapture', '--test-threads=1'],
                base + [INTENDED, '--', '--exact', '--ignored', '--nocapture', '--test-threads=1']]
    if not args.execute_off_host:
        print('PLAN ONLY. No commands executed. Dedicated Linux checkout required at ' + PIN)
        print('Working directory: ' + str(repo / 'rust'))
        print(json.dumps(commands, indent=2))
        return
    assert sys.platform.startswith('linux'), 'This runner is for off-host Linux, not the reserved Mac.'
    assert repo != Path('/Volumes/XS1000/acoliver/projects/uqm'), 'Do not use the reserved checkout.'
    env = dict(os.environ, GIT_OPTIONAL_LOCKS='0', GIT_NO_REPLACE_OBJECTS='1')

    def git(*argv):
        return subprocess.check_output(['git', '--no-optional-locks', '--no-replace-objects', *argv], cwd=repo, env=env, text=True).strip()

    assert git('rev-parse', '--show-toplevel') == str(repo)
    assert git('rev-parse', 'HEAD') == PIN, 'Reconcile a changed/landed parent before using this pin-specific runner.'
    branch = git('branch', '--show-current')
    assert branch and branch not in {'main', 'ir/redesign-u01-owners'}, 'Use a dedicated characterization branch.'
    assert not git('status', '--porcelain'), 'Dedicated executor checkout must start clean.'
    assert (repo / 'rust/Cargo.lock').is_file()
    patch = HERE / 'parent-characterization.patch'
    assert hashlib.sha256(patch.read_bytes()).hexdigest() == '27bc5b5dc49fe6d62f4c7893c9469f0f005ceba5ccef8d63faaa15b620a770ed'
    # Only source checks here, before changing the dedicated executor checkout.
    subprocess.run([sys.executable, str(HERE / 'check_source.py'), '--repo', str(repo)], check=True, env=env)
    result_dir = repo / 'tmp/u02-parent-characterization' / args.sdl
    result_dir.mkdir(parents=True, exist_ok=False)
    (result_dir / 'temp').mkdir()
    (repo / 'tmp').mkdir(exist_ok=True)
    for key in list(env):
        if key.startswith('UQM_') or key in {'RUSTFLAGS', 'RUSTDOCFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'CARGO_BUILD_TARGET', 'CARGO_TARGET_DIR'}:
            env.pop(key)
    env.update(SDL_VIDEODRIVER='dummy', SDL_AUDIODRIVER='dummy',
               CARGO_TARGET_DIR=str(repo / 'rust/target'), CARGO_INCREMENTAL='0',
               CARGO_BUILD_JOBS='2', CARGO_TERM_COLOR='never', RUST_TEST_THREADS='1',
               TMPDIR=str(result_dir / 'temp'), CMAKE_POLICY_VERSION_MINIMUM='3.5')
    receipt = {'parent': PIN, 'branch': branch, 'sdl': args.sdl,
               'features': features, 'default_audio_heart': True,
               'patch_sha256': hashlib.sha256(patch.read_bytes()).hexdigest(),
               'scope': 'One post-display, pre-input error boundary only. No U02 acceptance or U03 admission.',
               'stages': [], 'status': 'NOT COMPLETED'}
    receipt_path = result_dir / 'result.json'

    def save():
        receipt_path.write_text(json.dumps(receipt, indent=2) + '\n')

    def stage(name, argv, accepted=(0,), cwd=None):
        path = result_dir / (name + '.log')
        with path.open('x') as log:
            log.write('command: ' + json.dumps(argv) + '\n')
            log.flush()
            result = subprocess.run(argv, cwd=cwd or repo / 'rust', env=env,
                                    stdout=log, stderr=subprocess.STDOUT)
        row = {'stage': name, 'argv': argv, 'exit_code': result.returncode, 'log': str(path)}
        receipt['stages'].append(row)
        save()
        assert result.returncode in accepted, f'{name}: inspect {path}; no qualification inferred.'
        return path.read_text()

    save()
    try:
        stage('toolchain', ['rustc', '+1.98.0', '-Vv'])
        stage('cargo-version', ['cargo', '+1.98.0', '-V'])
        if args.sdl == 'system':
            stage('sdl-version', ['pkg-config', '--modversion', 'sdl2'])
        for name, argv in [('overlay-check', ['git', 'apply', '--verbose', '--check', '--whitespace=error-all', str(patch)]),
                           ('overlay-apply', ['git', 'apply', '--verbose', '--whitespace=error-all', str(patch)])]:
            output = stage(name, argv, cwd=repo)
            assert not re.search(r'offset|fuzz|warning|error:', output, re.I)
        assert set(git('diff', '--name-only').splitlines()) == EXPECTED_PATHS
        assert not git('diff', '--cached', '--name-only')
        assert (repo / 'rust/src/mainloop/launch_probe.rs').read_bytes() == (HERE / 'launch_probe.rs').read_bytes()
        stage('compile', commands[0])
        for name, command, test in [('parent-list', commands[1], PARENT), ('intended-list', commands[2], INTENDED)]:
            text = stage(name, command)
            assert re.findall(r'^(.+): test$', text, re.M) == [test], f'Wrong or empty exact test selection: {name}'
        text = stage('parent', commands[3])
        assert 'running 1 test' in text and '1 passed; 0 failed;' in text
        assert DIAGNOSTIC in text, 'Child did not reach and pass all post-return observations.'
        # A Cargo/build/adapter failure is not the intended red regression.
        text = stage('intended-red', commands[4], accepted=(101,))
        assert '1 passed; 0 failed;' not in text
        assert re.search(r'left:\s*\[ThreadAcquired, DirectoriesPrepared, DisplayAcquired, MountOwnersRetired\]', text)
        assert re.search(r'right:\s*\[ThreadAcquired, DirectoriesPrepared, DisplayAcquired, TeardownStarted, GraphicsUninitReturned, DispatchClearReturned, MountOwnersRetired, ThreadRetirementReturned\]', text)
        assert 'display checkpoint was not reached' not in text
        assert 'could not compile' not in text
        assert git('rev-parse', 'HEAD') == PIN
        receipt['status'] = 'PARENT CHARACTERIZED; intended regression failed at the expected event-order assertion'
        print(receipt['status'])
    except BaseException as error:
        receipt['status'] = 'FAILED OR INCOMPLETE: ' + str(error)
        raise
    finally:
        save()


if __name__ == '__main__':
    main()
