#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${CARGO_TARGET_DIR:?Set an absolute target directory}"
: "${TMPDIR:?Set TMPDIR to an output directory}"
unset CUT_PLANNING_PROOFS
python3 -B - <<'PY'
from argparse import Namespace
from pathlib import Path
import json, os, runpy, tempfile

report = runpy.run_path('../bin-packing/scripts/check-coverage.py')
args = Namespace(toolchain=os.getenv('COVERAGE_TOOLCHAIN', report['DEFAULT_TOOLCHAIN']),
                 jobs=int(os.getenv('COMPUTE_JOBS', '2')),
                 output_dir=Path(tempfile.mkdtemp(prefix='workshop-coverage.')),
                 target_dir=Path(os.environ['CARGO_TARGET_DIR']) / 'coverage',
                 min_lines=float(os.getenv('MIN_LINES', '99')),
                 min_branches=float(os.getenv('MIN_BRANCHES', '99')))
try:
    report['measure'](args, Path.cwd(), 'src', 'cut-planning')
finally:
    # Include the counts even when the minimum fails.
    path = args.output_dir / 'summary.json'
    if os.getenv('GITHUB_STEP_SUMMARY') and path.exists():
        totals = json.loads(path.read_text())['production_core']
        with open(os.environ['GITHUB_STEP_SUMMARY'], 'a') as out:
            print('### Production Rust coverage\n', file=out)
            print('| Metric | Covered | Coverage | Minimum |\n|---|---:|---:|---:|', file=out)
            for key, metric, floor in [('lines', 'line', args.min_lines), ('branches', 'branch', args.min_branches)]:
                print(f'| {key.title()} | {totals[key + "_hit"]}/{totals[key]} | '
                      f'{totals[metric + "_percent"]:.2f}% | {floor:g}% |', file=out)
PY
