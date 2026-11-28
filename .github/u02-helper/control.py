#!/usr/bin/env python3
"""Read-only helper-path and fresh rebind inspection; never invokes Cargo."""
import difflib
import json
import os
from pathlib import Path
import sys


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def check_helper(path):
    paths = Path(path).read_text().splitlines()
    require(paths and all(p == '.github/workflows/u02-hosted-parent.yaml' or
                         p.startswith('.github/u02-helper/') for p in paths),
            'Helper commit changed a path outside its isolated payload/workflow')


def check_rebind(repo):
    sha = os.environ['LANDED_U01_SHA']
    out = Path(repo) / 'tmp/orch/u02-hosted-parent'
    bundle = out / 'rebound-bundle'
    original = Path(repo) / 'tmp/orch/inputs/redesign-u02-executor-bundle-e315632f'
    receipts = [out / 'pre-rebind-source-checks.json', bundle / 'source-checks.json']
    for path in receipts:
        receipt = json.loads(path.read_text())
        require(receipt['published_u01_commit'] == sha and receipt['real_state_unchanged']
                and receipt['MountSession_absent']
                and all(receipt['ownership_sources_unchanged_from_retained_pin'].values()),
                'Fresh receipt failed source/ownership/state checks')
        require(len(receipt['exact_hunks']) == 10 and len(receipt['changed_paths']) == 5
                and len(receipt['source_checks']) == 10,
                'Fresh source scope changed')
        require(all(h['exact_declared_preimage'] for h in receipt['exact_hunks']),
                'Nonexact declared preimage')
        require(not receipt['u03_characterization_source_only']['applied']
                and not receipt['u03_characterization_source_only']['compiled']
                and not receipt['u03_characterization_source_only']['executed'],
                'U03 must remain source-only')
    expected_diff = []
    for name in ['check_source.py', 'run_parent_offhost.py']:
        before = (original / name).read_text()
        old = "PIN = 'f925aa3175226c427a1583de2995c6406212e609'"
        require(before.count(old) == 1, 'Original PIN assignment changed')
        after = before.replace(old, f"PIN = '{sha}'", 1)
        require((bundle / name).read_text() == after, 'Change beyond PIN-only rebind')
        require((out / ('original-' + name)).read_bytes() == (original / name).read_bytes(),
                'Retained original Python bytes changed')
        expected_diff.extend(difflib.unified_diff(before.splitlines(True), after.splitlines(True),
                             fromfile='original/' + name, tofile='rebound/' + name))
    require((out / 'pin-only-rebind.diff').read_text() == ''.join(expected_diff),
            'PIN-only diff is not exact')
    for name in ['parent-characterization.patch', 'launch_probe.rs',
                 'retained-projected-receipt.json', 'u03-combined-characterization.patch',
                 'PLAN-U02-U03.md', 'RESULT-ADMISSION.md']:
        require((bundle / name).read_bytes() == (original / name).read_bytes(),
                'Retained guard/probe/patch bytes changed: ' + name)
    plan = (out / 'print-only-plan.log').read_text()
    lines = plan.splitlines()
    require(lines[0] == 'PLAN ONLY. No commands executed. Dedicated Linux checkout required at ' + sha,
            'Printed runner pin changed')
    require(lines[1] == 'Working directory: ' + str(Path(repo) / 'rust'),
            'Printed working directory changed')
    base = ['cargo', '+1.98.0', 'test', '--locked', '-p', 'uqm', '--lib', '--features', 'test-support']
    parent = 'mainloop::launch_probe::tests::parent_error_return_keeps_display_but_retires_mounts'
    intended = 'mainloop::launch_probe::tests::failed_launch_retires_only_acquired_services'
    expected = [base + ['--no-run'], base + [parent, '--', '--exact', '--list'],
                base + [intended, '--', '--exact', '--ignored', '--list'],
                base + [parent, '--', '--exact', '--nocapture', '--test-threads=1'],
                base + [intended, '--', '--exact', '--ignored', '--nocapture', '--test-threads=1']]
    require(json.loads('\n'.join(lines[2:])) == expected, 'Printed test commands changed')
    require(not (Path(repo) / 'tmp/u02-parent-characterization').exists(),
            'Old runtime output is present')
    print('Fresh source/PIN/probe/command inspection passed. No runtime result established.')


if __name__ == '__main__':
    require(len(sys.argv) == 3, 'usage: control.py check-helper PATH | check-rebind REPO')
    if sys.argv[1] == 'check-helper':
        check_helper(sys.argv[2])
    elif sys.argv[1] == 'check-rebind':
        check_rebind(sys.argv[2])
    else:
        raise SystemExit('Unknown operation')
