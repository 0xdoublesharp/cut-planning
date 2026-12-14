"""Translate the compiler's actual remaining() bodies for the remnant proof."""
import os
from pathlib import Path
import runpy
import subprocess
import tempfile

root = Path(__file__).resolve().parents[1]
translator = runpy.run_path(str(root.parent / 'bin-packing/scripts/check-rust-proofs.py'))
proof = root / 'proofs/Remnant.lean'
for source in sorted(proof.parent.glob('*.lean')):
    translator['audit_lean_source'](source, source.read_text())
lean = ['elan', 'run', (root / 'proofs/lean-toolchain').read_text().strip(),
        'lean', *translator['LEAN_FLAGS']]
with tempfile.TemporaryDirectory(prefix='remnant-mir-') as directory:
    work = Path(directory)
    env = dict(os.environ, LEAN_PATH=directory)
    definitions = []
    for profile in ('dev', 'release'):
        mir = work / f'{profile}.mir'
        subprocess.run(['cargo', 'rustc', '-p', 'cut-planning', '--locked', '--lib',
                        '--no-default-features', '--features', 'two-d', '--profile', profile,
                        '--', f'--emit=mir={mir}'], cwd=root, check=True)
        definitions.append(translator['translate_mir'](
            mir.read_text(), profile, 'remaining', ('u32', 'u32', 'u32', 'bool'), 'Option<u32>'))
    translator['build_generated'](work, lean, env, 'RemnantRust', definitions)
    subprocess.run([*lean, str(proof)], cwd=work, env=env, check=True)
