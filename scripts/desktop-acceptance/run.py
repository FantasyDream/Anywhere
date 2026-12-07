#!/usr/bin/env python3
"""Execute Anywhere acceptance cases without a model in the desktop loop."""
import argparse
from collections import Counter
from contextlib import closing, contextmanager
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import queue
import re
import signal
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time

HERE = Path(__file__).resolve().parent
PACKAGED = (HERE.parent / 'manifest.json').is_file()
ROOT = HERE.parent if PACKAGED else HERE.parents[1]
BUILD = Path(
    os.environ.get(
        'ANYWHERE_ACCEPTANCE_BUILD',
        str(Path.cwd() / 'build' if PACKAGED else ROOT / 'build'),
    )).resolve()
NATIVE = HERE / 'MacDesktop.swift'
PACKAGE_MANIFEST = (json.loads(
    (HERE.parent /
     'manifest.json').read_text(encoding='utf-8')) if PACKAGED else None)
CASE_ROW = re.compile(r'^\|\s*((?:W-)?[A-Z]+-\d{2,3})\s*\|\s*'
                      r'(P[012](?: / [MAH])?)\s*\|')
ANSI_ESCAPE = re.compile(r'\x1b\[[0-?]*[ -/]*[@-~]')
INPUT_ID = 'launcher-search-input'
SEARCH_LABELS = ['Universal Search', '全局搜索']
SETTINGS_LABELS = ['Settings…', '设置…']
SETTINGS_CATEGORIES = (
    ('General', '通用'),
    ('Shortcuts', '快捷键'),
    ('Context', '上下文'),
    ('Search', '搜索'),
    ('Clipboard', '剪贴板'),
    ('App History', '应用历史'),
    ('Features', '功能'),
)
MARKER = 'qaocr'
MARKER_KEYS = (12, 0, 31, 8, 15)
OPTION = 1 << 19
LAUNCH_TIMEOUT = 30
STEP_TIMEOUT = 8
POLL_INTERVAL = 0.15


class Blocked(Exception):
    """The environment or adapter could not provide valid evidence."""


class ProductFailure(Exception):
    """Expected and actual behavior differ on an observable target."""


def read_inventory(system):
    """Read ID and priority from the maintained acceptance runbook."""
    source = ROOT / 'docs' / f'test-acceptance-{system}.md'
    cases = {}
    for line in source.read_text(encoding='utf-8').splitlines():
        match = CASE_ROW.match(line)
        if match:
            case_id, priority = match.groups()
            if case_id in cases:
                raise ValueError(
                    f'Duplicate case ID in {source.name}: {case_id}')
            cases[case_id] = priority
    if not cases:
        raise ValueError(f'No case IDs found in {source.name}')
    return cases


def git_output(*arguments):
    return subprocess.check_output(['git', *arguments], cwd=ROOT,
                                   text=True).strip()


def json_write(path, payload):
    temporary = path.with_suffix('.tmp')
    temporary.write_text(json.dumps(payload, ensure_ascii=False, indent=2) +
                         '\n',
                         encoding='utf-8')
    temporary.replace(path)


def command(arguments, *, timeout, env=None, log=None):
    """Run a bounded tool and keep tool failure separate from app failure."""
    arguments = [str(value) for value in arguments]
    try:
        with open(log or os.devnull, 'ab') as output:
            subprocess.run(arguments,
                           cwd=ROOT,
                           env=env,
                           stdout=output,
                           stderr=subprocess.STDOUT,
                           timeout=timeout,
                           check=True)
    except (OSError, subprocess.SubprocessError) as error:
        raise Blocked(f'{Path(arguments[0]).name}: {error}') from error


def sha256(path):
    digest = hashlib.sha256()
    with path.open('rb') as file:
        for chunk in iter(lambda: file.read(1024 * 1024), b''):
            digest.update(chunk)
    return digest.hexdigest()


def source_fingerprint():
    """Detect dirty edits even when the same paths remain in git status."""
    digest = hashlib.sha256(
        subprocess.check_output(['git', 'diff', '--binary', 'HEAD'], cwd=ROOT))
    new_paths = subprocess.check_output(
        ['git', 'ls-files', '--others', '--exclude-standard', '-z'], cwd=ROOT)
    for name in new_paths.split(b'\0'):
        if not name:
            continue
        path = ROOT / os.fsdecode(name)
        digest.update(name + b'\0')
        if path.is_symlink():
            digest.update(b'link\0' + os.fsencode(os.readlink(path)) + b'\0')
        else:
            digest.update(b'file\0' + sha256(path).encode('ascii'))
    return digest.hexdigest()


def app_environment():
    # Process-local overrides from a developer's earlier preview must not leak.
    return {
        key: value
        for key, value in os.environ.items()
        if not key.startswith(('ANYWHERE_', 'DYLD_'))
    }


class NativeBridge:
    """Keep Vision warmed and bound every request, including native IPC."""

    def __init__(self, run_dir):
        if platform.system() != 'Darwin':
            raise Blocked(
                'The macOS adapter requires an interactive macOS host.')
        binary = run_dir / 'mac-desktop'
        command([
            'xcrun', 'swiftc', '-parse-as-library', '-target',
            f'{platform.machine()}-apple-macos15.0', NATIVE, '-o', binary
        ],
                timeout=90,
                log=run_dir / 'swift.log')
        self._stderr = (run_dir / 'desktop.log').open('ab')
        try:
            self._process = subprocess.Popen([str(binary)],
                                             stdin=subprocess.PIPE,
                                             stdout=subprocess.PIPE,
                                             stderr=self._stderr,
                                             text=True,
                                             encoding='utf-8',
                                             env=app_environment())
        except OSError:
            self._stderr.close()
            raise
        self._responses = queue.Queue()
        self._reader = threading.Thread(target=self._read, daemon=True)
        self._reader.start()

    def _read(self):
        for line in self._process.stdout:
            self._responses.put(line)
        self._responses.put(None)

    def ask(self, name, *, timeout=5, **arguments):
        if self._process.poll() is not None:
            raise Blocked('The native adapter exited. See desktop.log.')
        request = json.dumps(dict(command=name, **arguments))
        try:
            self._process.stdin.write(request + '\n')
            self._process.stdin.flush()
            line = self._responses.get(timeout=timeout)
        except queue.Empty as error:
            self._process.kill()
            raise Blocked(
                f'Native request timed out: {name}. No action is retried.'
            ) from error
        except OSError as error:
            raise Blocked(
                f'Could not communicate with the native adapter: {name}'
            ) from error
        if line is None:
            raise Blocked('The native adapter exited. See desktop.log.')
        try:
            response = json.loads(line)
        except json.JSONDecodeError as error:
            raise Blocked('Invalid reply from the native adapter.') from error
        if not response['ok']:
            raise Blocked(response['reason'])
        return response['value']

    def close(self):
        self._process.stdin.close()
        try:
            self._process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            self._process.kill()
            self._process.wait()
        self._reader.join(timeout=1)
        self._process.stdout.close()
        self._stderr.close()


@contextmanager
def desktop_lock():
    import fcntl  # Desktop execution is macOS-only in this adapter.

    with (BUILD / '.desktop-acceptance.lock').open('a') as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise Blocked(
                'Another desktop acceptance run holds the checkout lock.'
            ) from error
        yield


def prepare_bundle(args, run_dir, report):
    target = run_dir / 'Anywhere.app'
    if args.app is None and not args.build:
        raise Blocked('Choose either --build or a pinned --app with --sha256.')
    if args.build:
        if PACKAGED:
            raise Blocked(
                'Packaged acceptance runs require a pinned --app and --sha256.')
        if args.sha256:
            raise Blocked('--sha256 applies only to an existing --app.')
        before = source_fingerprint()
        command(['scripts/build-macos.sh'],
                timeout=1800,
                env=dict(app_environment(), ANYWHERE_APP_OUTPUT=str(target)),
                log=run_dir / 'build.log')
        if (git_output('rev-parse', 'HEAD') != report['checkout_head'] or
                source_fingerprint() != before):
            raise Blocked('The checkout changed while building the candidate.')
        report['checkout_fingerprint'] = before
    else:
        if not args.sha256 or not re.fullmatch(r'[0-9a-fA-F]{64}', args.sha256):
            raise Blocked('--app requires the expected executable SHA-256.')
        source = args.app.resolve(strict=True)
        if not source.is_dir() or source.suffix != '.app':
            raise Blocked('--app must point to an existing macOS bundle.')
        command(['/usr/bin/ditto', source, target],
                timeout=120,
                log=run_dir / 'build.log')
    identity = bundle_identity(target, run_dir / 'build.log')
    if args.app is not None and identity['sha256'] != args.sha256.lower():
        raise Blocked(
            'The copied executable does not match the pinned SHA-256.')
    identity['source'] = 'built-from-checkout' if args.build else 'hash-pinned'
    report['app'] = identity
    return identity


def bundle_identity(bundle, log):
    info = plistlib.loads((bundle / 'Contents/Info.plist').read_bytes())
    if (info.get('CFBundleIdentifier') != 'dev.anywhere.launcher' or
            info.get('CFBundleExecutable') != 'Anywhere'):
        raise Blocked('The supplied bundle is not an Anywhere app.')
    executable = (bundle / 'Contents/MacOS/Anywhere').resolve(strict=True)
    if executable != bundle / 'Contents/MacOS/Anywhere':
        raise Blocked('The main executable must reside directly in the bundle.')
    command(['/usr/bin/codesign', '--verify', '--deep', '--strict', bundle],
            timeout=60,
            log=log)
    command(['/usr/bin/codesign', '-dv', '--verbose=2', bundle],
            timeout=15,
            log=log)
    return {
        'bundle': str(bundle),
        'executable': str(executable),
        'sha256': sha256(executable),
        'version': info['CFBundleShortVersionString'],
        'build': info['CFBundleVersion'],
    }


def wait_for(probe, accept, timeout, description):
    """Poll read-only observations, never repeat an action on a timeout."""
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        last = probe()
        if accept(last):
            return last
        time.sleep(min(POLL_INTERVAL, max(0, deadline - time.monotonic())))
    raise Blocked(f'{description}; last observation: {last!r}')


def require_no_instance(native, executable):
    pids = native.ask('running', executable=executable)['pids']
    if pids:
        raise Blocked(
            f'Existing Anywhere instance(s) {pids}. Close them normally '
            'on the dedicated desktop before running acceptance.')


class MacCase:

    def __init__(self, native, identity, directory, result):
        self.native = native
        self.identity = identity
        self.directory = directory
        self.result = result
        self.pid = None
        self.launch_requested = False
        self.data = directory / 'data'
        self.plugins = directory / 'plugins'
        self.app_log = directory / 'app.log'

    def step(self, name):
        self.result['step'] = name
        self.result.setdefault('steps', []).append(name)
        json_write(self.directory / 'progress.json', self.result)
        print(f'[{self.result["id"]}] {name}', file=sys.stderr, flush=True)

    def ask(self, name, **arguments):
        return self.native.ask(name,
                               pid=self.pid,
                               executable=self.identity['executable'],
                               **arguments)

    def launch(self):
        self.step('Launch verified app with fresh data and plugin directories')
        if not self.native.ask('doctor')['interactive']:
            raise Blocked('The console desktop locked before bundle launch.')
        require_no_instance(self.native, self.identity['executable'])
        if sha256(Path(self.identity['executable'])) != self.identity['sha256']:
            raise Blocked('The run executable changed after verification.')
        self.data.mkdir()
        self.plugins.mkdir()
        self.app_log.touch(mode=0o600, exist_ok=False)
        self.launch_requested = True
        command([
            '/usr/bin/open', '-g', '--env', f'ANYWHERE_DATA_DIR={self.data}',
            '--env', f'ANYWHERE_PLUGIN_DIR={self.plugins}', '--env',
            'RUST_LOG=anywhere_gpui=info', '--stderr', self.app_log,
            self.identity['bundle']
        ],
                env=app_environment(),
                timeout=15,
                log=self.directory / 'launch.log')

        def registered():
            state = self.ask('running')
            targets = state['target_pids']
            if targets:
                self.pid = targets[0]
                self.result['pid'] = self.pid
            if set(state['pids']) != set(targets) or len(targets) > 1:
                raise Blocked(f'Unexpected Anywhere process identity: {state}')
            return bool(targets)

        wait_for(registered, bool, LAUNCH_TIMEOUT,
                 'The verified PID did not appear')
        self.wait_for_runtime()

    def wait_for_runtime(self):
        self.step('Verify runtime and isolated SQLite store')

        def initialized():
            if self.pid not in self.ask('running')['target_pids']:
                raise ProductFailure(
                    'The verified app process exited during startup.')
            if 'shared_runtime_unavailable' in self.log_text():
                raise ProductFailure(
                    'The app reported that its runtime could not open.')
            return (self.data / 'usage.sqlite3').is_file()

        wait_for(initialized, bool, LAUNCH_TIMEOUT,
                 'The real runtime did not create usage.sqlite3')

    def log_text(self):
        with self.app_log.open('rb') as log:
            log.seek(max(0, self.app_log.stat().st_size - (128 * 1024)))
            content = log.read().decode('utf-8', errors='replace')
        return ANSI_ESCAPE.sub('', content)

    def stop(self):
        if not self.launch_requested:
            return
        try:
            targets = self.ask('running')['target_pids']
            if len(targets) > 1:
                raise Blocked(
                    f'Multiple run processes require cleanup: {targets}')
            if targets:
                self.pid = targets[0]
                if not self.ask('terminate')['requested']:
                    raise Blocked(
                        f'The app declined termination for run PID {self.pid}.')
                wait_for(lambda: self.ask('running')['target_pids'],
                         lambda pids: self.pid not in pids, STEP_TIMEOUT,
                         f'The run process {self.pid} did not exit')
        except Blocked:
            # Recover from a failed adapter without signaling a process from any
            # other bundle. The run's copied bundle has a unique absolute path.
            targets = self.processes_from_run_bundle()
            for pid in targets:
                if pid in self.processes_from_run_bundle():
                    try:
                        os.kill(pid, signal.SIGTERM)
                    except ProcessLookupError:
                        pass
            wait_for(self.processes_from_run_bundle, lambda pids: not pids,
                     STEP_TIMEOUT, 'Run processes remained after cleanup')
            if targets:
                self.result['cleanup'] = 'SIGTERM after verified run-path match'
        self.launch_requested = False

    def processes_from_run_bundle(self):
        rows = subprocess.check_output(
            ['/bin/ps', '-ax', '-ww', '-o', 'pid=', '-o', 'comm='],
            text=True,
            timeout=3)
        return [
            int(pid)
            for pid, path in (row.split(None, 1) for row in rows.splitlines())
            if path == self.identity['executable']
        ]

    def menu(self, labels):
        self.ask('open-status')
        try:
            wait_for(lambda: self.ask('pick-status', labels=labels),
                     lambda item: item['pressed'], STEP_TIMEOUT,
                     'The requested native status menu item was not found')
        except Blocked:
            try:
                self.ask('cancel-status')
            except Blocked as error:
                self.result['status_menu_cleanup_error'] = str(error)
            raise

    def input_state(self, expected):
        return self.ask('read-input', identifier=INPUT_ID, expected=expected)

    def await_input(self, expected):

        def start_ready(value):
            return value['present'] and value['focused'] and value['matches']

        return wait_for(lambda: self.input_state(expected), start_ready,
                        STEP_TIMEOUT,
                        f'Expected focused search value {expected!r}')

    def type_marker(self):
        self.step(
            'Send individual key down/up events to the focused search field')
        prefix = ''
        for character, key in zip(MARKER, MARKER_KEYS):
            self.ask('type-key', identifier=INPUT_ID, expected=prefix, key=key)
            prefix += character
            self.await_input(prefix)
        self.step('Verify visible text in a PID- and bounds-matched input crop')
        if not self.ask(
                'ocr-input', identifier=INPUT_ID, expected=MARKER,
                timeout=25)['matches']:
            raise Blocked(
                'AX has the expected input but OCR did not independently '
                'confirm its visible rendering.')


def verify_identity(case):
    case.launch()
    case.step('Close the verified PID and check the isolated SQLite database')
    case.stop()
    database = case.data / 'usage.sqlite3'
    with closing(
            sqlite3.connect(f'{database.as_uri()}?mode=ro', uri=True,
                            timeout=3)) as store:
        integrity = store.execute('PRAGMA quick_check').fetchall()
    if integrity != [('ok',)]:
        raise ProductFailure(f'SQLite quick_check failed: {integrity!r}')


def status_search(case):
    case.launch()
    case.step('Open Universal Search from the native Anywhere status menu')
    case.menu(SEARCH_LABELS)
    case.await_input('')
    case.type_marker()


def global_hotkey(case):
    case.launch()
    case.step('Wait for the default global hotkey to be registered')

    def registration():
        log = case.log_text()
        if 'global_hotkeys_registered' in log and 'universal_shortcut=alt+Space' in log:
            return True
        if 'global_hotkeys_unavailable' in log or 'global_hotkey_manager_unavailable' in log:
            raise Blocked('The app did not register its default global hotkey.')
        return False

    wait_for(registration, bool, STEP_TIMEOUT,
             'No hotkey registration evidence')
    if case.input_state('')['present']:
        raise Blocked(
            'The launcher was already focused before global hotkey injection.')
    case.step('Send Option+Space once and observe focus without menu fallback')
    case.ask('global-key', key=49, modifiers=OPTION)
    case.await_input('')
    case.type_marker()


def settings_categories(case):
    case.launch()
    case.step('Open Settings from the native status menu')
    case.menu(SETTINGS_LABELS)
    for labels in SETTINGS_CATEGORIES:
        case.step(f'Open and verify selected settings category: {labels[0]}')
        wait_for(lambda: case.ask('settings-category', labels=labels),
                 lambda state: state['found'], STEP_TIMEOUT,
                 f'Setting category is not available through AX: {labels[0]}')
        if not case.ask('settings-category', labels=labels,
                        expected='press')['found']:
            raise Blocked(
                f'The settings category became unavailable: {labels[0]}')
        wait_for(
            lambda: case.ask('settings-category', labels=labels),
            lambda state: state['selected'], STEP_TIMEOUT,
            f'Setting category selection could not be confirmed: {labels[0]}')


# Cross-environment requirements remain in the named parent cases. A subset can
# pass without marking its parent case complete.
SCENARIOS = {
    'ENV-001': ('bundle launch and isolated storage', False, verify_identity),
    'ENV-002': ('cold status menu launch and visible keyboard input', True,
                status_search),
    'LCH-003':
        ('single global hotkey wake and keyboard input', False, global_hotkey),
    'SET-001': ('navigate all seven categories and verify AX selection', False,
                settings_categories),
}
UI_REQUIREMENTS = {
    'ENV-002':
        ('accessibility', 'screen_capture', 'post_events', 'ascii_layout'),
    'LCH-003':
        ('accessibility', 'screen_capture', 'post_events', 'ascii_layout'),
    'SET-001': ('accessibility',),
}


def entries(system, selected=None):
    inventory = read_inventory(system)
    scenarios = SCENARIOS if system == 'macos' else {}
    unknown = set(scenarios) - set(inventory)
    if unknown:
        raise ValueError(
            f'Scripted cases missing from the runbook: {sorted(unknown)}')
    if selected:
        unknown = set(selected) - set(inventory)
        if unknown:
            raise ValueError(f'Unknown case IDs: {sorted(unknown)}')
    for case_id, priority in inventory.items():
        if selected and case_id not in selected:
            continue
        scenario = scenarios.get(case_id)
        yield {
            'id':
                case_id,
            'priority':
                priority,
            'status':
                'Pending',
            'coverage': ('full' if scenario[1] else 'subset')
                        if scenario else 'unmapped',
            'scenario':
                scenario[0] if scenario else None,
        }


def run_case(native, identity, run_dir, result):
    directory = run_dir / result['id']
    directory.mkdir()
    case = MacCase(native, identity, directory, result)
    try:
        SCENARIOS[result['id']][2](case)
    except ProductFailure as error:
        result.update(status='Fail', reason=str(error))
    except (Blocked, OSError, sqlite3.Error) as error:
        result.update(status='Blocked', reason=str(error))
    else:
        result['scenario_status'] = 'Pass'
        if result['coverage'] == 'full':
            result['status'] = 'Pass'
        else:
            result[
                'reason'] = 'The remaining branches of the parent case are pending.'
    finally:
        try:
            case.stop()
        except (Blocked, OSError, subprocess.SubprocessError) as error:
            result['cleanup_error'] = str(error)
            if result['status'] != 'Fail':
                result['status'] = 'Blocked'
        json_write(directory / 'progress.json', result)


def preflight(native, report):
    facts = native.ask('doctor')
    report['desktop'] = facts
    missing = [
        key for key, ok in facts.items() if key != 'existing_pids' and not ok
    ]
    reasons = []
    if 'interactive' in missing:
        reasons.append('No unlocked console desktop.')
    if facts['existing_pids']:
        reasons.append(
            f'Existing Anywhere instance(s): {facts["existing_pids"]}.')
    if reasons:
        if missing:
            reasons.append(
                f'Desktop prerequisites unavailable: {", ".join(missing)}.')
        raise Blocked(' '.join(reasons))
    for key in ('ANYWHERE_PREVIEW', 'DYLD_INSERT_LIBRARIES'):
        configured = subprocess.run(['/bin/launchctl', 'getenv', key],
                                    capture_output=True,
                                    timeout=3,
                                    check=False)
        if configured.stdout:
            raise Blocked(
                f'The launch session contains {key}. Use a clean test session.')
    return facts


def ready_cases(mapped, facts):
    available = []
    for case in mapped:
        missing = [
            key for key in UI_REQUIREMENTS.get(case['id'], ())
            if not facts.get(key)
        ]
        if missing:
            case.update(
                status='Blocked',
                reason=f'Missing desktop capability: {", ".join(missing)}')
        else:
            available.append(case)
    return available


def run(args):
    results = list(entries(args.platform, args.case))
    BUILD.mkdir(exist_ok=True)
    run_dir = Path(tempfile.mkdtemp(prefix='desktop-acceptance-',
                                    dir=BUILD)).resolve()
    print(f'Report: {run_dir / "report.json"}', flush=True)
    report = {
        'platform':
            args.platform,
        'host':
            platform.platform(),
        'run_id':
            run_dir.name,
        'scope':
            'all' if args.all else 'selected',
        'started_at':
            datetime.now(timezone.utc).isoformat(),
        'checkout_head':
            PACKAGE_MANIFEST['commit'] if PACKAGED else git_output(
                'rev-parse', 'HEAD'),
        'checkout_status':
            'test-package' if PACKAGED else git_output(
                'status', '--porcelain=v1', '--untracked-files=all'),
        'input_method':
            'CoreGraphics and Accessibility'
            if args.platform == 'macos' else None,
        'cases':
            results,
        'pending_matrices': ([
            'environment combinations', 'application history sources',
            'Web plugins and browser workbench',
            'physical input and assistive technology'
        ] if args.platform == 'macos' else [
            'environment combinations', 'Web plugins and browser workbench',
            'physical input and assistive technology'
        ]),
    }
    if PACKAGED:
        report['test_package'] = PACKAGE_MANIFEST
    mapped = [case for case in results if case['coverage'] != 'unmapped']
    try:
        if mapped:
            with desktop_lock():
                native = NativeBridge(run_dir)
                try:
                    available = ready_cases(mapped, preflight(native, report))
                    if available:
                        identity = prepare_bundle(args, run_dir, report)
                        run_available(native, identity, run_dir, report,
                                      available)
                finally:
                    native.close()
    except (Blocked, OSError, ValueError, KeyError,
            subprocess.SubprocessError) as error:
        report['blocked_reason'] = str(error)
        for case in mapped:
            if case['status'] == 'Pending' and 'step' not in case:
                case.update(status='Blocked', reason=str(error))
    except KeyboardInterrupt:
        report['blocked_reason'] = 'Run interrupted by operator.'
    finally:
        failures = [case['id'] for case in results if case['status'] == 'Fail']
        report['status_counts'] = dict(
            Counter(case['status'] for case in results))
        report['confirmed_failures'] = failures
        report['complete'] = bool(results) and all(
            case['status'] == 'Pass' for case in results)
        if args.all and report['pending_matrices']:
            report['complete'] = False
        report['finished_at'] = datetime.now(timezone.utc).isoformat()
        json_write(run_dir / 'report.json', report)
    if failures:
        return 1
    return 0 if report['complete'] else 2


def run_available(native, identity, run_dir, report, cases):
    ocr_error = None
    calibrated = False

    # Run cases independent of Vision first, so a stalled native request cannot
    # prevent their execution.
    def needs_ocr(case):
        return 'screen_capture' in UI_REQUIREMENTS.get(case['id'], ())

    for case in sorted(cases, key=needs_ocr):
        if needs_ocr(case) and not calibrated:
            try:
                native.ask('calibrate', timeout=60)
            except Blocked as error:
                ocr_error = str(error)
            calibrated = True
        if needs_ocr(case) and ocr_error:
            case.update(status='Blocked',
                        reason=f'OCR calibration failed: {ocr_error}')
        else:
            run_case(native, identity, run_dir, case)
        json_write(run_dir / 'report.json', report)
        if 'cleanup_error' in case:
            report[
                'blocked_reason'] = 'Could not clean up the last test process.'
            break


def doctor():
    with tempfile.TemporaryDirectory(
            prefix='anywhere-desktop-doctor-') as directory:
        native = NativeBridge(Path(directory))
        try:
            report = native.ask('doctor')
            native.ask('calibrate', timeout=60)
            report['vision_calibration'] = True
            print(json.dumps(report, indent=2))
            return 0 if all(
                value for key, value in report.items() if key != 'existing_pids'
            ) and not report['existing_pids'] else 2
        finally:
            native.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    subcommands = parser.add_subparsers(dest='action', required=True)
    inventory = subcommands.add_parser('list',
                                       help='Print the current case inventory')
    execute = subcommands.add_parser(
        'run', help='Run scripted cases and write a report')
    subcommands.add_parser(
        'doctor', help='Check macOS prerequisites without launching Anywhere')
    for subcommand in (inventory, execute):
        subcommand.add_argument('--platform',
                                choices=('macos', 'windows'),
                                default='macos')
    scope = execute.add_mutually_exclusive_group(required=True)
    scope.add_argument('--case',
                       action='append',
                       help='Case ID, repeat to select several')
    scope.add_argument('--all',
                       action='store_true',
                       help='Include all cases in the report')
    artifact = execute.add_mutually_exclusive_group()
    artifact.add_argument('--app',
                          type=Path,
                          help='Existing signed bundle to copy into this run')
    artifact.add_argument('--build',
                          action='store_true',
                          help='Build a new bundle in this run')
    execute.add_argument(
        '--sha256', help='Expected SHA-256 of the prebuilt main executable')
    args = parser.parse_args()
    try:
        if args.action == 'list':
            print(
                json.dumps(list(entries(args.platform)),
                           ensure_ascii=False,
                           indent=2))
            return 0
        if args.action == 'doctor':
            return doctor()
        return run(args)
    except (Blocked, OSError, ValueError) as error:
        print(str(error), file=sys.stderr)
        return 2


if __name__ == '__main__':
    sys.exit(main())
