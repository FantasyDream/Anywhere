"""Exercise the Windows package builders with small, controlled PE fixtures."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import plistlib
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

ROOT = Path(__file__).resolve().parents[2]


def load(name, relative):
    spec = importlib.util.spec_from_file_location(name, ROOT / relative)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


sys.path.insert(0, str(ROOT / 'scripts'))
try:
    import windows_packaging as common
    test_package = load('windows_test_package',
                        'scripts/package-windows-test.py')
    release_package = load('windows_release_package',
                           'scripts/package-windows-release.py')
finally:
    sys.path.pop(0)
validator = load('test_package_validator', 'scripts/test-package/self_test.py')
launcher = load('windows_test_launcher', 'scripts/test-package/run-app.py')


def pe(path, machine=0x8664):
    content = bytearray(128)
    content[:2] = b'MZ'
    struct.pack_into('<I', content, 60, 64)
    content[64:68] = b'PE\0\0'
    struct.pack_into('<H', content, 68, machine)
    path.write_bytes(content)
    return bytes(content)


class WindowsPackagingTests(unittest.TestCase):

    def test_rejects_embedded_product_font_in_executable(self):
        with self.executable.open('ab') as binary:
            binary.write(bytes.fromhex('00010000001101000004001042415345'))
            binary.write('Noto Sans SC'.encode('utf-16-be'))
        with self.assertRaisesRegex(ValueError, 'embeds Noto Sans SC'):
            common.require_windows_x64(self.executable)

    def setUp(self):
        trace_patch = patch.dict(os.environ,
                                 GIT_TRACE2_EVENT='0',
                                 GIT_TRACE2_PERF='0',
                                 GIT_TRACE2='0')
        trace_patch.start()
        self.addCleanup(trace_patch.stop)
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve() / 'source tree 中文'
        self.root.mkdir()
        for relative in ('LICENSE', 'crates/anywhere-gpui/macos/Info.plist',
                         'crates/anywhere-gpui/windows/Anywhere.wxs',
                         'resources/licenses/quickjs.txt', 'docs/windows.md',
                         'scripts/test-package/WINDOWS.md',
                         'scripts/test-package/fixtures.py',
                         'scripts/test-package/self_test.py',
                         'scripts/test-package/run-app.py'):
            destination = self.root / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes((ROOT / relative).read_bytes())
        self.executable = self.root / 'Anywhere.exe'
        self.payload = pe(self.executable)
        self.tools = self.root / 'tools'
        self.tools.mkdir()
        for name in test_package.TOOLS:
            pe(self.tools / f'{name}.exe')
        for module in (common, test_package, release_package):
            root_patch = patch.object(module, 'ROOT', self.root)
            root_patch.start()
            self.addCleanup(root_patch.stop)
        self.git('init', '--quiet')
        self.git('add', '.')
        self.git('-c', 'user.name=Package Test', '-c',
                 'user.email=package@example.invalid', '-c',
                 'commit.gpgsign=false', '-c', f'core.hooksPath={os.devnull}',
                 'commit', '--quiet', '-m', 'Fixture')

    def git(self, *args):
        return subprocess.check_output(['git', *args], cwd=self.root,
                                       text=True).strip()

    def unpack(self):
        archive, checksum = test_package.package(self.executable, self.tools)
        self.assertEqual(checksum.read_text(),
                         f'{common.sha256(archive)}  {archive.name}\n')
        destination = self.root / 'unpacked'
        with zipfile.ZipFile(archive) as bundle:
            self.assertIsNone(bundle.testzip())
            self.assertEqual(bundle.read('Anywhere/Anywhere.exe'), self.payload)
            self.assertFalse(
                any(name.endswith('.msi') for name in bundle.namelist()))
            bundle.extractall(destination)
        qa = destination / 'Anywhere/QA'
        self.assertFalse((qa / 'desktop-acceptance').exists())
        return qa

    def test_zip_payload_manifest_checksum_and_standalone_self_test(self):
        qa = self.unpack()
        manifest = validator.validate(qa)
        self.assertEqual(manifest['commit'], self.git('rev-parse', 'HEAD'))
        self.assertFalse(manifest['source_dirty'])
        self.assertEqual(manifest['executable_sha256'],
                         hashlib.sha256(self.payload).hexdigest())
        self.assertEqual(manifest['architecture'], 'x64')
        self.assertTrue(manifest['webview_free'])
        with zipfile.ZipFile(qa / 'tools.zip') as tools:
            for name in test_package.TOOLS:
                self.assertEqual(tools.read(f'{name}.exe'), self.payload)
        result = subprocess.run(
            [sys.executable, str(qa / 'self_test.py')],
            cwd=self.root,
            env=dict(os.environ, PYTHONIOENCODING='cp1252'),
            text=True,
            capture_output=True,
            check=True)
        self.assertTrue(json.loads(result.stdout)['ok'])

    def test_source_commit_is_read_from_checkout_when_invoked_elsewhere(self):
        # The process cwd is this repository; the fixture has a different HEAD.
        (self.root / 'untracked.txt').write_text('dirty', encoding='utf-8')
        qa = self.unpack()
        self.assertTrue(validator.validate(qa)['source_dirty'])

    def test_missing_or_wrong_architecture_tool_preserves_previous_package(
            self):
        archive, checksum = test_package.package(self.executable, self.tools)
        previous = archive.read_bytes(), checksum.read_bytes()
        tool = self.tools / f'{test_package.TOOLS[0]}.exe'
        tool.unlink()
        with self.assertRaisesRegex(ValueError, 'test tools are missing'):
            test_package.package(self.executable, self.tools)
        pe(tool, machine=0xAA64)
        with self.assertRaisesRegex(ValueError, 'Windows x64'):
            test_package.package(self.executable, self.tools)
        self.assertEqual((archive.read_bytes(), checksum.read_bytes()),
                         previous)

    def test_rejects_non_pe_truncated_and_wrong_architecture_executables(self):
        for content in (b'', b'MZ', b'not an executable', self.payload[:68]):
            with self.subTest(content=content[:10]):
                self.executable.write_bytes(content)
                with self.assertRaisesRegex(ValueError, 'Windows x64'):
                    test_package.package(self.executable, self.tools)
        for machine in (0x14C, 0xAA64):
            pe(self.executable, machine)
            with self.assertRaisesRegex(ValueError, 'Windows x64'):
                release_package.package(self.executable, self.root / 'wix.exe')

    def test_missing_input_does_not_create_an_output(self):
        self.executable.unlink()
        with self.assertRaises(FileNotFoundError):
            test_package.package(self.executable, self.tools)
        self.assertFalse((self.root / 'build').exists())

    def test_self_test_detects_modified_executable_and_tools(self):
        qa = self.unpack()
        executable = qa.parent / 'Anywhere.exe'
        executable.write_bytes(self.payload + b'changed')
        with self.assertRaisesRegex(SystemExit, 'executable'):
            validator.validate(qa)
        executable.write_bytes(self.payload)
        with zipfile.ZipFile(qa / 'tools.zip', 'a') as tools:
            tools.writestr('../unexpected.exe', self.payload)
        with self.assertRaisesRegex(SystemExit, 'tools'):
            validator.validate(qa)

    def test_self_test_requires_complete_qa_payload_and_test_channel(self):
        qa = self.unpack()
        manifest_path = qa / 'manifest.json'
        manifest = json.loads(manifest_path.read_text())
        manifest['channel'] = 'release'
        manifest_path.write_text(json.dumps(manifest))
        with self.assertRaisesRegex(SystemExit, 'test_channel'):
            validator.validate(qa)
        (qa / 'run-app.py').unlink()
        with self.assertRaisesRegex(SystemExit, 'Missing test-package files'):
            validator.validate(qa)

    def test_msi_build_passes_paths_without_shell_interpolation(self):
        wix = self.root / 'wix tools/wix.exe'
        wix.parent.mkdir()
        wix.touch()
        calls = []

        def build(arguments, **kwargs):
            calls.append(arguments)
            self.assertEqual(kwargs, {'cwd': self.root, 'check': True})
            output = Path(arguments[arguments.index('-o') + 1])
            output.write_bytes(b'MSI fixture')
            notices = Path(
                next(
                    str(arg).split('=', 1)[1]
                    for arg in arguments
                    if str(arg).startswith('Notices=')))
            self.assertIn('quickjs.txt', notices.read_text(encoding='utf-8'))

        with patch.object(common.subprocess, 'run', side_effect=build):
            installer = release_package.package(self.executable, wix)
        self.assertEqual(installer.name, 'Anywhere-windows-x64.msi')
        self.assertEqual(installer.read_bytes(), b'MSI fixture')
        self.assertIn(f'Executable={self.executable}', calls[0])
        self.assertEqual(calls[0][:4], [wix, 'build', '-arch', 'x64'])
        self.assertFalse(list(installer.parent.glob('*.zip')))

    def test_failed_msi_build_preserves_existing_installer(self):
        output = self.root / 'build/windows-release'
        output.mkdir(parents=True)
        installer = output / 'Anywhere-windows-x64.msi'
        installer.write_bytes(b'previous MSI')
        wix = self.root / 'wix.exe'
        wix.touch()
        with patch.object(common.subprocess,
                          'run',
                          side_effect=subprocess.CalledProcessError(1,
                                                                    ['wix'])):
            with self.assertRaises(subprocess.CalledProcessError):
                release_package.package(self.executable, wix)
        self.assertEqual(installer.read_bytes(), b'previous MSI')
        self.assertEqual(list(output.iterdir()), [installer])

    def test_preview_msi_is_separate_and_records_unsigned_status_and_hashes(
            self):
        wix = self.root / 'wix.exe'
        wix.touch()
        commit = self.git('rev-parse', 'HEAD')

        def build(arguments, **kwargs):
            Path(arguments[arguments.index('-o') +
                           1]).write_bytes(b'Preview MSI')

        with patch.object(common.subprocess, 'run',
                          side_effect=build), patch.object(
                              release_package.subprocess,
                              'check_output',
                              return_value=commit + '\n'):
            installer = release_package.package(self.executable, wix, True)
        self.assertEqual(installer.name, 'Anywhere-preview-windows-x64.msi')
        self.assertEqual(installer.parent.name, 'windows-preview')
        provenance = json.loads(
            (installer.parent /
             'package-provenance-preview-windows-x64.json').read_text())
        self.assertEqual(provenance['channel'], 'preview')
        self.assertEqual(provenance['commit'], commit)
        self.assertEqual(provenance['signing'],
                         'unsigned (development preview)')
        self.assertEqual(provenance['installer_sha256'],
                         common.sha256(installer))
        self.assertEqual(provenance['executable_sha256'],
                         common.sha256(self.executable))
        self.assertEqual(
            installer.with_name(installer.name + '.sha256').read_text(),
            f"{common.sha256(installer)}  {installer.name}\n")
        self.assertFalse((self.root / 'build/windows-release').exists())

    def test_msi_version_limits(self):
        info = self.root / 'crates/anywhere-gpui/macos/Info.plist'
        for version in ('0.15.0', '255.255.65535'):
            info.write_bytes(
                plistlib.dumps({'CFBundleShortVersionString': version}))
            self.assertEqual(common.release_version(), version)
        for version in ('256.1.1', '1.256.1', '1.1.65536', '1.2.3-beta',
                        '01.2.3', '1.2'):
            with self.subTest(version=version):
                info.write_bytes(
                    plistlib.dumps({'CFBundleShortVersionString': version}))
                with self.assertRaises(ValueError):
                    common.release_version()

    def test_isolated_launcher_removes_inherited_runtime_overrides(self):
        with patch.dict(
                os.environ, {
                    'ANYWHERE_PREVIEW': '1',
                    'anywhere_QA_SHOW_IN_TASKBAR': '1',
                    'ANYWHERE_DATA_DIR': '/personal-data'
                }):
            normal = launcher.environment(self.root, False)
            preview = launcher.environment(self.root, True)
        self.assertNotIn('ANYWHERE_PREVIEW', normal)
        self.assertNotIn('anywhere_QA_SHOW_IN_TASKBAR', normal)
        self.assertEqual(normal['ANYWHERE_DATA_DIR'], str(self.root / 'data'))
        self.assertEqual(normal['ANYWHERE_PLUGIN_DIR'],
                         str(self.root / 'plugins'))
        self.assertEqual(preview['ANYWHERE_PREVIEW'], '1')


if __name__ == '__main__':
    unittest.main()
