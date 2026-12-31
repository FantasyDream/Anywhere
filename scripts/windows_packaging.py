#!/usr/bin/env python3
"""Shared Windows package preparation for dedicated release/test builders."""
import hashlib
from pathlib import Path
import plistlib
import re
import struct
import subprocess

from check_fonts import check_fonts

ROOT = Path(__file__).resolve().parent.parent


def require_windows_x64(executable: Path) -> None:
    with executable.open('rb') as binary:
        header = binary.read(64)
        if len(header) == 64 and header[:2] == b'MZ':
            offset, = struct.unpack_from('<I', header, 60)
            binary.seek(offset)
            if binary.read(6) == b'PE\0\0\x64\x86':
                check_fonts(executable)
                return
    raise ValueError('expected a Windows x64 Portable Executable')


def release_version() -> str:
    info = plistlib.loads(
        (ROOT / 'crates/anywhere-gpui/macos/Info.plist').read_bytes())
    version = info['CFBundleShortVersionString']
    if not re.fullmatch(r'(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)',
                        version):
        raise ValueError('MSI requires a three-part numeric release version')
    major, minor, build = map(int, version.split('.'))
    if major > 255 or minor > 255 or build > 65535:
        raise ValueError('release version exceeds MSI ProductVersion limits')
    return version


def notice_paths() -> list[Path]:
    return sorted((ROOT / 'resources' / 'licenses').glob('*.txt'))


def build_installer(wix: Path, executable: Path, notices: list[Path],
                    staging: Path) -> Path:
    version = release_version()
    notices_path = staging / 'ThirdPartyNotices.txt'
    notices_path.write_text('\n\n'.join(
        f'{path.name}\n\n{path.read_text(encoding="utf-8")}'
        for path in notices),
                            encoding='utf-8')

    license_text = (ROOT / 'LICENSE').read_text(encoding='ascii')
    for char in r'\{}':
        license_text = license_text.replace(char, '\\' + char)
    license_rtf = staging / 'License.rtf'
    license_rtf.write_text(r'{\rtf1\ansi ' +
                           license_text.replace('\n', '\\par\n') + '}',
                           encoding='ascii')

    installer = staging / 'Anywhere-windows-x64.msi'
    subprocess.run([
        wix,
        'build',
        '-arch',
        'x64',
        '-ext',
        'WixToolset.UI.wixext',
        '-d',
        f'ReleaseVersion={version}',
        '-d',
        f'Executable={executable}',
        '-d',
        f'RepoRoot={ROOT}',
        '-d',
        f'Notices={notices_path}',
        '-d',
        f'LicenseRtf={license_rtf}',
        '-o',
        installer,
        ROOT / 'crates/anywhere-gpui/windows/Anywhere.wxs',
    ],
                   cwd=ROOT,
                   check=True)
    return installer


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open('rb') as source:
        for block in iter(lambda: source.read(1024 * 1024), b''):
            digest.update(block)
    return digest.hexdigest()
