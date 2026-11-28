#!/usr/bin/env python3
"""Retain only named raw files, at most 4 MiB each and 24 MiB total."""
import json
from pathlib import Path
import shutil
import sys

PER_FILE = 4 * 1024 * 1024
TOTAL = 24 * 1024 * 1024


def collect(workspace):
    root = Path(workspace).resolve()
    out = root / 'u02-artifacts'
    out.mkdir(exist_ok=True)
    paths = ['landing.json', 'helper/changed-paths.txt',
             'helper/.github/workflows/u02-hosted-parent.yaml']
    helper = root / 'helper/.github/u02-helper'
    # This list is part of the helper payload, not inferred from runtime output.
    declared = json.loads((helper / 'retained-inputs.json').read_text())
    paths.extend('helper/.github/u02-helper/' + p for p in declared)
    paths.extend('helper/.github/u02-helper/' + p for p in
                 ['hosted.sh', 'control.py', 'collect.py', 'retained-inputs.json', 'HANDOFF.md'])
    base = 'candidate/tmp/orch/u02-hosted-parent/'
    paths.extend(base + p for p in [
        'landing.json', 'prior-source-fit.json', 'pre-rebind-source.stdout',
        'pre-rebind-source-checks.json', 'pre-rebind-source-checks.md',
        'original-run_parent_offhost.py', 'original-check_source.py',
        'pin-only-rebind.diff', 'print-only-plan.log', 'rebound-source.stdout',
        'host-and-checkout.log', 'Cargo.toml', 'Cargo.lock', 'landed-ci.yaml',
        'runner.log', 'runner-exit.txt'])
    paths.extend(base + 'rebound-bundle/' + p for p in [
        'run_parent_offhost.py', 'check_source.py', 'parent-characterization.patch',
        'launch_probe.rs', 'retained-projected-receipt.json',
        'u03-combined-characterization.patch', 'PLAN-U02-U03.md',
        'RESULT-ADMISSION.md', 'source-checks.json', 'source-checks.md'])
    paths.extend('candidate/tmp/orch/u02-retained-transport/' + p
                 for p in ['install.json', 'read-only.json'])
    paths.extend('candidate/tmp/u02-parent-characterization/system/' + p for p in [
        'result.json', 'toolchain.log', 'cargo-version.log', 'sdl-version.log',
        'overlay-check.log', 'overlay-apply.log', 'compile.log', 'parent-list.log',
        'intended-list.log', 'parent.log', 'intended-red.log'])
    report = {'scope': 'Raw diagnostic collection only; independent parent/red admission required.',
              'per_file_limit': PER_FILE, 'total_limit': TOTAL,
              'copied': [], 'missing': [], 'rejected': []}
    used = sum(p.stat().st_size for p in out.rglob('*') if p.is_file())
    for relative in paths:
        path = root / relative
        if not path.exists():
            report['missing'].append(relative)
            continue
        if not path.is_file() or path.is_symlink() or path.resolve() != path:
            report['rejected'].append({'path': relative, 'reason': 'not an ordinary contained file'})
            continue
        size = path.stat().st_size
        # Reserve 128 KiB for bootstrap and this bounded collection report.
        if size > PER_FILE or used + size > TOTAL - 131072:
            report['rejected'].append({'path': relative, 'bytes': size, 'reason': 'size limit; not truncated'})
            continue
        dest = out / relative
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, dest)
        used += size
        report['copied'].append({'path': relative, 'bytes': size})
    report['copied_bytes_plus_bootstrap'] = used
    report['raw_logs_complete'] = not report['rejected'] and all(
        p in {row['path'] for row in report['copied']} for p in [
            base + 'runner-exit.txt',
            'candidate/tmp/u02-parent-characterization/system/result.json',
            'candidate/tmp/u02-parent-characterization/system/parent.log',
            'candidate/tmp/u02-parent-characterization/system/intended-red.log'])
    (out / 'collection.json').write_text(json.dumps(report, indent=2) + '\n')
    print('Collected named bounded diagnostics. Missing files remain explicitly incomplete.')
    if report['rejected']:
        raise SystemExit('Artifact limits/path checks rejected files; no complete admission is possible.')


if __name__ == '__main__':
    collect(sys.argv[1])
