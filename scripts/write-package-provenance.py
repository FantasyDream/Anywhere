#!/usr/bin/env python3
"""Record the immutable source and signing status of a macOS CI package."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import subprocess
import sys

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('app', type=Path)
parser.add_argument('--app-notarization', type=Path)
parser.add_argument('--installer-notarization', type=Path)
parser.add_argument('--disk-image-notarization', type=Path)
parser.add_argument('--development-preview', action='store_true')
args = parser.parse_args()
app = args.app.resolve()
info = plistlib.loads((app / 'Contents/Info.plist').read_bytes())
commit = subprocess.check_output(['git', 'rev-parse', 'HEAD'],
                                 text=True).strip()
if os.environ.get('GITHUB_SHA') != commit:
    sys.exit('The checkout does not match the workflow source commit.')
executable = app / 'Contents/MacOS' / info['CFBundleExecutable']
architecture = subprocess.check_output(['lipo', '-archs', executable],
                                       text=True).strip()
if architecture != subprocess.check_output(['uname', '-m'], text=True).strip():
    sys.exit('The macOS binary does not match the runner architecture.')
test_archive = app.with_name(f'{app.stem}-macos-{architecture}.zip')
prefix = 'Anywhere-preview-macos' if args.development_preview else 'Anywhere-macos'
installer = app.with_name(f'{prefix}-{architecture}.pkg')
disk_image = app.with_name(f'{prefix}-{architecture}.dmg')


def sha256(path):
    digest = hashlib.sha256()
    with path.open('rb') as source:
        for block in iter(lambda: source.read(1024 * 1024), b''):
            digest.update(block)
    return digest.hexdigest()


def signature(path):
    return subprocess.check_output(
        ['codesign', '-dv', '--verbose=4', path],
        text=True,
        stderr=subprocess.STDOUT,
    )


result = {
    'version':
        info['CFBundleShortVersionString'],
    'build':
        info['CFBundleVersion'],
    'commit':
        commit,
    'architecture':
        architecture,
    'executable_sha256':
        sha256(executable),
    'workflow':
        f"{os.environ['GITHUB_SERVER_URL']}/{os.environ['GITHUB_REPOSITORY']}/actions/runs/{os.environ['GITHUB_RUN_ID']}",
}
app_signature = signature(app)
subprocess.run(['codesign', '--verify', '--deep', '--strict', app], check=True)
authority = next((line.removeprefix('Authority=')
                  for line in app_signature.splitlines()
                  if line.startswith('Authority=')), 'unknown signer')
development_signing = ('Anywhere CI Development (self-signed; not notarized)'
                       if authority == 'Anywhere CI Development' else
                       f'Development test package ({authority}; not notarized)')
if args.development_preview:
    if app.stem != 'Anywhere' or not installer.is_file(
    ) or not disk_image.is_file():
        sys.exit(
            'Preview installers require Anywhere.app and both PKG and DMG.')
    if info.get('AnywhereTestPackage') or (app /
                                           'Contents/Resources/QA').exists():
        sys.exit('Preview installers cannot contain QA resources.')
    if authority == 'unknown signer':
        sys.exit('Preview installers require a persistent signing identity.')
    if args.installer_notarization or args.disk_image_notarization:
        sys.exit('Development preview provenance cannot claim notarization.')
    result.update(channel='preview',
                  signing=development_signing,
                  installer_signing='unsigned',
                  installer_sha256=sha256(installer),
                  disk_image_sha256=sha256(disk_image))
elif app.stem == 'Anywhere':
    if not installer.is_file() or not disk_image.is_file():
        sys.exit('A release package must contain both PKG and DMG.')
    result.update(
        channel='release',
        installer_sha256=sha256(installer),
        disk_image_sha256=sha256(disk_image),
    )
    if 'Authority=Developer ID Application: ' not in app_signature:
        sys.exit('The release app is not signed with Developer ID Application.')
    if (not args.app_notarization or not args.installer_notarization or
            not args.disk_image_notarization):
        sys.exit(
            'Release provenance requires App, PKG and DMG notarization records.'
        )
    app_submission = json.loads(
        args.app_notarization.read_text(encoding='utf-8'))
    installer_submission = json.loads(
        args.installer_notarization.read_text(encoding='utf-8'))
    disk_image_submission = json.loads(
        args.disk_image_notarization.read_text(encoding='utf-8'))
    for submission in (app_submission, installer_submission,
                       disk_image_submission):
        if submission.get('status') != 'Accepted' or not submission.get('id'):
            sys.exit('Expected accepted Apple notarization submissions.')
    subprocess.run(['xcrun', 'stapler', 'validate', app], check=True)
    subprocess.run(['xcrun', 'stapler', 'validate', installer], check=True)
    subprocess.run(['xcrun', 'stapler', 'validate', disk_image], check=True)
    result.update(
        signing='Developer ID Application and Installer '
        '(notarized and stapled)',
        app_notarization_id=app_submission['id'],
        installer_notarization_id=installer_submission['id'],
        disk_image_notarization_id=disk_image_submission['id'],
    )
else:
    if app.stem != 'Anywhere-test':
        sys.exit('Expected Anywhere.app or Anywhere-test.app.')
    if not test_archive.is_file():
        sys.exit('The test package archive is missing.')
    result.update(
        channel='test',
        archive_sha256=sha256(test_archive),
        signing=development_signing,
    )

provenance_prefix = 'package-provenance-preview' if args.development_preview else 'package-provenance'
(app.parent / f'{provenance_prefix}-macos-{architecture}.json').write_text(
    json.dumps(result, indent=2) + '\n', encoding='utf-8')
with open(os.environ['GITHUB_STEP_SUMMARY'], 'a') as summary:
    summary.write(
        f"## macOS package\n\nVersion: {result['version']}+{result['build']}\n\n"
    )
    summary.write(
        f"Source: `{commit}`\n\nArchitecture: `{result['architecture']}`\n\n")
    summary.write(
        'The selected package, SHA-256 and source metadata are available '
        'in this run’s artifact.\n\n')
    summary.write(f"Signing: {result['signing']}\n")
