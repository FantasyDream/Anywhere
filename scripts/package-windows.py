#!/usr/bin/env python3
"""Build the portable Windows x64 ZIP and optionally a WiX MSI."""
import argparse
import hashlib
from pathlib import Path
import plistlib
import re
import struct
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent.parent


def require_windows_x64(executable):
    with executable.open('rb') as binary:
        header = binary.read(64)
        if len(header) == 64 and header[:2] == b'MZ':
            offset, = struct.unpack_from('<I', header, 60)
            binary.seek(offset)
            if binary.read(6) == b'PE\0\0\x64\x86':
                return
    raise ValueError('expected a Windows x64 Portable Executable')


def build_installer(wix, executable, notices, staging):
    with (ROOT / 'crates/anywhere-gpui/macos/Info.plist').open('rb') as source:
        version = plistlib.load(source)['CFBundleShortVersionString']
    if not re.fullmatch(r'(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)',
                        version):
        raise ValueError('MSI requires a three-part numeric release version')
    major, minor, build = map(int, version.split('.'))
    if major > 255 or minor > 255 or build > 65535:
        raise ValueError('release version exceeds MSI ProductVersion limits')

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
        wix, 'build', '-arch', 'x64', '-ext', 'WixToolset.UI.wixext', '-d',
        f'ReleaseVersion={version}', '-d', f'Executable={executable}', '-d',
        f'RepoRoot={ROOT}', '-d', f'Notices={notices_path}', '-d',
        f'LicenseRtf={license_rtf}', '-o', installer,
        ROOT / 'crates/anywhere-gpui/windows/Anywhere.wxs'
    ],
                   cwd=ROOT,
                   check=True)
    return installer


def package(executable, wix=None):
    require_windows_x64(executable)
    output = ROOT / 'build' / ('windows-release' if wix else 'windows')
    if output.resolve() != output:
        raise ValueError('Windows package output must stay under build/')
    output.mkdir(parents=True, exist_ok=True)
    archive_name = 'Anywhere-windows-x64.zip'
    checksum_name = archive_name + '.sha256'
    notices = sorted((ROOT / 'resources' / 'licenses').glob('*.txt'))

    with tempfile.TemporaryDirectory(dir=output) as temp:
        staging = Path(temp)
        archive = staging / archive_name
        with zipfile.ZipFile(archive, 'w', zipfile.ZIP_DEFLATED) as bundle:
            bundle.write(executable, 'Anywhere/Anywhere.exe')
            bundle.write(ROOT / 'LICENSE', 'Anywhere/LICENSE')
            bundle.write(ROOT / 'docs' / 'windows.md', 'Anywhere/README.md')
            for notice in notices:
                bundle.write(notice, f'Anywhere/Licenses/{notice.name}')
        with zipfile.ZipFile(archive) as bundle:
            if bundle.testzip() is not None:
                raise ValueError('Windows archive failed its integrity check')

        digest = hashlib.sha256()
        with archive.open('rb') as source:
            for block in iter(lambda: source.read(1024 * 1024), b''):
                digest.update(block)
        checksum = staging / checksum_name
        checksum.write_text(f'{digest.hexdigest()}  {archive_name}\n',
                            encoding='ascii',
                            newline='\n')
        if wix:
            installer = build_installer(wix, executable.resolve(), notices,
                                        staging)
            (output / (installer.name + '.sha256')).unlink(missing_ok=True)
            (output /
             'package-provenance-windows-x64.json').unlink(missing_ok=True)
            installer.replace(output / installer.name)
        archive.replace(output / archive_name)
        checksum.replace(output / checksum_name)
    return output / archive_name


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('executable', type=Path)
    parser.add_argument('--wix',
                        type=Path,
                        help='WiX CLI with the UI extension')
    args = parser.parse_args()
    try:
        print(package(args.executable,
                      args.wix.resolve() if args.wix else None))
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f'{error}\n')


if __name__ == '__main__':
    main()
