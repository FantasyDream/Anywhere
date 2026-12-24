#!/usr/bin/env python3
"""Build ordinary installable examples; does not install or approve them."""
from pathlib import Path
import json
import sys
import shutil
import subprocess

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / 'build/web-examples'
OUT.mkdir(parents=True, exist_ok=True)
NATIVE_OUT = ROOT / 'build/native-examples'
NATIVE_OUT.mkdir(parents=True, exist_ok=True)
BUILTIN_NATIVE_PLUGINS = (
    ROOT / 'crates/anywhere-core/resources/builtin-native-plugins')
BUILTIN_NATIVE_IDS = {'dev.anywhere.json-workspace'}

NPM = shutil.which('npm') or 'npm'


def run(args, path):
    if args and args[0] == 'npm':
        args = [NPM, *args[1:]]
    subprocess.run(args, cwd=path, check=True)


run([sys.executable, 'scripts/generate-design-tokens.py', '--check'], ROOT)
sdk = ROOT / 'plugins/plugin-sdk'
if '--sdk-ready' not in sys.argv:
    run([
        'npm', 'ci', '--registry=https://registry.npmjs.org',
        '--ignore-scripts', '--no-audit', '--no-fund'
    ], sdk)
    run(['npm', 'run', 'build'], sdk)
json_tool = ROOT / 'plugins/examples/json-workspace'
run([
    'npm', 'ci', '--registry=https://registry.npmjs.org', '--ignore-scripts',
    '--no-audit', '--no-fund'
], json_tool)
run(['npm', 'test'], json_tool)
run(['npm', 'run', 'build'], json_tool)
text_transform = ROOT / 'plugins/examples/native-text-transform'
run([
    'npm', 'ci', '--registry=https://registry.npmjs.org', '--ignore-scripts',
    '--no-audit', '--no-fund'
], text_transform)
run(['npm', 'test'], text_transform)
run(['npm', 'run', 'build'], text_transform)
text_tool = ROOT / 'plugins/examples/web-text'
csv_tool = ROOT / 'plugins/examples/selected-csv'
for directory in [text_tool, csv_tool]:
    (directory / 'dist/sdk/mock.js').unlink(missing_ok=True)
    shutil.copytree(sdk / 'dist',
                    directory / 'dist/sdk',
                    dirs_exist_ok=True,
                    ignore=shutil.ignore_patterns('*.map', '*.d.ts', 'mock.js'))
    shutil.copytree(sdk / 'styles',
                    directory / 'dist/sdk/styles',
                    dirs_exist_ok=True,
                    ignore=shutil.ignore_patterns('fonts', 'fonts.css'))
issue_tool = ROOT / 'plugins/examples/issue-link'
run(['node', 'build.mjs'], issue_tool)
snippets_tool = ROOT / 'plugins/examples/quick-snippets'
run(['node', 'build.mjs'], snippets_tool)
background_tool = ROOT / 'plugins/examples/background-context'
run([
    'npm', 'ci', '--registry=https://registry.npmjs.org', '--ignore-scripts',
    '--no-audit', '--no-fund'
], background_tool)
run(['npm', 'run', 'check'], background_tool)
run(['npm', 'run', 'build'], background_tool)
for directory in [
        text_tool, background_tool, issue_tool, snippets_tool, csv_tool
]:
    manifest = json.loads(
        (directory / 'manifest.json').read_text(encoding='utf-8'))
    destination = OUT / (manifest['id'] + '.awplugin')
    run([
        'node', sdk / 'tools/anywhere-plugin.mjs', 'pack', directory,
        '--output', destination
    ], ROOT)
for directory in [json_tool, text_transform]:
    manifest = json.loads(
        (directory / 'manifest.json').read_text(encoding='utf-8'))
    destination = NATIVE_OUT / (manifest['id'] + '.awplugin')
    run([
        'node', sdk / 'tools/anywhere-plugin.mjs', 'pack', directory,
        '--output', destination
    ], ROOT)
    if (manifest['id'] in BUILTIN_NATIVE_IDS and '--sync-builtin' in sys.argv):
        BUILTIN_NATIVE_PLUGINS.mkdir(parents=True, exist_ok=True)
        shutil.copy2(destination,
                     BUILTIN_NATIVE_PLUGINS / (manifest['id'] + '.awplugin'))
