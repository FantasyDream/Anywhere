import importlib.util
import json
import os
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ElementTree

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location(
    'test_package_fixtures',
    ROOT / 'scripts/test-package/fixtures.py',
)
fixtures = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fixtures)


class MacosPackagingTests(unittest.TestCase):

    @unittest.skipUnless(platform.system() == 'Darwin', 'macOS packaging tools')
    def test_preview_flag_does_not_allow_adhoc_signing_or_weaken_formal_checks(
            self):
        (ROOT / 'build').mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=ROOT / 'build') as directory:
            app = Path(directory) / 'Candidate.app'
            contents = app / 'Contents'
            (contents / 'MacOS').mkdir(parents=True)
            (contents / 'Info.plist').write_bytes(
                (ROOT / 'crates/anywhere-gpui/macos/Info.plist').read_bytes())
            shutil.copy('/usr/bin/true', contents / 'MacOS/Anywhere')
            subprocess.run(['codesign', '--force', '--sign', '-',
                            str(app)],
                           check=True,
                           capture_output=True)
            for options, message in (([], 'Developer ID Application'), ([
                    '--development-preview'
            ], 'persistent development signing identity')):
                result = subprocess.run([
                    'bash', 'scripts/package-macos-release.sh',
                    str(app), *options
                ],
                                        cwd=ROOT,
                                        capture_output=True,
                                        text=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)

    def test_fixture_cli_keeps_unicode_paths_in_legacy_console_encodings(self):
        for encoding in ('cp1252', 'gbk', 'ascii'):
            with self.subTest(encoding=encoding), tempfile.TemporaryDirectory(
            ) as directory:
                destination = Path(directory) / '用户 fixtures'
                result = subprocess.run([
                    sys.executable,
                    str(ROOT / 'scripts/test-package/fixtures.py'),
                    str(destination), '--count', '0'
                ],
                                        env=dict(os.environ,
                                                 PYTHONIOENCODING=encoding),
                                        capture_output=True,
                                        text=True,
                                        check=True)
                manifest = json.loads(result.stdout)
                self.assertEqual(manifest['root'], str(destination.resolve()))
                self.assertTrue(
                    any('unicode-中文-é.txt' in entry['path']
                        for entry in manifest['files']))

    @unittest.skipUnless(platform.system() == 'Darwin', 'macOS packaging tools')
    def test_formal_entry_rejects_test_apps_before_signing(self):
        (ROOT / 'build').mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=ROOT / 'build') as directory:
            app = Path(directory) / 'Candidate.app'
            contents = app / 'Contents'
            contents.mkdir(parents=True)
            source = plistlib.loads(
                (ROOT / 'crates/anywhere-gpui/macos/Info.plist').read_bytes())
            for extra in ({
                    'AnywhereBuildChannel': 'test'
            }, {
                    'AnywhereTestPackage': True
            }, {}):
                with self.subTest(extra=extra):
                    (contents / 'Info.plist').write_bytes(
                        plistlib.dumps(source | extra))
                    if not extra:
                        (contents / 'Resources/QA').mkdir(parents=True)
                    result = subprocess.run(
                        ['bash', 'scripts/package-macos-release.sh',
                         str(app)],
                        cwd=ROOT,
                        capture_output=True,
                        text=True)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn('cannot contain a test app', result.stderr)

    @unittest.skipUnless(platform.system() == 'Darwin', 'macOS packaging tools')
    def test_both_entries_reject_stale_bundle_version(self):
        (ROOT / 'build').mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=ROOT / 'build') as directory:
            app = Path(directory) / 'Candidate.app'
            contents = app / 'Contents'
            contents.mkdir(parents=True)
            source = plistlib.loads(
                (ROOT / 'crates/anywhere-gpui/macos/Info.plist').read_bytes())
            source['CFBundleShortVersionString'] = '0.0.0'
            (contents / 'Info.plist').write_bytes(plistlib.dumps(source))
            for entry in ('package-macos-test.sh', 'package-macos-release.sh'):
                result = subprocess.run(['bash', f'scripts/{entry}',
                                         str(app)],
                                        cwd=ROOT,
                                        capture_output=True,
                                        text=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn('stale CFBundleShortVersionString', result.stderr)

    @unittest.skipUnless(platform.system() == 'Darwin', 'macOS packaging tools')
    def test_pkg_payload_replaces_the_bundle_at_the_advertised_install_path(
            self):
        with tempfile.TemporaryDirectory() as directory:
            temporary = Path(directory)
            root = temporary / 'payload'
            app = root / 'Anywhere.app/Contents'
            (app / 'MacOS').mkdir(parents=True)
            info = ROOT / 'crates/anywhere-gpui/macos/Info.plist'
            (app / 'Info.plist').write_bytes(info.read_bytes())
            executable = app / 'MacOS/Anywhere'
            executable.write_text('#!/bin/sh\nexit 0\n', encoding='utf-8')
            executable.chmod(0o755)
            installer = temporary / 'Anywhere.pkg'
            subprocess.run([
                'pkgbuild', '--root',
                str(root), '--component-plist',
                str(ROOT /
                    'crates/anywhere-gpui/macos/InstallerComponents.plist'),
                '--identifier', 'dev.anywhere.launcher', '--version', '0.15.0',
                '--install-location', '/Applications',
                str(installer)
            ],
                           check=True,
                           capture_output=True)
            expanded = temporary / 'expanded'
            subprocess.run(
                ['pkgutil', '--expand',
                 str(installer),
                 str(expanded)],
                check=True,
                capture_output=True)
            metadata = ElementTree.parse(expanded / 'PackageInfo').getroot()
            self.assertEqual(metadata.get('install-location'), '/Applications')
            self.assertEqual(metadata.get('relocatable'), 'false')
            self.assertEqual(metadata.findall('relocate/bundle'), [])
            self.assertEqual(
                metadata.find('upgrade-bundle/bundle').get('id'),
                'dev.anywhere.launcher')
            payload = subprocess.check_output(
                ['pkgutil', '--payload-files',
                 str(installer)], text=True)
            self.assertIn('./Anywhere.app/Contents/MacOS/Anywhere',
                          payload.splitlines())

    def test_fixture_generator_is_deterministic_and_refuses_to_merge_by_default(
            self):
        with tempfile.TemporaryDirectory(
                ignore_cleanup_errors=True) as directory:
            root = Path(directory) / 'fixtures'
            first = fixtures.generate(root, 3, False)
            self.assertEqual(first['generated_files'], 9)
            self.assertTrue(Path(first['file_search_root']).is_dir())
            manifest = json.loads((root / 'manifest.json').read_text())
            self.assertEqual(manifest['schema'], 1)
            with self.assertRaises(SystemExit):
                fixtures.generate(root, 1, False)
            fixtures.generate(root, 1, True)


if __name__ == '__main__':
    unittest.main()
