#!/usr/bin/env python3
"""Install/check a bounded source pack in ignored storage, isolated from local objects."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

HERE = Path(__file__).resolve().parent
PACK_SHA256 = '01f9e9d13d3cc528f22ce5f6de8e8b922214d9287e4b988a62b430182d368469'
MANIFEST_SHA256 = 'ab3299d22b8dbe2611d4d99bd14142982426e9828e857b2a2b402c06d3450f1c'


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, required=True)
    parser.add_argument('--objects', type=Path, required=True)
    parser.add_argument('--install', action='store_true', help='Create fresh ignored objects storage; otherwise read-only.')
    args = parser.parse_args()
    repo, objects = args.repo.resolve(), args.objects.resolve()
    require(objects.is_relative_to(repo / 'tmp/orch'), 'Objects must be inside this checkout tmp/orch.')
    require(not any(c in str(objects) for c in ':\n"'), 'Unsupported alternate path syntax.')
    for key in ('GIT_OBJECT_DIRECTORY', 'GIT_ALTERNATE_OBJECT_DIRECTORIES', 'GIT_INDEX_FILE',
                'GIT_DIR', 'GIT_COMMON_DIR', 'GIT_WORK_TREE'):
        require(key not in os.environ, f'Unset {key} before isolated installation/check.')
    env = dict(os.environ, GIT_OPTIONAL_LOCKS='0', GIT_NO_REPLACE_OBJECTS='1',
               GIT_NO_LAZY_FETCH='1', GIT_TERMINAL_PROMPT='0',
               GIT_OBJECT_DIRECTORY=str(objects), GIT_ALTERNATE_OBJECT_DIRECTORIES='')

    def git(*argv, data=None, allow_failure=False):
        result = subprocess.run(['git', '--no-optional-locks', '--no-replace-objects', *argv],
                                cwd=repo, env=env, input=data,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        require(allow_failure or result.returncode == 0,
                f'Git failed: {argv}: {result.returncode}: {result.stderr.decode()}')
        return result

    metadata_env = {key: value for key, value in env.items()
                    if key not in {'GIT_OBJECT_DIRECTORY', 'GIT_ALTERNATE_OBJECT_DIRECTORIES'}}
    ignored = subprocess.run(['git', '--no-optional-locks', 'check-ignore', str(objects)],
                             cwd=repo, env=metadata_env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    require(ignored.returncode == 0, 'Destination is not ignored: ' + ignored.stderr.decode())
    manifest_bytes = (HERE / 'manifest.json').read_bytes()
    require(sha(manifest_bytes) == MANIFEST_SHA256, 'Manifest digest mismatch.')
    manifest = json.loads(manifest_bytes)
    pack = (HERE / 'retained-source.pack').read_bytes()
    require(sha(pack) == PACK_SHA256 == manifest['pack']['sha256'], 'Pack digest mismatch.')
    require(len(pack) == manifest['pack']['bytes'], 'Pack size mismatch.')
    require(pack[:4] == b'PACK' and int.from_bytes(pack[4:8], 'big') == 2, 'Unexpected pack format.')
    require(int.from_bytes(pack[8:12], 'big') == len(manifest['objects']) == 21, 'Wrong object count.')
    checksum = pack[-20:].hex()
    require(hashlib.sha1(pack[:-20]).digest() == pack[-20:] and
            checksum == manifest['pack']['git_pack_checksum'], 'Git pack checksum mismatch.')
    old = manifest['retained_commit']
    before_import = None
    if args.install:
        objects.mkdir(parents=True, exist_ok=False)
        before_import = git('cat-file', '-e', old, allow_failure=True).returncode
        require(before_import != 0, 'Empty isolated database unexpectedly resolves OLD.')
        git('index-pack', '--stdin', '--index-version=2', '--no-rev-index', data=pack)
    require(objects.is_dir(), 'Object database does not exist.')
    expected_files = {f'pack/pack-{checksum}.pack', f'pack/pack-{checksum}.idx'}
    actual_files = {str(p.relative_to(objects)) for p in objects.rglob('*') if p.is_file()}
    require(actual_files == expected_files, f'Unexpected object database contents: {actual_files}')
    require(not any(p.is_symlink() for p in objects.rglob('*')), 'No symlinks permitted in isolated storage.')
    installed = objects / 'pack' / f'pack-{checksum}.pack'
    require(sha(installed.read_bytes()) == PACK_SHA256, 'Installed pack mismatch.')
    verify = git('verify-pack', '-v', str(installed.with_suffix('.idx'))).stdout.decode()
    inventory = {}
    for line in verify.splitlines():
        fields = line.split()
        if len(fields) >= 2 and len(fields[0]) == 40:
            require(len(fields) == 5, f'Unexpected delta object: {line}')
            inventory[fields[0]] = (fields[1], int(fields[2]))
    require(inventory == {o['oid']: (o['type'], o['bytes']) for o in manifest['objects']},
            'Installed pack inventory mismatch.')
    for item in manifest['objects']:
        data = git('cat-file', item['type'], item['oid']).stdout
        require(len(data) == item['bytes'] and sha(data) == item['sha256'], f'Object bytes mismatch: {item}')
        raw = f"{item['type']} {len(data)}\0".encode() + data
        require(hashlib.sha1(raw).hexdigest() == item['oid'], f'Object ID mismatch: {item}')
    reads = []
    for item in manifest['files']:
        spec = f"{old}:{item['path']}"
        data = git('show', spec).stdout
        oid = git('rev-parse', spec).stdout.decode().strip()
        require(oid == item['blob'] and len(data) == item['bytes'] and sha(data) == item['sha256'],
                f'OLD:path bytes mismatch: {spec}')
        reads.append(dict(item, verified=True))
    absent = {}
    controls = manifest['excluded_controls']
    for name in ('parent', 'tested_candidate', 'projected_tree'):
        code = git('cat-file', '-e', controls[name], allow_failure=True).returncode
        require(code != 0, f'Unexpected local object fallback for {name}.')
        absent[name] = {'oid': controls[name], 'exit_code': code}
    spec = f"{old}:{controls['untransported_path']}"
    code = git('show', spec, allow_failure=True).returncode
    require(code != 0, 'Unexpected resolution of untransported file.')
    absent['untransported_path'] = {'spec': spec, 'exit_code': code}
    print(json.dumps({'status': 'PASS: isolated retained-source transport only',
                      'mode': 'install' if args.install else 'read-only',
                      'objects': str(objects), 'pack_sha256': PACK_SHA256,
                      'manifest_sha256': MANIFEST_SHA256,
                      'before_import_old_exit_code': before_import,
                      'verified_object_count': len(inventory), 'verified_reads': reads,
                      'absent_without_local_fallback': absent,
                      'projected_summary': {'available': False, 'changed_paths': None,
                                            'optional': True},
                      'landing_pin_selected': False}, indent=2))


if __name__ == '__main__':
    main()
