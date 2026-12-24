#!/usr/bin/env python3
"""Build the formal Windows x64 MSI installer."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from windows_packaging import (
    ROOT,
    build_installer,
    notice_paths,
    release_version,
    require_windows_x64,
    sha256,
)


def package(executable: Path,
            wix: Path,
            development_preview: bool = False,
            legacy_webview: bool = False) -> Path:
    executable = executable.resolve(strict=True)
    require_windows_x64(executable)
    output = ROOT / ('build/windows-preview'
                     if development_preview else 'build/windows-release')
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as directory:
        installer = build_installer(
            wix.resolve(strict=True),
            executable,
            notice_paths(),
            Path(directory),
        )
        destination = output / ('Anywhere-preview-windows-x64.msi'
                                if development_preview else installer.name)
        if development_preview:
            commit = subprocess.check_output(['git', 'rev-parse', 'HEAD'],
                                             cwd=ROOT,
                                             text=True).strip()
            provenance = {
                'channel': 'preview',
                'version': release_version(),
                'commit': commit,
                'architecture': 'x64',
                'webview_free': not legacy_webview,
                'signing': 'unsigned (development preview)',
                'installer_sha256': sha256(installer),
                'executable_sha256': sha256(executable),
            }
            checksum = Path(directory) / (destination.name + '.sha256')
            checksum.write_text(
                f"{provenance['installer_sha256']}  {destination.name}\n",
                encoding='ascii',
                newline='\n')
            metadata = Path(
                directory) / 'package-provenance-preview-windows-x64.json'
            metadata.write_text(json.dumps(provenance, indent=2) + '\n',
                                encoding='utf-8')
        installer.replace(destination)
        if development_preview:
            checksum.replace(output / checksum.name)
            metadata.replace(output / metadata.name)
    return destination


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('executable', type=Path)
    parser.add_argument('--wix', required=True, type=Path)
    parser.add_argument(
        '--development-preview',
        action='store_true',
        help='Write separately named unsigned preview artifacts and provenance')
    parser.add_argument(
        '--legacy-webview',
        action='store_true',
        help=
        'Record that the executable was built with --features legacy-webview')
    args = parser.parse_args()
    try:
        print(
            package(args.executable, args.wix, args.development_preview,
                    args.legacy_webview))
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f'{error}\n')


if __name__ == '__main__':
    main()
