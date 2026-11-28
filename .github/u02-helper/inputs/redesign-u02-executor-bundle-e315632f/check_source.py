#!/usr/bin/env python3
"""Read committed source and check the retained patch using private Git storage only."""
if not __debug__:
    raise SystemExit('Python optimization is unsupported; safety checks require assertions.')

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess

HERE = Path(__file__).resolve().parent
PIN = 'f925aa3175226c427a1583de2995c6406212e609'
OLD = '14457423848a780f89a1384929b8a92e1a2639a5'
PATCH_HASH = '27bc5b5dc49fe6d62f4c7893c9469f0f005ceba5ccef8d63faaa15b620a770ed'
PATHS = ['rust/src/mainloop/mod.rs', 'rust/src/mainloop/startup.rs',
         'rust/src/mainloop/teardown.rs', 'rust/src/app/runtime.rs',
         'rust/src/mainloop/launch_probe.rs']


def sha(data):
    return hashlib.sha256(data).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, default=HERE.parents[2])
    parser.add_argument('--revision', default=PIN)
    args = parser.parse_args()
    repo = args.repo.resolve()
    env = dict(os.environ, GIT_OPTIONAL_LOCKS='0', GIT_NO_REPLACE_OBJECTS='1')

    def git(*argv, private=False, ok=(0,)):
        result = subprocess.run(['git', '--no-optional-locks', '--no-replace-objects', *argv],
                                cwd=repo, env=private_env if private else env,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        assert result.returncode in ok, (argv, result.returncode, result.stderr.decode())
        return result

    def source(path, revision=args.revision):
        return git('show', f'{revision}:{path}').stdout

    def state():
        index = Path(git('rev-parse', '--path-format=absolute', '--git-path', 'index').stdout.decode().strip())
        return {'head': git('rev-parse', 'HEAD').stdout.decode().strip(),
                'index_sha256': sha(index.read_bytes()) if index.exists() else None,
                'refs_sha256': sha(git('show-ref').stdout),
                'tracked_status': git('status', '--porcelain=v1', '--untracked-files=no').stdout.decode(),
                'tracked_diff_sha256': sha(git('diff', '--no-ext-diff', '--binary', 'HEAD').stdout)}

    before = state()
    assert git('check-ignore', str(HERE)).returncode == 0
    revision = git('rev-parse', '--verify', f'{args.revision}^{{commit}}').stdout.decode().strip()
    patch_path = HERE / 'parent-characterization.patch'
    patch = patch_path.read_bytes()
    assert sha(patch) == PATCH_HASH
    retained = repo / 'tmp/orch/redesign-u02-on-u01-prep'
    receipt = json.loads((HERE / 'retained-projected-receipt.json').read_text())
    exact = []
    current_path = None
    # Check every old hunk line at its declared position, not Git's offset search.
    lines = patch.splitlines(keepends=True)
    i = 0
    while i < len(lines):
        if lines[i].startswith(b'+++ b/'):
            current_path = lines[i][6:].strip().decode()
        match = re.match(rb'@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@', lines[i])
        if not match:
            i += 1
            continue
        start = int(match[1])
        count = int(match[2] or b'1')
        new_count = int(match[4] or b'1')
        old_lines, new_lines = [], []
        i += 1
        while i < len(lines) and lines[i][:1] in (b' ', b'+', b'-') and not lines[i].startswith(b'--- '):
            if lines[i][:1] in (b' ', b'-'):
                old_lines.append(lines[i][1:])
            if lines[i][:1] in (b' ', b'+'):
                new_lines.append(lines[i][1:])
            i += 1
        assert len(old_lines) == count and len(new_lines) == new_count
        if count:
            original = source(current_path)
            assert original.splitlines(keepends=True)[start - 1:start - 1 + count] == old_lines, current_path
        else:
            assert git('ls-tree', revision, '--', current_path).stdout == b''
        exact.append({'path': current_path, 'old_start': start, 'old_count': count,
                      'new_count': new_count, 'exact_declared_preimage': True})
    assert {row['path'] for row in exact} == set(PATHS)
    preimages = []
    for path in PATHS[:-1]:
        assert source(path) == source(path, OLD), path
        preimages.append({'path': path, 'identical_to_retained_pin': True,
                          'blob': git('rev-parse', f'{revision}:{path}').stdout.decode().strip()})
    # Ownership premises must be inspected independently of patch applicability.
    ownership_paths = ['rust/crates/engine/src/io/vfs.rs',
                       'rust/crates/engine/src/resource/settings.rs',
                       'rust/src/game_init/kernel_abi.rs']
    ownership_equal = {path: source(path) == source(path, OLD) for path in ownership_paths}
    assert all(ownership_equal.values()), ownership_equal
    assert git('grep', '-n', 'MountSession', revision, '--', 'rust', ok=(0, 1)).returncode == 1
    storage = HERE / 'private'
    objects = storage / 'objects'
    objects.mkdir(parents=True, exist_ok=True)
    original_objects = git('rev-parse', '--path-format=absolute', '--git-path', 'objects').stdout.decode().strip()
    private_env = dict(env, GIT_INDEX_FILE=str(storage / 'index'),
                       GIT_OBJECT_DIRECTORY=str(objects),
                       GIT_ALTERNATE_OBJECT_DIRECTORIES=original_objects)
    git('read-tree', revision, private=True)
    apply_log = []
    for check in (True, False):
        argv = ['apply', '--cached', '--verbose', '--whitespace=error-all']
        if check:
            argv.append('--check')
        argv.append(str(patch_path))
        result = git(*argv, private=True)
        output = (result.stdout + result.stderr).decode()
        assert not re.search(r'offset|fuzz|warning|error', output, re.I), output
        apply_log.append({'argv': argv, 'exit_code': result.returncode, 'output': output})
    changed = git('diff', '--cached', '--name-only', revision, private=True).stdout.decode().splitlines()
    assert sorted(changed) == sorted(PATHS), changed
    module = git('show', ':rust/src/mainloop/launch_probe.rs', private=True).stdout
    assert module == (HERE / 'launch_probe.rs').read_bytes()
    u03_patch = HERE / 'u03-combined-characterization.patch'
    assert sha(u03_patch.read_bytes()) == 'fccb788c1a06342d48adff5894f00fed9f9e798de1dd61866d999745a20be73a'
    u03_path = 'rust/tests/typed_input_native.rs'
    assert source(u03_path) == source(u03_path, OLD)
    u03_result = git('apply', '--cached', '--verbose', '--check', '--whitespace=error-all',
                     str(u03_patch), private=True)
    u03_output = (u03_result.stdout + u03_result.stderr).decode()
    assert not re.search(r'offset|fuzz|warning|error', u03_output, re.I), u03_output
    assert git('diff', '--cached', '--name-only', revision, private=True).stdout.decode().splitlines() == changed
    checks = []
    snippets = []

    def check(path, label, needle):
        text = source(path).decode()
        assert needle in text, (label, path)
        start = text.index(needle)
        line = text[:start].count('\n') + 1
        checks.append({'label': label, 'path': path, 'line': line, 'exact_text_found': True})
        snippets.append(f'## {label}\n{revision}:{path}:{line}\n```rust\n{needle}\n```\n')

    check(PATHS[1], 'startup-local VFS and writable settings/bindings',
          '    let vfs = uqm_engine::io::Vfs::with_disk(uqm_engine::host::platform().disk());\n    let settings = Settings::default();\n    let mut bindings = Bindings::default();')
    check(PATHS[1], 'failure returns before Prepared publication',
          '    if !start_media(input, parsed, observer, &mut bindings, &content, &config) {\n        return Err(1);\n    }\n    Ok(Prepared {')
    check(PATHS[3], 'app startup error bypasses later teardown',
          '        match crate::mainloop::startup::initialize(runtime.input(), parsed, arguments, observer) {\n            Ok(prepared) => prepared,\n            Err(status) => return status.max(0),\n        };')
    check(ownership_paths[0], 'Vfs retains table and dirs without a reverse dirs link',
          'pub struct Vfs {\n    table: Arc<Mutex<Arc<MountTable>>>,\n    dirs: Arc<Mutex<Retained>>,\n}')
    check(ownership_paths[0], 'snapshots retain a mount table',
          '    pub fn snapshot(&self) -> Self {\n        Self {\n            table: MountView::Ready(self.table.snapshot()),\n            ..self.clone()\n        }\n    }')
    check(ownership_paths[2], 'catalog created after startup succeeds',
          '    let content = &prepared.content;\n    let mut catalog = uqm_engine::resource::CatalogBuilder::new(content.clone());')
    check('rust/crates/platform/src/lib.rs', 'production platform installation',
          'pub fn install(replay: bool) {\n    uqm_engine::host::install_platform(host::new(replay));\n}')
    check('rust/crates/platform/src/sdl/display.rs', 'production SDL software renderer',
          '        let mut canvas = window\n            .into_canvas()\n            .software()\n            .present_vsync()\n            .build()')
    check('rust/crates/platform/src/os/sdl.rs', 'base SDL has process-exit lifetime on parent',
          '/// Start SDL\'s video subsystem and report the library version. SDL is torn\n/// down by the OS at process exit.')
    check(PATHS[2], 'old shutdown calls input and audio unconditionally',
          'pub fn teardown_subsystems() {\n    uqm_engine::input_port::sdl_input::uninit_input();\n    uqm_engine::sound::audio_init::uninit_audio();')
    plan = source('dev-docs/design/idiomatic-rust-redesign/PLAN.md').decode()
    sections = plan[plan.index('### U02.'):plan.index('### U04.')]
    (HERE / 'PLAN-U02-U03.md').write_text(sections)
    (HERE / 'source-checks.md').write_text('# Published U01 source checks\n\nSource observations only. No Rust tools or runtime executed.\n\n' + '\n'.join(snippets))
    projected = receipt['projected_u01_head_tree']
    projected_available = git('cat-file', '-e', projected, ok=(0, 1, 128)).returncode == 0
    projected_diff = None
    if projected_available:
        projected_diff = git('diff', '--name-only', projected, revision).stdout.decode().splitlines()
    prior_unchanged = {}
    for name in ['parent-characterization.patch', 'launch_probe.rs', 'README.md', 'prepare.py', 'projected-head-check.json']:
        path = retained / name
        if path.exists():
            prior_unchanged[name] = sha(path.read_bytes())
    after = state()
    assert before == after, (before, after)
    report = {'status': 'PASS: source and strict private-index applicability only',
              'published_u01_commit': revision, 'published_u01_tree': git('rev-parse', f'{revision}^{{tree}}').stdout.decode().strip(),
              'retained_base_commit': OLD, 'retained_projected_tree': projected,
              'projected_tree_available_in_main_objects': projected_available,
              'published_vs_projected_changed_paths': projected_diff,
              'patch_sha256': sha(patch), 'preimages': preimages, 'exact_hunks': exact,
              'ownership_sources_unchanged_from_retained_pin': ownership_equal,
              'MountSession_absent': True, 'apply': apply_log, 'changed_paths': changed,
              'u03_characterization_source_only': {'path': u03_path, 'preimage_unchanged_from_retained_pin': True,
                   'patch_sha256': sha(u03_patch.read_bytes()), 'strict_check_on_u02_private_index': u03_output,
                   'applied': False, 'compiled': False, 'executed': False},
              'private_result_tree': git('write-tree', private=True).stdout.decode().strip(),
              'private_storage': {key: private_env[key] for key in ['GIT_INDEX_FILE', 'GIT_OBJECT_DIRECTORY', 'GIT_ALTERNATE_OBJECT_DIRECTORIES']},
              'source_checks': checks, 'retained_input_sha256': prior_unchanged,
              'real_state_before': before, 'real_state_after': after,
              'real_state_unchanged': before == after,
              'not_executed': ['Cargo', 'compilation', 'tests', 'game', 'native', 'parity', 'remote qualification', 'U02 correction', 'U03 admission']}
    (HERE / 'source-checks.json').write_text(json.dumps(report, indent=2) + '\n')
    print(report['status'])
    print(f'{len(exact)} exact hunks; {len(changed)} paths; {len(checks)} source checks; real checkout/index/refs unchanged.')


if __name__ == '__main__':
    main()
