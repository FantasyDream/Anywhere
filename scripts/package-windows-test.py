#!/usr/bin/env python3
"""Build the Windows x64 test ZIP with local acceptance resources."""
import argparse
import json
from pathlib import Path
import plistlib
import subprocess
import tempfile
import zipfile

from windows_packaging import (
    ROOT,
    notice_paths,
    require_windows_x64,
    sha256,
)

TOOLS = [
    'application_history_measure',
    'clipboard_history_measure',
    'file_result_memory',
    'file_search_measure',
    'hot_path_measure',
    'measure',
    'memory_measure',
    'web_sdk_conformance',
    'projection_measure',
    'task_detail_measure',
    'inspect_web_package',
    'platform',
]


def package(executable: Path,
            tools_dir: Path,
            legacy_webview: bool = False) -> tuple[Path, Path]:
    executable = executable.resolve(strict=True)
    require_windows_x64(executable)
    tools_dir = tools_dir.resolve(strict=True)
    missing = [
        name for name in TOOLS if not (tools_dir / (name + '.exe')).is_file()
    ]
    if missing:
        raise ValueError(f'test tools are missing: {missing}')
    for name in TOOLS:
        require_windows_x64(tools_dir / (name + '.exe'))

    output = ROOT / 'build/windows'
    output.mkdir(parents=True, exist_ok=True)
    archive_name = 'Anywhere-test-windows-x64.zip'
    checksum_name = archive_name + '.sha256'
    info = plistlib.loads(
        (ROOT / 'crates/anywhere-gpui/macos/Info.plist').read_bytes())
    commit = subprocess.check_output(['git', 'rev-parse', 'HEAD'],
                                     cwd=ROOT,
                                     text=True).strip()
    dirty = bool(
        subprocess.check_output(
            ['git', 'status', '--porcelain=v1', '--untracked-files=normal'],
            cwd=ROOT,
            text=True).strip())
    manifest = {
        'schema': 1,
        'channel': 'test',
        'platform': 'windows',
        'version': info['CFBundleShortVersionString'],
        'build': info['CFBundleVersion'],
        'architecture': 'x64',
        'commit': commit,
        'source_dirty': dirty,
        'executable_sha256': sha256(executable),
        'webview_free': not legacy_webview,
        'features': [
            'deterministic-fixtures',
            'measurement-tools',
            'isolated-data-launcher',
            'package-self-test',
            'source-provenance',
            *(('legacy-webview',) if legacy_webview else ()),
        ],
        'tools': TOOLS,
    }

    with tempfile.TemporaryDirectory(dir=output) as directory:
        staging = Path(directory)
        tools_archive = staging / 'tools.zip'
        with zipfile.ZipFile(tools_archive, 'w',
                             zipfile.ZIP_DEFLATED) as bundle:
            for tool in TOOLS:
                bundle.write(tools_dir / (tool + '.exe'), tool + '.exe')
        manifest['tools_sha256'] = sha256(tools_archive)
        archive = staging / archive_name
        with zipfile.ZipFile(archive, 'w', zipfile.ZIP_DEFLATED) as bundle:
            bundle.write(executable, 'Anywhere/Anywhere.exe')
            bundle.write(ROOT / 'LICENSE', 'Anywhere/LICENSE')
            bundle.write(ROOT / 'docs/windows.md', 'Anywhere/README.md')
            bundle.write(ROOT / 'scripts/test-package/WINDOWS.md',
                         'Anywhere/QA/README.md')
            bundle.write(ROOT / 'scripts/test-package/fixtures.py',
                         'Anywhere/QA/fixtures.py')
            for name in ('self_test.py', 'run-app.py'):
                bundle.write(ROOT / 'scripts/test-package' / name,
                             f'Anywhere/QA/{name}')
            bundle.writestr(
                'Anywhere/QA/manifest.json',
                json.dumps(manifest, ensure_ascii=False, indent=2) + '\n')
            bundle.write(tools_archive, 'Anywhere/QA/tools.zip')
            for notice in notice_paths():
                bundle.write(notice, f'Anywhere/Licenses/{notice.name}')
        with zipfile.ZipFile(archive) as bundle:
            if bundle.testzip() is not None:
                raise ValueError(
                    'Windows test archive failed its integrity check')
        archive_hash = sha256(archive)
        checksum = staging / checksum_name
        checksum.write_text(
            f'{archive_hash}  {archive_name}\n',
            encoding='ascii',
            newline='\n',
        )
        destination = output / archive_name
        destination_checksum = output / checksum_name
        archive.replace(destination)
        checksum.replace(destination_checksum)
    return destination, destination_checksum


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('executable', type=Path)
    parser.add_argument(
        '--tools-dir',
        type=Path,
        default=ROOT / 'target/x86_64-pc-windows-msvc/release/examples',
    )
    parser.add_argument(
        '--legacy-webview',
        action='store_true',
        help=
        'Record that the executable was built with --features legacy-webview',
    )
    args = parser.parse_args()
    try:
        archive, checksum = package(args.executable, args.tools_dir,
                                    args.legacy_webview)
        print(archive)
        print(checksum)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f'{error}\n')


if __name__ == '__main__':
    main()
