#!/usr/bin/env python3
"""Validate an unpacked Anywhere test bundle and its QA resources."""
import hashlib
import json
from pathlib import Path
import plistlib
import re
import subprocess
import sys
import tempfile
import zipfile

QA = Path(__file__).resolve().parent


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(*arguments: str) -> None:
    subprocess.run(arguments, check=True, stdout=subprocess.DEVNULL)


def validate(qa: Path) -> dict:
    manifest = json.loads((qa / 'manifest.json').read_text(encoding='utf-8'))
    system = manifest['platform']
    if system not in ('macos', 'windows'):
        raise ValueError(f'Unsupported test-package platform: {system}')
    macos = system == 'macos'
    app = qa.parents[2] if macos else qa.parent
    executable = app / ('Contents/MacOS/Anywhere' if macos else 'Anywhere.exe')
    required = [
        executable,
        qa / 'README.md',
        qa / 'fixtures.py',
        qa / ('run-app.sh' if macos else 'run-app.py'),
    ]
    if macos:
        required += [
            app / 'Contents/Info.plist', qa / 'desktop-acceptance/run.py',
            app / 'Contents/Helpers/mac-desktop'
        ]
    missing = [str(path) for path in required if not path.is_file()]
    if missing:
        raise SystemExit(f'Missing test-package files: {missing}')

    with zipfile.ZipFile(qa / 'tools.zip') as archive:
        tools = archive.namelist()
        expected_tools = [
            name + ('' if macos else '.exe') for name in manifest['tools']
        ]
        tools_valid = (sorted(tools) == sorted(expected_tools) and
                       archive.testzip() is None)
    checks = {
        'schema': manifest.get('schema') == 1,
        'test_channel': manifest.get('channel') == 'test',
        'tools': tools_valid,
        'tools_hash': sha256(qa / 'tools.zip') == manifest.get('tools_sha256'),
    }
    if macos:
        info = plistlib.loads((app / 'Contents/Info.plist').read_bytes())
        sdk_name = manifest['plugin_sdk']['name']
        plugin_sdk = qa / sdk_name
        checks.update(
            bundle_id_matches=info.get(
                'CFBundleIdentifier') == 'dev.anywhere.launcher',
            test_channel=checks['test_channel'] and
            info.get('AnywhereBuildChannel') == 'test',
            test_flag=info.get('AnywhereTestPackage') is True,
            manifest_version=manifest.get('version') == info.get(
                'CFBundleShortVersionString'),
            manifest_build=manifest.get('build') == info.get('CFBundleVersion'),
            # The signed executable includes the resource seal for this manifest.
            # Its input hash is recorded here; codesign verifies the final bytes.
            source_executable=bool(
                re.fullmatch(r'[0-9a-f]{64}',
                             manifest.get('source_executable_sha256', ''))),
            plugin_sdk=Path(sdk_name).name == sdk_name and
            plugin_sdk.is_file() and
            sha256(plugin_sdk) == manifest['plugin_sdk']['sha256'],
            desktop_adapter=(app /
                             'Contents/Helpers/mac-desktop').stat().st_mode &
            0o111 != 0,
            run_script=(qa / 'run-app.sh').stat().st_mode & 0o111 != 0,
        )
    else:
        checks['executable'] = sha256(executable) == manifest.get(
            'executable_sha256')
    failed = [name for name, passed in checks.items() if not passed]
    if failed:
        raise SystemExit(f'Test-package metadata checks failed: {failed}')
    if macos:
        run('codesign', '--verify', '--deep', '--strict', str(app))
    return manifest


def main() -> int:
    manifest = validate(QA)
    if manifest['platform'] == 'macos':
        run(sys.executable, str(QA / 'desktop-acceptance/run.py'), 'list')
    with tempfile.TemporaryDirectory(prefix='anywhere-fixtures-') as directory:
        run(
            sys.executable,
            str(QA / 'fixtures.py'),
            str(Path(directory) / 'fixtures'),
            '--count',
            '4',
        )

    print(
        json.dumps(
            {
                'ok': True,
                'version': manifest['version'],
                'build': manifest['build'],
                'architecture': manifest['architecture'],
                'features': manifest['features'],
            },
            ensure_ascii=False,
            indent=2,
        ))
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
