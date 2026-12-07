#!/usr/bin/env python3
"""Build the formal Windows x64 MSI installer."""
import argparse
from pathlib import Path
import subprocess
import tempfile

from windows_packaging import (
    ROOT,
    build_installer,
    notice_paths,
    require_windows_x64,
)


def package(executable: Path, wix: Path) -> Path:
    executable = executable.resolve(strict=True)
    require_windows_x64(executable)
    output = ROOT / 'build/windows-release'
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as directory:
        installer = build_installer(
            wix.resolve(strict=True),
            executable,
            notice_paths(),
            Path(directory),
        )
        destination = output / installer.name
        installer.replace(destination)
    return destination


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('executable', type=Path)
    parser.add_argument('--wix', required=True, type=Path)
    args = parser.parse_args()
    try:
        print(package(args.executable, args.wix))
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f'{error}\n')


if __name__ == '__main__':
    main()
