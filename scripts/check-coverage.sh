#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${CARGO_TARGET_DIR:?Set an absolute target directory}"
: "${TMPDIR:?Set TMPDIR to an output directory}"
unset CUT_PLANNING_PROOFS
python3 -B - <<'PY'
from argparse import Namespace
from pathlib import Path
import os, runpy, tempfile

report = runpy.run_path('../bin-packing/scripts/check-coverage.py')
args = Namespace(toolchain='nightly', jobs=int(os.getenv('COMPUTE_JOBS', '2')),
                 output_dir=Path(tempfile.mkdtemp(prefix='workshop-coverage.')),
                 target_dir=Path(os.environ['CARGO_TARGET_DIR']) / 'coverage',
                 min_lines=float(os.getenv('MIN_LINES', '95')),
                 min_branches=float(os.getenv('MIN_BRANCHES', '80')))
report['measure'](args, Path.cwd(), 'src', 'cut-planning')
PY
