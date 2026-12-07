#!/usr/bin/env python3
"""Run the Windows test executable with fresh data, fixtures, and logs."""
import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile

QA = Path(__file__).resolve().parent


def environment(root: Path, preview: bool) -> dict[str, str]:
    result = {
        key: value
        for key, value in os.environ.items()
        if not key.upper().startswith('ANYWHERE_')
    }
    result.update(
        ANYWHERE_DATA_DIR=str(root / 'data'),
        ANYWHERE_PLUGIN_DIR=str(root / 'plugins'),
        RUST_LOG=os.environ.get('RUST_LOG',
                                'anywhere_gpui=debug,anywhere_core=info'),
    )
    if preview:
        result['ANYWHERE_PREVIEW'] = '1'
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--preview', action='store_true')
    args = parser.parse_args()
    executable = QA.parent / 'Anywhere.exe'
    if not executable.is_file():
        parser.error(
            'Run this launcher inside an unpacked Windows test package.')
    root = Path(tempfile.mkdtemp(prefix='anywhere-test-')).resolve()
    for name in ('data', 'plugins', 'logs'):
        (root / name).mkdir()
    subprocess.run([
        sys.executable,
        str(QA / 'fixtures.py'),
        str(root / 'fixtures'), '--count', '32'
    ],
                   check=True,
                   stdout=subprocess.DEVNULL)
    print(f'Test root: {root}\nLogs: {root / "logs"}', flush=True)
    with (root / 'logs/background.log').open('wb') as log:
        return subprocess.call([str(executable)],
                               env=environment(root, args.preview),
                               stdout=log,
                               stderr=subprocess.STDOUT)


if __name__ == '__main__':
    raise SystemExit(main())
