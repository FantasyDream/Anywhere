#!/usr/bin/env python3
"""Record the immutable source and development-signing boundary of a CI package."""
import hashlib
import json
import os
from pathlib import Path
import plistlib
import subprocess
import sys

app = Path(sys.argv[1]).resolve()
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
(app.parent / f'package-provenance-macos-{architecture}.json').write_text(
    json.dumps(result, indent=2) + '\n', encoding='utf-8')
with open(os.environ['GITHUB_STEP_SUMMARY'], 'a') as summary:
    summary.write(
        f"## macOS development package\n\nVersion: {result['version']}+{result['build']}\n\n"
    )
    summary.write(
        f"Source: `{commit}`\n\nArchitecture: `{result['architecture']}`\n\n")
    summary.write(
        'ZIP, SHA-256 and source metadata are available in this run’s artifact.\n\n'
    )
    summary.write(
        'Signed with the persistent CI development identity; not Developer ID notarized.\n'
    )
