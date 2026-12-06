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
parser.add_argument('--notarization', type=Path)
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
archive = app.with_name(f'{app.stem}-macos-{architecture}.zip')


def sha256(path):
    with path.open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


result = {
    'version':
        info['CFBundleShortVersionString'],
    'build':
        info['CFBundleVersion'],
    'commit':
        commit,
    'architecture':
        architecture,
    'archive_sha256':
        sha256(archive),
    'executable_sha256':
        sha256(executable),
    'signing':
        'Anywhere CI Development (self-signed; not notarized)',
    'workflow':
        f"{os.environ['GITHUB_SERVER_URL']}/{os.environ['GITHUB_REPOSITORY']}/actions/runs/{os.environ['GITHUB_RUN_ID']}",
}
for key, filename in [
    ('installer', f'{app.stem}-macos-{architecture}.pkg'),
    ('disk_image', f'{app.stem}-macos-{architecture}.dmg'),
]:
    packaged = app.parent / filename
    if packaged.is_file():
        result[f'{key}_sha256'] = sha256(packaged)
if args.notarization:
    submission = json.loads(args.notarization.read_text(encoding='utf-8'))
    if submission.get('status') != 'Accepted' or not submission.get('id'):
        sys.exit('Expected an accepted Apple notarization submission.')
    subprocess.run(['xcrun', 'stapler', 'validate', app], check=True)
    result['signing'] = 'Developer ID Application (notarized and stapled)'
    result['notarization_id'] = submission['id']

(app.parent / f'package-provenance-macos-{architecture}.json').write_text(
    json.dumps(result, indent=2) + '\n', encoding='utf-8')
with open(os.environ['GITHUB_STEP_SUMMARY'], 'a') as summary:
    summary.write(
        f"## macOS package\n\nVersion: {result['version']}+{result['build']}\n\n"
    )
    summary.write(
        f"Source: `{commit}`\n\nArchitecture: `{result['architecture']}`\n\n")
    summary.write(
        'ZIP, installer, disk image, SHA-256 and source metadata are available '
        'in this run’s artifact.\n\n')
    summary.write(f"Signing: {result['signing']}\n")
