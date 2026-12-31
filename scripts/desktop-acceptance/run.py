#!/usr/bin/env python3
"""Execute Anywhere acceptance cases without a model in the desktop loop."""
import argparse
from collections import Counter
from contextlib import closing, contextmanager
from datetime import datetime, timezone
import hashlib
import zipfile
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
PACKAGE_MANIFEST = (json.loads(
    (HERE.parent /
     'manifest.json').read_text(encoding='utf-8')) if PACKAGED else None)
PHASE1_FIXTURES = BUILD / 'qa-runs' / 'phase1-fixtures'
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
SETTINGS_MARKERS = (
    ('Open at login', '登录时启动'),
    ('Add action shortcut', '添加动作快捷键'),
    ('Finder selection', '访达选中项'),
    ('File Search', '文件搜索'),
    ('Record clipboard history', '记录剪贴板历史'),
    ('All sources', '全部来源'),
    ('Saved Directories', '已保存的目录'),
)
FILE_SEARCH_PLACEHOLDERS = ['搜索文件和文件夹…', 'Search files and folders…']
CLIPBOARD_SEARCH_PLACEHOLDERS = ['搜索剪贴板历史…', 'Search clipboard history…']
FILE_FILTERS = (
    ('所有类型', 'All types'),
    ('文件', 'Files'),
    ('文件夹', 'Folders'),
    ('文档', 'Documents'),
    ('PDF', 'PDF'),
    ('图片', 'Images'),
    ('音频', 'Audio'),
    ('视频', 'Video'),
    ('压缩文件', 'Archives'),
    ('代码', 'Code'),
)
EXTRA_FIXTURES = {
    'files/extra/z-query-unique.txt': 'single character query fixture\n',
    'files/extra/multiword-alpha-beta.txt': 'multiword fixture\n',
    'files/extra/CaseNeedle-Upper.txt': 'case insensitive fixture\n',
    'files/extra/punct-a+b(qa).txt': 'punctuation fixture\n',
    'files/extra/中文文档-qa.txt': '中文文件 fixture\n',
    'files/extra/.hidden-qa-needle.txt': 'hidden fixture\n',
    'files/extra/node_modules/excluded-qa-needle.txt': 'excluded fixture\n',
    'files/filter/ftqaz-text.txt': 'filter text\n',
    'files/filter/ftqaz-doc.md': '# filter doc\n',
    'files/filter/ftqaz-doc.pdf': 'synthetic pdf placeholder\n',
    'files/filter/ftqaz-image.png': 'synthetic png placeholder\n',
    'files/filter/ftqaz-audio.mp3': 'synthetic mp3 placeholder\n',
    'files/filter/ftqaz-video.mp4': 'synthetic mp4 placeholder\n',
    'files/filter/ftqaz-archive.zip': 'synthetic zip placeholder\n',
    'files/filter/ftqaz-code.rs': 'fn main() {}\n',
    'files/filter/ftqaz-folder/child.txt': 'child of matching folder\n',
}
MARKER = 'qaocr'
MARKER_KEYS = (12, 0, 31, 8, 15)
OPTION = 1 << 19
CMD = 1 << 20
SHIFT = 1 << 17
CONTROL = 1 << 18
KEY_RETURN = 36
KEY_SPACE = 49
KEY_ESCAPE = 53
KEY_DOWN = 125
KEY_UP = 126
KEY_G = 5
KEY_K = 40
KEY_BACKSPACE = 51
KEY_FORWARD_DELETE = 117
KEY_END = 119
KEY_PAGE_UP = 116
KEY_PAGE_DOWN = 121
KEY_LEFT = 123
LAUNCH_TIMEOUT = 30
STEP_TIMEOUT = 8
POLL_INTERVAL = 0.15


class Blocked(Exception):
    """The environment or adapter could not provide valid evidence."""


class ProductFailure(Exception):
    """Expected and actual behavior differ on an observable target."""


def git_output(*arguments):
    return subprocess.check_output(['git', *arguments], cwd=ROOT,
                                   text=True).strip()


def json_write(path, payload):
    temporary = path.with_suffix('.tmp')
    temporary.write_text(json.dumps(payload, ensure_ascii=False, indent=2) +
                         '\n',
                         encoding='utf-8')
    temporary.replace(path)


def markdown_cell(value):
    return str(value).replace('|', '\\|').replace('\n', '<br>')


def write_markdown_report(path, report):
    counts = report.get('status_counts', {})
    lines = [
        f'# Anywhere macOS 实机自动化测试报告（{report.get("run_id", "")}）',
        '',
        f'- 开始：{report.get("started_at", "")}',
        f'- 结束：{report.get("finished_at", "")}',
        f'- 主机：{report.get("host", "")}',
        f'- 检出：`{report.get("checkout_head", "")}`',
        f'- 范围：`{report.get("scope", "")}`',
        f'- 结论：{"全部通过" if report.get("complete") else "存在未通过或阻塞项"}',
        '',
        '## 汇总',
        '',
        '| Pass | Fail | Blocked | Pending |',
        '| --- | --- | --- | --- |',
        '| {} | {} | {} | {} |'.format(counts.get('Pass', 0),
                                       counts.get('Fail', 0),
                                       counts.get('Blocked', 0),
                                       counts.get('Pending', 0)),
        '',
    ]
    if report.get('blocked_reason'):
        lines += [f'阻塞原因：{report["blocked_reason"]}', '']
    app = report.get('app')
    if app:
        lines += [
            '## 被测应用',
            '',
            '| 字段 | 值 |',
            '| --- | --- |',
            f'| 版本 / 构建 | {app.get("version", "")} / {app.get("build", "")} |',
            f'| 主程序 SHA-256 | `{app.get("sha256", "")}` |',
            f'| 包路径 | `{app.get("bundle", "")}` |',
            '',
        ]
    desktop = report.get('desktop')
    if desktop:
        lines += [
            '## 桌面能力',
            '',
            '| 项目 | 值 |',
            '| --- | --- |',
        ]
        for key in sorted(desktop):
            lines.append(
                f'| {markdown_cell(key)} | '
                f'{markdown_cell(json.dumps(desktop[key], ensure_ascii=False))} |'
            )
        lines.append('')
    env = report.get('environment')
    if env:
        lines += [
            '## 环境隔离与恢复',
            '',
            '| 项目 | 值 |',
            '| --- | --- |',
        ]
        for key, value in env.items():
            lines.append(
                f'| {markdown_cell(key)} | '
                f'{markdown_cell(json.dumps(value, ensure_ascii=False))} |')
        lines.append('')
    lines += [
        '## 逐项结果',
        '',
        '| 用例 | 场景 | 状态 | 最后步骤 | 原因 / 证据 |',
        '| --- | --- | --- | --- | --- |',
    ]
    for case in report.get('cases', []):
        details = []
        if case.get('reason'):
            details.append(case['reason'])
        if case.get('evidence'):
            details.append(json.dumps(case['evidence'], ensure_ascii=False))
        if case.get('cleanup_error'):
            details.append('cleanup: ' + case['cleanup_error'])
        lines.append('| {} | {} | {} | {} | {} |'.format(
            markdown_cell(case.get('id', '')),
            markdown_cell(case.get('scenario', '')),
            markdown_cell(case.get('status', '')),
            markdown_cell(case.get('step', '')),
            markdown_cell('; '.join(details)),
        ))
    lines.append('')
    path.write_text('\n'.join(lines), encoding='utf-8')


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


def macos_tool(name, run_dir):
    """A test package already carries its signed adapter. Build only in a checkout."""
    if PACKAGED:
        binary = ROOT.parents[1] / 'Helpers' / name
    else:
        tools = ROOT / 'scripts/macos-tools'
        target = tools / 'target'
        command([
            'cargo', 'build', '--locked', '--manifest-path',
            tools / 'Cargo.toml', '--target-dir', target, '--bin', name
        ],
                timeout=600,
                log=run_dir / f'{name}-build.log')
        binary = target / 'debug' / name
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise Blocked(f'Missing macOS test tool: {binary}')
    return binary


class NativeBridge:
    """Keep Vision warmed and bound every request, including native IPC."""

    def __init__(self, run_dir):
        if platform.system() != 'Darwin':
            raise Blocked(
                'The macOS adapter requires an interactive macOS host.')
        binary = macos_tool('mac-desktop', run_dir)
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
    launch_services = Path(
        '/System/Library/Frameworks/CoreServices.framework/Frameworks/'
        'LaunchServices.framework/Support/lsregister')
    if launch_services.is_file():
        command([launch_services, '-f', target],
                timeout=30,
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
        try:
            last = probe()
        except Blocked as error:
            if 'AX -25202' not in str(error) and 'AX -25204' not in str(error):
                raise
            last = str(error)
        else:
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


def sqlite_rows(path, query, params=()):
    if not path.is_file():
        try:
            path = path.with_name(path.name)
        except OSError:
            pass
    if not path.is_file():
        return []
    try:
        with closing(
                sqlite3.connect(f'{path.as_uri()}?mode=ro', uri=True,
                                timeout=3)) as store:
            return store.execute(query, params).fetchall()
    except sqlite3.Error:
        return []


def sqlite_quick_check(path):
    with closing(
            sqlite3.connect(f'{path.as_uri()}?mode=ro', uri=True,
                            timeout=3)) as store:
        return store.execute('PRAGMA quick_check').fetchall()


def clipboard_bytes():
    return subprocess.check_output(['/usr/bin/pbpaste'], timeout=5)


def clipboard_text():
    return clipboard_bytes().decode('utf-8', errors='replace')


def set_clipboard_text(text):
    subprocess.run(['/usr/bin/pbcopy'],
                   input=text.encode('utf-8'),
                   timeout=5,
                   check=True)


def set_clipboard_bytes(data):
    subprocess.run(['/usr/bin/pbcopy'], input=data, timeout=5, check=True)


def wait_clipboard(expected, timeout=STEP_TIMEOUT, description='clipboard'):
    return wait_for(clipboard_text, lambda text: text == expected, timeout,
                    f'{description} did not become {expected!r}')


def wait_sqlite(path, query, accept, timeout, description, params=()):
    return wait_for(lambda: sqlite_rows(path, query, params), accept, timeout,
                    description)


def ensure_phase1_fixtures():
    root = PHASE1_FIXTURES
    manifest = root / 'manifest.json'
    log = BUILD / 'qa-runs' / 'phase1-fixtures.log'
    log.parent.mkdir(parents=True, exist_ok=True)
    if not manifest.is_file():
        command([
            sys.executable, ROOT / 'scripts/test-package/fixtures.py', root,
            '--count', '160'
        ],
                timeout=120,
                log=log)
    for relative, content in EXTRA_FIXTURES.items():
        path = root / relative
        if not path.exists():
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content, encoding='utf-8')
    return root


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
        self.launch_count = 0

    def step(self, name):
        self.result['step'] = name
        self.result.setdefault('steps', []).append(name)
        json_write(self.directory / 'progress.json', self.result)
        print(f'[{self.result["id"]}] {name}', file=sys.stderr, flush=True)

    def note(self, key, value):
        self.result.setdefault('evidence', {})[key] = value
        json_write(self.directory / 'progress.json', self.result)

    def ask(self, name, **arguments):
        return self.native.ask(name,
                               pid=self.pid,
                               executable=self.identity['executable'],
                               **arguments)

    def launch(self, *, seed_settings=None, extra_env=None, fresh=True):
        self.step('Launch verified app with fresh data and plugin directories'
                  if fresh else 'Relaunch verified app with existing data')
        if not self.native.ask('doctor')['interactive']:
            raise Blocked('The console desktop locked before bundle launch.')
        require_no_instance(self.native, self.identity['executable'])
        if sha256(Path(self.identity['executable'])) != self.identity['sha256']:
            raise Blocked('The run executable changed after verification.')
        if fresh:
            self.data.mkdir()
            self.plugins.mkdir()
            if seed_settings is not None:
                settings = self.data / 'settings.json'
                settings.write_text(
                    json.dumps(seed_settings, ensure_ascii=False, indent=2) +
                    '\n',
                    encoding='utf-8')
        else:
            self.launch_count += 1
            self.app_log = self.directory / f'app-{self.launch_count}.log'
        self.launch_requested = True
        arguments = [
            '/usr/bin/open', '-g', '--env', f'ANYWHERE_DATA_DIR={self.data}',
            '--env', f'ANYWHERE_PLUGIN_DIR={self.plugins}'
        ]
        for key, value in (extra_env or {}).items():
            arguments.extend(['--env', f'{key}={value}'])
        arguments.extend([
            '--env', 'RUST_LOG=anywhere_gpui=debug', '--stderr', self.app_log,
            self.identity['bundle']
        ])
        command(arguments,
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
        if fresh:
            self.wait_for_runtime()
        else:
            wait_for(lambda: 'global_hotkeys_registered' in self.log_text(),
                     bool, LAUNCH_TIMEOUT,
                     'The relaunched app did not finish runtime startup')

    def relaunch(self):
        self.step('Stop the verified app before relaunch')
        self.stop()
        self.launch(fresh=False)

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

        def initialized():
            log = self.log_text()
            return ('global_hotkeys_registered' in log and
                    log.count('status_menu_populated') >= 2)

        wait_for(initialized, bool, STEP_TIMEOUT,
                 'The status menu did not finish initializing')
        deadline = time.monotonic() + STEP_TIMEOUT
        last = None
        while time.monotonic() < deadline:
            try:
                self.ask('open-status')
                break
            except Blocked as error:
                last = str(error)
                time.sleep(POLL_INTERVAL)
        else:
            raise Blocked(
                f'The native status menu did not open; last observation: {last!r}'
            )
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

    def _control_args(self,
                      labels=None,
                      role=None,
                      identifier=None,
                      index=None):
        args = {}
        if labels is not None:
            args['labels'] = [labels] if isinstance(labels,
                                                    str) else list(labels)
        if role is not None:
            args['role'] = role
        if identifier is not None:
            args['identifier'] = identifier
        if index is not None:
            args['index'] = index
        return args

    def control(self,
                *,
                labels=None,
                role=None,
                identifier=None,
                index=None,
                timeout=STEP_TIMEOUT):
        args = self._control_args(labels, role, identifier, index)
        selector = labels or identifier or role
        wait_for(lambda: self.ask('control-value', **args),
                 lambda state: state.get('present'), timeout,
                 f'AX control not available: {selector!r}')
        return self.ask('control-value', **args)

    def await_value(self,
                    expected,
                    *,
                    labels=None,
                    role=None,
                    identifier=None,
                    index=None,
                    timeout=STEP_TIMEOUT):
        args = self._control_args(labels, role, identifier, index)
        selector = labels or identifier or role
        return wait_for(
            lambda: self.ask('control-value', **args), lambda state: state.get(
                'present') and state.get('value') == expected, timeout,
            f'AX control value did not become {expected!r}: {selector!r}')

    def press_control(self,
                      labels,
                      *,
                      role=None,
                      index=None,
                      timeout=STEP_TIMEOUT):
        args = self._control_args(labels, role, None, index)
        self.control(labels=labels, role=role, index=index, timeout=timeout)
        result = self.ask('press-control', **args)
        if not result.get('pressed'):
            raise Blocked(f'AX control could not be pressed: {labels!r}')
        time.sleep(0.05)

    def reveal_control(self, labels, *, role=None, identifier=None, index=None):
        args = self._control_args(labels, role, identifier, index)
        result = self.ask('reveal-control', **args)
        if not result.get('found'):
            raise Blocked(f'AX control was not found: {labels or identifier!r}')
        if not result.get('visible'):
            raise Blocked(
                f'AX control could not be brought onscreen: {labels!r}')
        return result

    def click_control(self,
                      labels,
                      *,
                      role=None,
                      index=None,
                      timeout=STEP_TIMEOUT):
        args = self._control_args(labels, role, None, index)
        self.control(labels=labels, role=role, index=index, timeout=timeout)
        result = self.ask('click-control', **args)
        if not result.get('clicked'):
            raise Blocked(f'AX control could not be clicked: {labels!r}')
        time.sleep(0.05)

    def set_control(self,
                    value,
                    *,
                    labels=None,
                    role=None,
                    identifier=None,
                    index=None,
                    timeout=STEP_TIMEOUT):
        args = self._control_args(labels, role, identifier, index)
        self.control(labels=labels,
                     role=role,
                     identifier=identifier,
                     index=index,
                     timeout=timeout)
        result = self.ask('set-value', expected=value, **args)
        if not result.get('set'):
            raise Blocked(
                f'AX value could not be set: {labels or identifier!r}')
        return result

    def set_checkbox(self, labels, expected, *, timeout=STEP_TIMEOUT):
        state = self.control(labels=labels, role='AXCheckBox', timeout=timeout)
        want = '1' if expected else '0'
        if state.get('value') != want:
            self.reveal_control(labels=labels, role='AXCheckBox')
            self.click_control(labels=labels, role='AXCheckBox')
            state = self.await_value(want,
                                     labels=labels,
                                     role='AXCheckBox',
                                     timeout=timeout)
        return state

    def wait_text(self, text, timeout=STEP_TIMEOUT):
        return wait_for(lambda: self.ask('has-text', expected=text),
                        lambda state: state.get('present'), timeout,
                        f'Expected visible AX text containing {text!r}')

    def wait_any_text(self, texts, timeout=STEP_TIMEOUT):
        return wait_for(
            lambda: any(
                self.ask('has-text', expected=text).get('present')
                for text in texts), bool, timeout,
            f'Expected visible AX text containing any of {texts!r}')

    def wait_text_absent(self, text, timeout=STEP_TIMEOUT):
        return wait_for(lambda: self.ask('has-text', expected=text),
                        lambda state: not state.get('present'), timeout,
                        f'Expected AX text to disappear: {text!r}')

    def wait_ocr_text(self, labels, timeout=STEP_TIMEOUT):
        return wait_for(lambda: self.ask('ocr-window', labels=list(labels)),
                        lambda state: state.get('matches'), timeout,
                        f'OCR did not find expected window text: {labels!r}')

    def key(self, key, modifiers=0):
        self.ask('key', key=key, modifiers=modifiers)
        time.sleep(0.06)

    def wait_hotkeys(self):
        wait_for(lambda: 'global_hotkeys_registered' in self.log_text(), bool,
                 STEP_TIMEOUT, 'Global hotkeys did not register')

    def show_launcher(self):
        self.wait_hotkeys()
        visible = False
        try:
            visible = self.ask('read-input', identifier=INPUT_ID,
                               expected='').get('present', False)
        except Blocked:
            visible = False
        if not visible:
            self.ask('global-key', key=KEY_SPACE, modifiers=OPTION)
            wait_for(
                lambda: self.ask('read-input', identifier=INPUT_ID, expected=''
                                ),
                lambda state: state.get('present') and state.get('focused'),
                STEP_TIMEOUT, 'Launcher input did not become visible')
        self.ask('activate')
        wait_for(
            lambda: self.ask('read-input', identifier=INPUT_ID, expected=''),
            lambda state: state.get('present') and state.get('focused'),
            STEP_TIMEOUT, 'Launcher input did not stay focused')

    def set_launcher_query(self, query):
        self.set_control(query, identifier=INPUT_ID)
        wait_for(
            lambda: self.ask('control-value', identifier=INPUT_ID),
            lambda state: state.get('present') and state.get('value') == query,
            STEP_TIMEOUT, f'Launcher query did not become {query!r}')
        time.sleep(0.35)

    def open_search(self, query=None):
        self.show_launcher()
        if query is not None:
            self.set_launcher_query(query)

    def press_result(self, labels, *, role='AXButton', index=None):
        self.press_control(labels, role=role, index=index)
        time.sleep(0.12)

    def open_search_action(self, query, action_labels, *, index=None):
        self.open_search(query)
        self.press_result(action_labels, index=index)

    def open_settings(self):
        self.menu(SETTINGS_LABELS)
        wait_for(lambda: self.ask('has-control', labels=['通用', 'General']),
                 lambda state: state.get('present'), STEP_TIMEOUT,
                 'The settings window did not expose its category navigation')

    def open_settings_category(self, labels, markers):
        self.press_control(labels, role='AXButton')
        wait_for(lambda: self.ask('has-control', labels=list(markers)),
                 lambda state: state.get('present'), STEP_TIMEOUT,
                 f'Setting category content did not appear: {labels!r}')

    def save_settings_if_present(self):
        try:
            state = self.ask('control-value',
                             labels=['保存修改', 'Save changes'],
                             role='AXButton',
                             index=0)
        except Blocked:
            return False
        if state.get('present'):
            self.ask('press-control',
                     labels=['保存修改', 'Save changes'],
                     role='AXButton',
                     index=0)
            time.sleep(0.35)
            return True
        return False

    def windows(self):
        return self.ask('windows').get('windows', [])

    def cg_windows(self):
        return self.ask('cg-windows').get('windows', [])

    def wait_window_identifier(self,
                               identifier,
                               present=True,
                               timeout=STEP_TIMEOUT):
        accept = (lambda found: found) if present else (lambda found: not found)
        return wait_for(
            lambda: any(
                window.get('identifier') == identifier
                for window in self.windows()), accept, timeout,
            f'Window {identifier!r} visibility did not become {present!r}')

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


def choose_panel_path(case, target):
    wait_for(lambda: case.ask('has-control', labels=['打开', 'Open']),
             lambda state: state.get('present'), STEP_TIMEOUT,
             'Native open panel did not appear')
    case.key(KEY_G, CMD | SHIFT)
    wait_for(lambda: case.ask('control-value', identifier='PathTextField'),
             lambda state: state.get('present'), STEP_TIMEOUT,
             'Go-to-folder field did not appear')
    case.set_control(str(target), identifier='PathTextField')
    case.await_value(str(target), identifier='PathTextField')
    case.key(KEY_RETURN)
    wait_for(lambda: case.ask('control-value', identifier='PathTextField'),
             lambda state: not state.get('present'), STEP_TIMEOUT,
             'Go-to-folder sheet did not close')
    case.press_control(['打开', 'Open'], role='AXButton')


def read_settings(case):
    path = case.data / 'settings.json'
    if not path.is_file():
        return {}
    try:
        return json.loads(path.read_text(encoding='utf-8'))
    except json.JSONDecodeError:
        return {}


def close_settings(case):
    case.key(KEY_ESCAPE)
    wait_for(lambda: case.ask('has-control', labels=['通用', 'General']),
             lambda state: not state.get('present'), STEP_TIMEOUT,
             'Settings window did not close')


def authorize_search_root(case, root):
    case.open_settings()
    case.open_settings_category(['搜索', 'Search'], ['文件搜索', 'File Search'])
    case.press_control(
        ['授权搜索目录', 'Authorize search directories', 'Authorize search folders'],
        role='AXButton')
    choose_panel_path(case, root)
    bookmarks = case.data / 'search-access' / 'bookmarks.json'
    wait_for(
        lambda: bookmarks.is_file() and str(root.resolve()) in bookmarks.
        read_text(encoding='utf-8', errors='replace'), bool, STEP_TIMEOUT,
        'The authorized search root was not persisted into bookmarks.json')
    wait_for(
        lambda: case.ask('control-value',
                         labels=['保存修改', 'Save changes'],
                         role='AXButton',
                         index=0), lambda state: state.get('present'),
        STEP_TIMEOUT, 'Authorized search root did not mark settings as dirty')
    case.save_settings_if_present()
    wait_for(
        lambda: str(root.resolve()) in
        (read_settings(case).get('fileSearchRoots') or []), bool, STEP_TIMEOUT,
        'Authorized search root did not persist into settings.json')
    case.set_checkbox(['文件搜索', 'File Search'], True)
    wait_for(lambda: read_settings(case).get('fileSearchEnabled') is True, bool,
             STEP_TIMEOUT,
             'File Search enablement did not persist into settings.json')
    close_settings(case)
    case.note('search_root_authorized', str(root))


def open_file_search_page(case, query=None):
    case.open_search_action('文件搜索', ['搜索', 'Search'])
    wait_for(
        lambda: case.ask('control-value',
                         role='AXTextField',
                         labels=FILE_SEARCH_PLACEHOLDERS),
        lambda state: state.get('present'), STEP_TIMEOUT,
        'The file search input did not appear')
    if query is not None:
        case.set_control(query,
                         role='AXTextField',
                         labels=FILE_SEARCH_PLACEHOLDERS)
        case.await_value(query,
                         role='AXTextField',
                         labels=FILE_SEARCH_PLACEHOLDERS)


def folded_ocr(text):
    return re.sub(r'\s+', '', text).lower()


def window_ocr_text(case):
    return case.ask('ocr-window', labels=[]).get('text', '')


def wait_window_text(case, expected, timeout=STEP_TIMEOUT):
    needle = folded_ocr(expected)
    wait_for(lambda: folded_ocr(window_ocr_text(case)),
             lambda text: needle in text, timeout,
             f'Window text did not contain {expected!r}')


def wait_window_all(case, parts, timeout=STEP_TIMEOUT):
    needles = [folded_ocr(part) for part in parts]
    wait_for(lambda: folded_ocr(window_ocr_text(case)),
             lambda text: all(needle in text for needle in needles), timeout,
             f'Window text did not contain all of {parts!r}')


def wait_window_text_absent(case, text, timeout=STEP_TIMEOUT):
    needle = folded_ocr(text)
    wait_for(lambda: folded_ocr(window_ocr_text(case)),
             lambda current: needle not in current, timeout,
             f'Window text still contained {text!r}')


def wait_ocr_absent(case, labels, timeout=STEP_TIMEOUT):
    needles = [folded_ocr(label) for label in labels]
    wait_for(lambda: folded_ocr(window_ocr_text(case)),
             lambda text: all(needle not in text for needle in needles),
             timeout, f'OCR text still contained any of {labels!r}')


def wait_file_count(case, count, timeout=STEP_TIMEOUT):
    markers = [f'找到 {count} 项', f'{count} found']
    if count == 0:
        markers += ['没有匹配的文件', 'No matching files']
    folded_markers = [folded_ocr(marker) for marker in markers]
    wait_for(lambda: folded_ocr(window_ocr_text(case)),
             lambda text: any(marker in text for marker in folded_markers),
             timeout, f'File search result count did not become {count}')


def open_settings_clipboard(case):
    case.open_settings()
    case.open_settings_category(['剪贴板', 'Clipboard'],
                                ['记录剪贴板历史', 'Record clipboard history'])


def wait_clipboard_recording(case, expected):
    database = case.data / 'clipboard-history.sqlite3'
    wait_for(
        lambda: sqlite_rows(
            database, 'SELECT recording FROM clipboard_settings WHERE id = 1'),
        lambda rows: rows == [(expected,)], STEP_TIMEOUT,
        f'Clipboard recording did not become {expected}')
    return database


def enable_clipboard_recording(case):
    open_settings_clipboard(case)
    case.set_checkbox(['记录剪贴板历史', 'Record clipboard history'], True)
    database = wait_clipboard_recording(case, 1)
    case.save_settings_if_present()
    close_settings(case)
    case.note('clipboard_recording', 1)
    return database


def clipboard_item_count(case):
    database = case.data / 'clipboard-history.sqlite3'
    rows = sqlite_rows(database, 'SELECT COUNT(*) FROM clipboard_items')
    return int(rows[0][0]) if rows else 0


def wait_clipboard_item_count(case, expected, timeout=STEP_TIMEOUT):
    database = case.data / 'clipboard-history.sqlite3'
    wait_for(
        lambda: sqlite_rows(database, 'SELECT COUNT(*) FROM clipboard_items'),
        lambda rows: rows == [(expected,)], timeout,
        f'Clipboard item count did not become {expected}')


def open_clipboard_history_page(case):
    case.open_search_action('剪贴板历史', ['运行', 'Run', '打开', 'Open'])
    wait_for(
        lambda: case.ask('control-value',
                         role='AXTextField',
                         labels=CLIPBOARD_SEARCH_PLACEHOLDERS),
        lambda state: state.get('present'), STEP_TIMEOUT,
        'Clipboard history search input did not appear')


def open_plugin_manager(case, kind):
    case.open_settings()
    case.open_settings_category(['功能', 'Features'], ['Git'])
    index = 1 if kind == 'native' else 0
    case.reveal_control(['管理…', 'Manage…'], role='AXButton', index=index)
    case.press_control(['管理…', 'Manage…'], role='AXButton', index=index)
    wait_for(lambda: case.ask('has-control', labels=['导入', 'Import']),
             lambda state: state.get('present'), STEP_TIMEOUT,
             'Plugin manager did not show its import control')
    tab_labels = (['原生插件', 'Native plugins']
                  if kind == 'native' else ['Web 工具', 'Web tools'])
    wait_for(lambda: case.ask('has-control', labels=tab_labels),
             lambda state: state.get('present'), STEP_TIMEOUT,
             f'Plugin manager tab did not appear: {tab_labels!r}')


def open_plugin_review(case, kind, package_path):
    open_plugin_manager(case, kind)
    case.press_control(['导入', 'Import'], role='AXButton')
    choose_panel_path(case, package_path)
    wait_for(
        lambda: case.ask('control-value',
                         labels=['批准并安装', 'Approve and install'],
                         role='AXButton'), lambda state: state.get('present'),
        STEP_TIMEOUT, 'Plugin review page did not appear')


def approve_plugin_review(case):
    case.press_control(['批准并安装', 'Approve and install'], role='AXButton')
    wait_for(lambda: case.ask('has-control', labels=['导入', 'Import']),
             lambda state: state.get('present'), STEP_TIMEOUT,
             'Plugin manager did not return after approval')


def open_json_workspace(case):
    case.open_search_action('JSON Workspace', ['运行', 'Run'])
    wait_for(
        lambda: case.ask('control-value', identifier='plugin-workspace-input'),
        lambda state: state.get('present'), STEP_TIMEOUT,
        'JSON Workspace input did not appear')


def set_json_input(case, text, marker):
    case.set_control(text, identifier='plugin-workspace-input')
    wait_for(
        lambda: case.ask('control-value', identifier='plugin-workspace-input'),
        lambda state: state.get('present') and marker in state.get('value', ''),
        STEP_TIMEOUT, 'JSON Workspace input did not settle')


def json_workspace_operation(case, labels):
    case.press_control(['操作', 'Actions'], role='AXButton')
    wait_for(
        lambda: case.ask(
            'control-value', role='AXStaticText', labels=list(labels)),
        lambda state: state.get('present'), STEP_TIMEOUT,
        f'JSON Workspace action did not appear: {labels!r}')
    case.click_control(list(labels), role='AXStaticText')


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
    for labels, markers in zip(SETTINGS_CATEGORIES, SETTINGS_MARKERS):
        case.step(f'Open and verify selected settings category: {labels[0]}')
        wait_for(lambda: case.ask('settings-category', labels=labels),
                 lambda state: state['found'], STEP_TIMEOUT,
                 f'Setting category is not available through AX: {labels[0]}')
        if not case.ask('settings-category', labels=labels,
                        expected='press')['found']:
            raise Blocked(
                f'The settings category became unavailable: {labels[0]}')
        wait_for(
            lambda: case.ask('has-control', labels=[*markers]),
            lambda state: state['present'], STEP_TIMEOUT,
            f'Setting category content could not be confirmed: {labels[0]}')


def invalid_data_override(case):
    case.step(
        'Verify invalid ANYWHERE_DATA_DIR overrides fail before persistence')
    fake_home = case.directory / 'home'
    fake_home.mkdir()
    invalid_values = [
        'relative-path',
        str(case.directory / 'nested' / '..' / 'outside'),
        '/',
        '/dev/null/phase1-data',
    ]
    logs = []
    for value in invalid_values:
        env = app_environment()
        env.update({
            'HOME': str(fake_home),
            'ANYWHERE_DATA_DIR': value,
            'ANYWHERE_PLUGIN_DIR': str(case.plugins),
            'RUST_LOG': 'anywhere_gpui=debug',
        })
        process = subprocess.Popen(
            [case.identity['executable']],
            cwd=case.directory,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        try:
            output, error = process.communicate(timeout=1.5)
        except subprocess.TimeoutExpired:
            process.terminate()
            try:
                output, error = process.communicate(timeout=3)
            except subprocess.TimeoutExpired:
                process.kill()
                output, error = process.communicate()
        log = (output or '') + (error or '')
        logs.append({
            'override': value,
            'exit': process.returncode,
            'error': log[-300:]
        })
        if ('ANYWHERE_DATA_DIR' not in log and
                'shared_runtime_unavailable' not in log and
                'Not a directory' not in log):
            raise ProductFailure(
                f'Invalid data override {value!r} did not report an error: '
                f'{log[-300:]!r}')
    default_data = fake_home / 'Library' / 'Application Support' / 'Anywhere'
    if default_data.exists():
        raise ProductFailure(
            'An invalid data override wrote the default personal data path')
    if (case.directory / 'relative-path').exists():
        raise ProductFailure('Relative data override created a local directory')
    case.note('invalid_overrides', logs)


def single_instance(case):
    case.launch()
    pid = case.pid
    case.step('Open the same bundle again and verify single instance reuse')
    command([
        '/usr/bin/open', '-g', '--env', f'ANYWHERE_DATA_DIR={case.data}',
        '--env', f'ANYWHERE_PLUGIN_DIR={case.plugins}', case.identity['bundle']
    ],
            timeout=15,
            log=case.directory / 'second-open.log')
    time.sleep(1.0)
    state = case.ask('running')
    if state['pids'] != [pid] or state['target_pids'] != [pid]:
        raise ProductFailure(f'Second open created another instance: {state!r}')
    case.note('single_pid', pid)


def quit_cleanup(case):
    case.launch()
    case.step('Quit via status menu and verify processes and databases')
    case.menu(['Quit Anywhere', '退出 Anywhere'])
    wait_for(lambda: case.ask('running')['target_pids'], lambda pids: not pids,
             STEP_TIMEOUT,
             'The app did not exit after the Quit status menu item')
    case.launch_requested = False
    checks = {}
    for database in sorted(case.data.glob('*.sqlite3')):
        result = sqlite_quick_check(database)
        checks[database.name] = result
        if result != [('ok',)]:
            raise ProductFailure(
                f'SQLite quick_check failed for {database.name}: {result!r}')
    case.note('sqlite_quick_check', checks)


def launcher_zero_result(case):
    case.launch()
    case.step('Show a real result, then replace query with zero matches')
    case.open_search('JSON Workspace')
    wait_for(lambda: case.ask('has-control', labels=['运行', 'Run']),
             lambda state: state.get('present'), STEP_TIMEOUT,
             'JSON Workspace result did not appear')
    zero = 'qa-zero-no-such-result-xyz'
    case.set_launcher_query(zero)
    wait_for(
        lambda: case.ask('has-control', labels=['运行', 'Run']),
        lambda state: not state.get('present'), STEP_TIMEOUT,
        'Old result action remained after switching to a zero-result query')
    case.step('Press Down and Return and verify no stale action executes')
    case.key(KEY_DOWN)
    case.key(KEY_RETURN)
    time.sleep(0.6)
    if not case.ask('running')['target_pids']:
        raise ProductFailure('App exited after zero-result Return')
    workspace = case.ask('control-value', identifier='plugin-workspace-input')
    if workspace.get('present'):
        raise ProductFailure(
            'A stale JSON Workspace action executed after zero-result query')
    case.note('zero_result_query', zero)


def settings_defaults(case):
    case.launch()
    if (case.data / 'settings.json').exists():
        raise ProductFailure('Fresh run unexpectedly contained settings.json')
    case.open_settings()
    case.open_settings_category(['通用', 'General'], ['Open at login', '登录时启动'])
    defaults = case.ask('has-control', labels=['跟随系统', 'System default'])
    if defaults.get('count', 0) < 3:
        raise ProductFailure(
            f'Expected three system-default selectors, got {defaults!r}')
    if case.control(labels=['登录时启动', 'Open at login'],
                    role='AXCheckBox').get('value') != '0':
        raise ProductFailure('Launch at login default is not off')

    case.open_settings_category(['上下文', 'Context'],
                                ['Finder selection', '访达选中项'])
    for labels in (['访达选中项', 'Finder selection'], ['选中文本', 'Selected text'],
                   ['浏览器当前页面', 'Browser current page']):
        if case.control(labels=labels, role='AXCheckBox').get('value') != '1':
            raise ProductFailure(f'Context capture default is off: {labels!r}')

    case.open_settings_category(['搜索', 'Search'], ['File Search', '文件搜索'])
    for labels in (['文件搜索', 'File Search'
                   ], ['在全局搜索中显示文件', 'Include files in global search'],
                   ['包含隐藏文件', 'Include hidden files']):
        if case.control(labels=labels, role='AXCheckBox').get('value') != '0':
            raise ProductFailure(f'Search default is not off: {labels!r}')
    if not case.ask('has-control', labels=['系统索引', 'System Index'
                                          ]).get('present'):
        raise ProductFailure('Default file search engine is not System Index')

    case.open_settings_category(['剪贴板', 'Clipboard'],
                                ['记录剪贴板历史', 'Record clipboard history'])
    if case.control(labels=['记录剪贴板历史', 'Record clipboard history'],
                    role='AXCheckBox').get('value') != '0':
        raise ProductFailure('Clipboard history recording default is not off')
    if case.control(labels=['剪贴板文本', 'Clipboard text'],
                    role='AXCheckBox').get('value') != '1':
        raise ProductFailure('Clipboard text capture default is not on')

    case.open_settings_category(['功能', 'Features'],
                                ['Saved Directories', '已保存的目录'])
    for labels in (['Git'], ['URL'], ['App History',
                                      '应用历史'], ['Browser Workbench', '浏览器']):
        if case.control(labels=labels, role='AXCheckBox').get('value') != '1':
            raise ProductFailure(f'Feature default is off: {labels}')
    case.note('fresh_defaults', 'verified')


def clipboard_default_and_enable(case):
    case.launch()
    old_marker = 'qa pre-enable marker 001'
    new_marker = 'qa enabled marker 002'
    set_clipboard_text(old_marker)
    case.step('Open clipboard history while recording is disabled')
    open_clipboard_history_page(case)
    recording = case.ask('control-value',
                         role='AXTextField',
                         labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    if not recording.get('present'):
        raise ProductFailure('Clipboard history page did not load')
    database = case.data / 'clipboard-history.sqlite3'
    wait_for(
        lambda: sqlite_rows(
            database, 'SELECT recording FROM clipboard_settings WHERE id = 1'),
        lambda rows: rows in ([], [(0,)]), STEP_TIMEOUT,
        'Clipboard recording changed before user enabled it')
    time.sleep(0.7)
    if clipboard_item_count(case) != 0:
        raise ProductFailure('Clipboard item was recorded while disabled')

    database = enable_clipboard_recording(case)
    if clipboard_item_count(case) != 0:
        raise ProductFailure('Pre-enable clipboard item was backfilled')
    set_clipboard_text(new_marker)
    wait_for(
        lambda: sqlite_rows(
            database,
            'SELECT COUNT(*) FROM clipboard_items WHERE search_text LIKE ?',
            ('%' + new_marker.lower() + '%',)), lambda rows: rows == [(1,)],
        STEP_TIMEOUT, 'New clipboard item was not recorded after enabling')
    wait_clipboard_item_count(case, 1)
    old_rows = sqlite_rows(
        database,
        'SELECT COUNT(*) FROM clipboard_items WHERE search_text LIKE ?',
        ('%' + old_marker.lower() + '%',))
    if old_rows != [(0,)]:
        raise ProductFailure('Old clipboard item was backfilled after enabling')
    case.note('clipboard_items_after_enable', 1)


def clipboard_history_search_copy(case):
    case.launch()
    enable_clipboard_recording(case)
    items = ['QA history alpha', 'QA history beta', 'QA history gamma']
    for count, item in enumerate(items, 1):
        set_clipboard_text(item)
        wait_clipboard_item_count(case, count)
    open_clipboard_history_page(case)
    case.wait_text('QA history gamma')
    case.set_control('beta',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    case.await_value('beta',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    case.wait_text('QA history beta')
    case.wait_text_absent('QA history gamma')
    sentinel = 'QA clipboard sentinel 003'
    set_clipboard_text(sentinel)
    time.sleep(0.4)
    if clipboard_text() != sentinel:
        raise Blocked('Could not install clipboard sentinel')
    case.key(KEY_DOWN)
    time.sleep(0.2)
    if clipboard_text() != sentinel:
        raise ProductFailure('Selecting a history row copied it prematurely')
    case.key(KEY_RETURN)
    wait_clipboard('QA history beta', description='Copied history selection')
    case.note('clipboard_search', 'beta')


def native_json_copy_actions(case):
    case.launch()
    open_json_workspace(case)
    compact = r'{"n":900719925474099312345,"x":1e9999,"n":2,"s":"\u0041"}'
    formatted = ('{\n'
                 '  "n": 900719925474099312345,\n'
                 '  "x": 1e9999,\n'
                 '  "n": 2,\n'
                 '  "s": "\\u0041"\n'
                 '}')
    set_json_input(case, compact, '900719925474099312345')
    wait_for(
        lambda: case.ask('control-value', identifier='plugin-workspace-input'),
        lambda state: state.get('value') == formatted, STEP_TIMEOUT,
        'JSON Workspace formatting was not token-preserving')
    case.note('formatted_preserved', True)

    case.step('Copy formatted, minified, escaped and query result variants')
    json_workspace_operation(case, ['复制格式化', 'Copy formatted'])
    wait_clipboard(formatted, description='Copy formatted')
    json_workspace_operation(case, ['复制压缩', 'Copy minified'])
    wait_clipboard(compact, description='Copy minified')
    escaped = json.dumps(compact, separators=(',', ':'))
    json_workspace_operation(case, ['复制转义', 'Copy escaped'])
    wait_clipboard(escaped, description='Copy escaped')
    case.note('copy_variants', 'formatted, minified, escaped')

    query_doc = '{"users":[{"name":"Ada"},{"name":"林"}]}'
    set_json_input(case, query_doc, 'users')
    case.press_control(['JSONPath'], role='AXButton')
    case.set_control('.users[1].name', identifier='plugin-workspace-formula')
    case.await_value('.users[1].name', identifier='plugin-workspace-formula')
    case.press_control(['运行', 'Run'], role='AXButton')
    wait_for(
        lambda: case.ask('control-value', identifier='plugin-workspace-output'),
        lambda state: state.get('value') == '"林"', STEP_TIMEOUT,
        'JSONPath output did not produce the query result')
    case.press_control(['复制结果', 'Copy result'], role='AXButton')
    wait_clipboard('"林"', description='Copy query result')
    case.note('query_result_copy', '"林"')


def native_json_modes(case):
    case.launch()
    open_json_workspace(case)
    document = ('{"users":[{"name":"Ada","age":30},'
                '{"name":"林","age":20}],"empty":[],"n":1}')
    set_json_input(case, document, 'Ada')
    case.press_control(['JSONPath'], role='AXButton')
    case.set_control('', identifier='plugin-workspace-formula')
    case.press_control(['运行', 'Run'], role='AXButton')
    wait_for(
        lambda: case.ask('control-value', identifier='plugin-workspace-output'),
        lambda state: state.get('present') and '"name": "Ada"' in state.get(
            'value', ''), STEP_TIMEOUT,
        'Empty formula did not display the formatted document')
    case.wait_any_text(['结果 1', 'Results 1'])

    case.set_control('.users[1].name', identifier='plugin-workspace-formula')
    case.await_value('.users[1].name', identifier='plugin-workspace-formula')
    case.press_control(['运行', 'Run'], role='AXButton')
    wait_for(
        lambda: case.ask('control-value', identifier='plugin-workspace-output'),
        lambda state: state.get('value') == '"林"', STEP_TIMEOUT,
        'JSONPath .users[1].name did not produce the Chinese name')

    case.set_control('.missing', identifier='plugin-workspace-formula')
    case.await_value('.missing', identifier='plugin-workspace-formula')
    case.press_control(['运行', 'Run'], role='AXButton')
    wait_for(
        lambda: case.ask('control-value', identifier='plugin-workspace-output'),
        lambda state: state.get('value') == '[]', STEP_TIMEOUT,
        'Missing JSONPath did not produce []')
    case.wait_any_text(['结果 0', 'Results 0'])

    case.set_control('.empty', identifier='plugin-workspace-formula')
    case.await_value('.empty', identifier='plugin-workspace-formula')
    case.press_control(['运行', 'Run'], role='AXButton')
    wait_for(
        lambda: case.ask('control-value', identifier='plugin-workspace-output'),
        lambda state: state.get('value') == '[]', STEP_TIMEOUT,
        'Empty array JSONPath did not produce []')
    case.wait_any_text(['结果 1', 'Results 1'])

    case.step('Verify JavaScript precision guard and Ctrl+Tab mode switch')
    big = '{"n":900719925474099312345}'
    set_json_input(case, big, '900719925474099312345')
    case.press_control(['JavaScript'], role='AXButton')
    case.set_control('.n', identifier='plugin-workspace-formula')
    case.await_value('.n', identifier='plugin-workspace-formula')
    case.press_control(['运行', 'Run'], role='AXButton')
    case.wait_text(
        'JavaScript would lose numeric precision. Use JSONPath for this document.'
    )
    case.key(48, CONTROL)
    wait_for(
        lambda: case.ask('control-value', identifier='plugin-workspace-formula'
                        ), lambda state: state.get('value') == '.empty',
        STEP_TIMEOUT, 'Ctrl+Tab did not restore the previous JSONPath formula')
    case.set_control('.n', identifier='plugin-workspace-formula')
    case.await_value('.n', identifier='plugin-workspace-formula')
    case.press_control(['运行', 'Run'], role='AXButton')
    wait_for(
        lambda: case.ask('control-value', identifier='plugin-workspace-output'),
        lambda state: state.get('value') == '900719925474099312345',
        STEP_TIMEOUT, 'JSONPath precision-safe output did not appear')
    case.wait_text_absent(
        'JavaScript would lose numeric precision. Use JSONPath for this document.'
    )
    case.note('modes', 'JavaScript/JSONPath/missing/empty/Ctrl+Tab')


def native_text_transform(case):
    case.launch()
    package = BUILD / 'native-examples' / 'dev.example.native-text-transform.awplugin'
    case.step('Import, review and approve native Text Transform package')
    open_plugin_review(case, 'native', package)
    case.wait_ocr_text([
        'Text Transform', 'dev.example.native-text-transform', '0.1.0',
        'a1b5fe4e4faaf8bc', 'core.text'
    ])
    approve_plugin_review(case)
    case.wait_ocr_text(['Text Transform'])
    receipts_path = case.data / 'native-packages' / 'receipts.json'
    wait_for(lambda: receipts_path.is_file(), bool, STEP_TIMEOUT,
             'Native package receipt was not written')
    receipts = json.loads(receipts_path.read_text(encoding='utf-8'))
    receipt = receipts.get('receipts',
                           {}).get('dev.example.native-text-transform', {})
    if not receipt.get('enabled'):
        raise ProductFailure(
            f'Native package receipt is not enabled: {receipt!r}')
    if not receipt.get('digest', '').startswith('a1b5fe4e4faaf8bc'):
        raise ProductFailure(f'Unexpected native package digest: {receipt!r}')

    case.step('Open Text Transform and verify uppercase/lowercase copy results')
    case.open_search_action('文本转换', ['运行', 'Run', '打开', 'Open'])
    wait_for(
        lambda: case.ask('control-value', identifier='plugin-workspace-input'),
        lambda state: state.get('present'), STEP_TIMEOUT,
        'Native Text Transform workspace did not open')
    case.set_control('Anywhere 测试', identifier='plugin-workspace-input')
    case.await_value('Anywhere 测试', identifier='plugin-workspace-input')
    case.press_control(['大写', 'UPPERCASE'], role='AXButton')
    case.press_control(['运行', 'Run'], role='AXButton')
    wait_for(
        lambda: case.ask('control-value', identifier='plugin-workspace-output'),
        lambda state: state.get('value') == 'ANYWHERE 测试', STEP_TIMEOUT,
        'Uppercase output mismatch')
    case.press_control(['复制结果', 'Copy result'], role='AXButton')
    wait_clipboard('ANYWHERE 测试', description='Uppercase copy result')
    case.press_control(['小写', 'lowercase'], role='AXButton')
    case.press_control(['运行', 'Run'], role='AXButton')
    wait_for(
        lambda: case.ask('control-value', identifier='plugin-workspace-output'),
        lambda state: state.get('value') == 'anywhere 测试', STEP_TIMEOUT,
        'Lowercase output mismatch')
    case.press_control(['复制结果', 'Copy result'], role='AXButton')
    wait_clipboard('anywhere 测试', description='Lowercase copy result')
    case.note('native_text_transform', 'uppercase/lowercase/copy verified')


def native_text_pad(case):
    case.launch()
    case.step('Open native Text Pad and verify ephemeral multi-draft flow')
    case.open_search_action('文本草稿', ['打开', 'Open'])
    wait_for(lambda: case.ask('control-value', identifier='text-pad-editor'),
             lambda state: state.get('present'), STEP_TIMEOUT,
             'Native Text Pad editor did not open')
    case.press_control(['示例', 'Sample'], role='AXButton')
    wait_for(lambda: case.ask('control-value', identifier='text-pad-editor'),
             lambda state: bool(state.get('value', '').strip()), STEP_TIMEOUT,
             'Text Pad sample did not populate editor')
    case.press_control(['复制', 'Copy'], role='AXButton')
    case.press_control(['新建草稿', 'New draft'], role='AXButton')
    wait_for(lambda: case.ask('control-value', identifier='text-pad-editor'),
             lambda state: state.get('value', '') == '', STEP_TIMEOUT,
             'New Text Pad draft tab did not clear active editor')
    case.press_control(['返回', 'Back'], role='AXButton')
    wait_for(lambda: case.ask('has-control', labels=['放弃', 'Discard']),
             lambda state: state.get('present'), STEP_TIMEOUT,
             'Text Pad discard confirmation did not appear')
    case.press_control(['放弃', 'Discard'], role='AXButton')
    wait_for(lambda: case.ask('control-value', identifier=INPUT_ID),
             lambda state: state.get('present'), STEP_TIMEOUT,
             'Did not return to Launcher after discarding Text Pad drafts')
    case.note('native_text_pad', 'sample/copy/new-draft/discard verified')


def web_package_cancel_and_approve(case):
    case.launch()
    package = BUILD / 'web-examples' / 'dev.example.quick-snippets.awplugin'
    digest = hashlib.sha256(b'anywhere-web-package-v1\0')
    with zipfile.ZipFile(package) as archive:
        for name in sorted(archive.namelist()):
            data = archive.read(name)
            path = name.encode('utf-8')
            digest.update(len(path).to_bytes(8, 'little') + path)
            digest.update(
                len(data).to_bytes(8, 'little') + hashlib.sha256(data).digest())
    expected = digest.hexdigest()
    case.step('Import Quick Snippets and cancel the review')
    open_plugin_review(case, 'web', package)
    case.wait_ocr_text([
        'Quick Snippets', 'dev.example.quick-snippets', '1.0.0', expected[:16]
    ])
    case.press_control(['取消', 'Cancel'], role='AXButton')
    wait_for(lambda: case.ask('has-control', labels=['导入', 'Import']),
             lambda state: state.get('present'), STEP_TIMEOUT,
             'Web tool manager did not return after cancel')
    if case.ask('ocr-window', labels=['Quick Snippets']).get('matches'):
        raise ProductFailure(
            'Cancelled Quick Snippets appeared in the installed list')
    receipts_path = case.data / 'web-packages' / 'receipts.json'
    if receipts_path.is_file():
        receipts = json.loads(receipts_path.read_text(encoding='utf-8'))
        entries = receipts.get('receipts', receipts)
        if 'dev.example.quick-snippets' in entries:
            raise ProductFailure('Cancelled package left a receipt')

    case.step('Import Quick Snippets again and approve it')
    case.press_control(['导入', 'Import'], role='AXButton')
    choose_panel_path(case, package)
    wait_for(
        lambda: case.ask('control-value',
                         labels=['批准并安装', 'Approve and install'],
                         role='AXButton'), lambda state: state.get('present'),
        STEP_TIMEOUT, 'Second review page did not appear')
    approve_plugin_review(case)
    case.wait_ocr_text(['Quick Snippets'])
    wait_for(lambda: receipts_path.is_file(), bool, STEP_TIMEOUT,
             'Web package receipt was not written')
    receipts = json.loads(receipts_path.read_text(encoding='utf-8'))
    receipt = receipts.get('receipts',
                           receipts).get('dev.example.quick-snippets', {})
    if not receipt.get('enabled'):
        raise ProductFailure(f'Web package receipt is not enabled: {receipt!r}')
    if receipt.get('digest') != expected:
        raise ProductFailure(f'Unexpected web package digest: {receipt!r}')
    case.note('web_package_receipt', receipt.get('digest'))


def file_search_entry(case):
    case.launch()
    case.step('Verify Launcher action entry does not implicitly scan files')
    case.open_search('文件搜索')
    wait_for(lambda: case.ask('has-control', labels=['搜索', 'Search']),
             lambda state: state.get('present'), STEP_TIMEOUT,
             'File Search action did not appear in Launcher')
    if case.ask('has-text', expected='plain.txt').get('present'):
        raise ProductFailure(
            'Global name search implicitly scanned fixture files')
    case.press_result(['搜索', 'Search'])
    wait_for(
        lambda: case.ask('control-value',
                         role='AXTextField',
                         labels=FILE_SEARCH_PLACEHOLDERS),
        lambda state: state.get('present'), STEP_TIMEOUT,
        'File Search page did not open')
    case.step('Return to Launcher and verify parent query retention')
    case.press_control(['返回', 'Back'], role='AXButton')
    wait_for(lambda: case.ask('control-value', identifier=INPUT_ID),
             lambda state: state.get('value') == '文件搜索', STEP_TIMEOUT,
             'Returning from File Search did not restore the parent query')
    case.note('parent_query', '文件搜索')


def file_search_scope(case):
    case.launch(seed_settings={'fileSearchEngine': 'direct_scan'})
    case.step('Verify unconfigured File Search does not scan files')
    open_file_search_page(case, 'plain')
    wait_file_count(case, 0)
    case.press_control(['返回', 'Back'], role='AXButton')
    root = ensure_phase1_fixtures() / 'files'
    authorize_search_root(case, root)
    outside = case.directory / 'outside' / 'outside-qa-file.txt'
    outside.parent.mkdir(parents=True, exist_ok=True)
    outside.write_text('outside authorized root\n', encoding='utf-8')

    open_file_search_page(case, 'anywhere-page')
    wait_file_count(case, 160)
    case.set_control('outside-qa-file',
                     role='AXTextField',
                     labels=FILE_SEARCH_PLACEHOLDERS)
    case.await_value('outside-qa-file',
                     role='AXTextField',
                     labels=FILE_SEARCH_PLACEHOLDERS)
    wait_file_count(case, 0)
    case.note('authorized_root_results', 160)
    case.note('outside_root_results', 0)


def file_search_queries(case):
    root = ensure_phase1_fixtures() / 'files'
    case.launch(
        seed_settings={
            'fileSearchEngine': 'direct_scan',
            'fileSearchIncludeHidden': False,
            'fileSearchExcludedNames': ['node_modules'],
        })
    authorize_search_root(case, root)
    open_file_search_page(case)

    checks = [
        ('z', 12, None),
        ('alpha beta', 1, 'multiword-alpha-beta.txt'),
        ('caseneedle', 1, 'CaseNeedle-Upper.txt'),
        ('punct-a+b', 1, 'punct-a+b(qa).txt'),
        ('中文', 2, '中文文档-qa.txt'),
        ('zhongwen', 2, '中文文档-qa.txt'),
        ('excluded-qa-needle', 0, None),
    ]
    for query, count, expected_name in checks:
        case.step(f'Query file names: {query!r}')
        case.set_control(query,
                         role='AXTextField',
                         labels=FILE_SEARCH_PLACEHOLDERS)
        case.await_value(query,
                         role='AXTextField',
                         labels=FILE_SEARCH_PLACEHOLDERS)
        wait_file_count(case, count)
        if expected_name:
            if expected_name == 'punct-a+b(qa).txt':
                wait_window_all(case, ['punct-a', 'qa', '.txt'])
            else:
                wait_window_text(case, expected_name)
        case.note('query_' + query, count)

    case.set_control('hidden-qa-needle',
                     role='AXTextField',
                     labels=FILE_SEARCH_PLACEHOLDERS)
    case.await_value('hidden-qa-needle',
                     role='AXTextField',
                     labels=FILE_SEARCH_PLACEHOLDERS)
    wait_file_count(case, 0)
    case.open_settings()
    case.open_settings_category(['搜索', 'Search'],
                                ['包含隐藏文件', 'Include hidden files'])
    case.set_checkbox(['包含隐藏文件', 'Include hidden files'], True)
    case.save_settings_if_present()
    wait_for(lambda: read_settings(case).get('fileSearchIncludeHidden') is True,
             bool, STEP_TIMEOUT,
             'Include hidden files setting was not persisted')
    close_settings(case)
    open_file_search_page(case, 'hidden-qa-needle')
    wait_file_count(case, 1)
    wait_window_text(case, '.hidden-qa-needle.txt')
    case.note('hidden_toggle', '0 -> 1')


def file_search_filters(case):
    root = ensure_phase1_fixtures() / 'files'
    case.launch(seed_settings={'fileSearchEngine': 'direct_scan'})
    authorize_search_root(case, root)
    open_file_search_page(case, 'ftqaz')
    wait_file_count(case, 9)
    sequence = [
        (8, ('文件', 'Files')),
        (1, ('文件夹', 'Folders')),
        (3, ('文档', 'Documents')),
        (1, ('PDF',)),
        (1, ('图片', 'Images')),
        (1, ('音频', 'Audio')),
        (1, ('视频', 'Video')),
        (1, ('压缩文件', 'Archives')),
        (1, ('代码', 'Code')),
        (9, ('所有类型', 'All types')),
    ]
    for expected_count, next_labels in sequence:
        case.key(48)
        wait_for(lambda labels=next_labels: case.ask('has-control',
                                                     labels=list(labels)),
                 lambda state: state.get('present'),
                 STEP_TIMEOUT,
                 f'File filter did not advance to {next_labels!r}')
        wait_file_count(case, expected_count)
        if case.control(
                role='AXTextField',
                labels=FILE_SEARCH_PLACEHOLDERS).get('value') != 'ftqaz':
            raise ProductFailure(
                'File search query was not preserved on filter')
    case.note(
        'filter_sequence',
        'all/files/folders/documents/pdf/images/audio/video/archives/code/all')


def default_data_directory():
    return Path.home() / 'Library' / 'Application Support' / 'Anywhere'


def file_snapshot(root):
    if not root.exists():
        return []
    entries = []
    for path in sorted(root.rglob('*')):
        if not path.is_file():
            continue
        try:
            stat = path.stat()
        except OSError:
            continue
        entries.append(
            (str(path.relative_to(root)), stat.st_size, stat.st_mtime_ns))
    return entries


def isolated_storage(case):
    default_dir = default_data_directory()
    before = file_snapshot(default_dir)
    case.launch()
    case.step(
        'Exercise search, settings and native package import in isolation')
    case.open_search('JSON Workspace')
    wait_for(lambda: case.ask('has-control', labels=['运行', 'Run']),
             lambda state: state.get('present'), STEP_TIMEOUT,
             'Launcher search did not produce the JSON Workspace action')
    case.open_settings()
    case.open_settings_category(['搜索', 'Search'], ['文件搜索', 'File Search'])
    close_settings(case)
    package = BUILD / 'native-examples' / 'dev.example.native-text-transform.awplugin'
    open_plugin_review(case, 'native', package)
    case.wait_ocr_text(['Text Transform', 'dev.example.native-text-transform'])
    approve_plugin_review(case)
    receipts = case.data / 'native-packages' / 'receipts.json'
    wait_for(lambda: receipts.is_file(), bool, STEP_TIMEOUT,
             'Isolated native package receipt was not created')
    case.stop()
    after = file_snapshot(default_dir)
    if before != after:
        raise ProductFailure(
            'Default personal data directory changed during an isolated run')
    if not (case.data / 'usage.sqlite3').is_file():
        raise ProductFailure('Isolated usage database was not created')
    case.note('default_data_unchanged', True)
    case.note('isolated_data_files',
              len([p for p in case.data.rglob('*') if p.is_file()]))


def escape_layers(case):
    case.launch()
    case.open_search('文件搜索')
    wait_for(lambda: case.ask('has-control', labels=['搜索', 'Search']),
             lambda state: state.get('present'), STEP_TIMEOUT,
             'Launcher search result did not appear')
    case.step('Launcher query Escape clears input before hiding window')
    case.key(KEY_ESCAPE)
    wait_for(lambda: case.ask('read-input', identifier=INPUT_ID, expected=''),
             lambda state: state.get('present') and state.get('matches'),
             STEP_TIMEOUT, 'First Escape did not clear the launcher query')
    case.key(KEY_ESCAPE)
    wait_for(lambda: case.ask('read-input', identifier=INPUT_ID, expected=''),
             lambda state: not state.get('present'), STEP_TIMEOUT,
             'Second Escape did not hide the launcher')
    case.step('Tool page Escape clears query then returns to parent Launcher')
    case.show_launcher()
    case.open_search('文件搜索')
    case.press_result(['搜索', 'Search'])
    wait_for(
        lambda: case.ask('control-value',
                         role='AXTextField',
                         labels=FILE_SEARCH_PLACEHOLDERS),
        lambda state: state.get('present'), STEP_TIMEOUT,
        'File Search page did not open')
    case.set_control('plain',
                     role='AXTextField',
                     labels=FILE_SEARCH_PLACEHOLDERS)
    case.await_value('plain',
                     role='AXTextField',
                     labels=FILE_SEARCH_PLACEHOLDERS)
    case.key(KEY_ESCAPE)
    case.await_value('', role='AXTextField', labels=FILE_SEARCH_PLACEHOLDERS)
    case.key(KEY_ESCAPE)
    wait_for(
        lambda: case.ask('read-input', identifier=INPUT_ID, expected='文件搜索'),
        lambda state: state.get('present') and state.get('matches'),
        STEP_TIMEOUT,
        'Second tool-page Escape did not restore the parent Launcher query')
    case.note('escape_layers', 'launcher clear/hide; tool clear/back')


def context_marker_privacy(case):
    marker = 'qa-ctx008-private-9f3a7c2e'
    case.launch()
    case.step('Search and configure with a marker then scan persisted files')
    case.open_search(marker)
    wait_for(
        lambda: case.ask('read-input', identifier=INPUT_ID, expected=marker),
        lambda state: state.get('present') and state.get('matches'),
        STEP_TIMEOUT, 'Marker query was not applied')
    case.open_settings()
    case.open_settings_category(['搜索', 'Search'], ['文件搜索', 'File Search'])
    close_settings(case)
    set_clipboard_text(marker)
    time.sleep(0.3)
    case.stop()
    files = [path for path in case.data.rglob('*') if path.is_file()]
    files += [
        path for path in case.directory.glob('app*.log') if path.is_file()
    ]
    leaks = [
        str(path.relative_to(case.directory))
        for path in files
        if marker.encode('utf-8') in path.read_bytes()
    ]
    if leaks:
        raise ProductFailure(
            f'Unique marker leaked into persisted files: {leaks}')
    case.note('scanned_files', len(files))
    case.note('marker_leaks', 0)


def context_capture_settings(case):
    case.launch()
    case.open_settings()
    case.open_settings_category(['上下文', 'Context'],
                                ['访达选中项', 'Finder selection'])
    mappings = [
        (['访达选中项', 'Finder selection'], 'captureFinderSelection'),
        (['选中文本', 'Selected text'], 'captureSelectedText'),
        (['浏览器当前页面', 'Browser current page'], 'captureBrowserCurrentPage'),
    ]
    case.step('Toggle context capture sources off and back on with persistence')
    for labels, key in mappings:
        if case.control(labels=labels, role='AXCheckBox').get('value') != '1':
            raise ProductFailure(f'Context default is not on: {labels!r}')
        case.set_checkbox(labels, False)
        wait_for(lambda key=key: read_settings(case).get(key),
                 lambda value: value is False,
                 STEP_TIMEOUT,
                 f'{key} did not persist as false')
    for labels, key in mappings:
        case.set_checkbox(labels, True)
        wait_for(lambda key=key: read_settings(case).get(key),
                 lambda value: value is True,
                 STEP_TIMEOUT,
                 f'{key} did not persist as true')
    case.note('context_toggles',
              'finderselection/selectedtext/browser false->true persisted')


def url_scheme_safety(case):
    case.launch()
    case.step('Confirm valid HTTP URL exposes the browser action as control')
    case.open_search('https://example.com/qa')
    wait_for(
        lambda: folded_ocr(window_ocr_text(case)), lambda text:
        ('在默认浏览器中打开' in text or 'openindefaultbrowser' in text), STEP_TIMEOUT,
        'Valid HTTP URL did not render the default-browser action')
    dangerous = [
        'javascript:alert(1)',
        'data:text/html,<script>alert(1)</script>',
        'file:///etc/passwd',
        'mailto:qa@example.com',
        'example.com',
        'https://example.com/a b',
    ]
    for query in dangerous:
        case.step(f'Dangerous input stays inert: {query!r}')
        case.set_launcher_query(query)
        time.sleep(0.4)
        for labels in (['在默认浏览器中打开',
                        'Open in Default Browser'], ['复制网址', 'Copy URL']):
            if case.ask('has-control', labels=labels).get('present'):
                raise ProductFailure(
                    f'Dangerous query produced external action: {query!r}')
        text = folded_ocr(window_ocr_text(case))
        for forbidden in ('在默认浏览器中打开', 'openindefaultbrowser', '复制网址',
                          'copyurl'):
            if folded_ocr(forbidden) in text:
                raise ProductFailure(
                    f'Dangerous query rendered browser action: {query!r}')
    case.note('dangerous_inputs', len(dangerous))


def clipboard_dedupe_refresh(case):
    case.launch()
    case.step('Enable recording and verify payload dedupe and newest order')
    enable_clipboard_recording(case)
    database = case.data / 'clipboard-history.sqlite3'
    alpha = 'QA clip alpha 4'
    beta = 'QA clip beta 4'
    upper = 'QA CLIP ALPHA 4'
    set_clipboard_text(alpha)
    wait_clipboard_item_count(case, 1)
    set_clipboard_text(beta)
    wait_clipboard_item_count(case, 2)
    set_clipboard_text(alpha)
    wait_for(
        lambda: sqlite_rows(
            database,
            'SELECT summary FROM clipboard_items ORDER BY sequence DESC'),
        lambda rows: rows == [(alpha,), (beta,)], STEP_TIMEOUT,
        'Duplicate copy did not dedupe and move the entry to newest')
    wait_clipboard_item_count(case, 2)
    set_clipboard_text(upper)
    wait_clipboard_item_count(case, 3)
    wait_for(
        lambda: sqlite_rows(
            database,
            'SELECT summary FROM clipboard_items ORDER BY sequence DESC'),
        lambda rows: rows == [(upper,), (alpha,), (beta,)], STEP_TIMEOUT,
        'Case-sensitive payload handling mismatched')
    case.step('Search history and verify rapid query changes and clear')
    open_clipboard_history_page(case)
    case.wait_text(upper)
    case.set_control('alpha',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    case.await_value('alpha',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    case.wait_text(upper)
    case.wait_text(alpha)
    case.wait_text_absent(beta)
    case.set_control('beta',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    case.await_value('beta',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    case.wait_text(beta)
    case.wait_text_absent(alpha)
    case.set_control('zzz-no-such-entry',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    case.await_value('zzz-no-such-entry',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    wait_for(lambda: folded_ocr(window_ocr_text(case)), lambda text:
             ('没有匹配的记录' in text or 'nomatchingentries' in text), STEP_TIMEOUT,
             'Empty clipboard search did not show the empty state')
    case.set_control('',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    case.await_value('',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    case.wait_text(beta)
    case.note('dedupe', 'exact duplicate deduped; case variant distinct')


def clipboard_delete_confirmation(case):
    case.launch()
    enable_clipboard_recording(case)
    for count, text in enumerate(['qa delete alpha', 'qa delete beta'], 1):
        set_clipboard_text(text)
        wait_clipboard_item_count(case, count)
    open_clipboard_history_page(case)
    case.step('Bare Backspace and Delete edit the query without deleting rows')
    case.set_control('beta',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    case.await_value('beta',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    case.key(KEY_END)
    case.key(KEY_BACKSPACE)
    case.await_value('bet',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    case.key(KEY_LEFT)
    case.key(KEY_FORWARD_DELETE)
    case.await_value('be',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    if clipboard_item_count(case) != 2:
        raise ProductFailure('Bare delete key changed clipboard history')
    case.step(
        'Delete confirmation cancel keeps data and confirm deletes target')
    case.set_control('beta',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    case.await_value('beta',
                     role='AXTextField',
                     labels=CLIPBOARD_SEARCH_PLACEHOLDERS)
    case.key(KEY_DOWN)
    time.sleep(0.2)
    case.key(KEY_K, CMD)
    wait_for(lambda: folded_ocr(window_ocr_text(case)), lambda text:
             ('删除此记录' in text or 'deleteentry' in text), STEP_TIMEOUT,
             'Clipboard action menu did not open')
    case.key(KEY_DOWN)
    case.key(KEY_DOWN)
    case.key(KEY_RETURN)
    wait_for(lambda: folded_ocr(window_ocr_text(case)), lambda text:
             ('删除这条历史记录' in text or 'removethisentry' in text), STEP_TIMEOUT,
             'Delete confirmation dialog did not appear')
    if 'qadeletebeta' not in folded_ocr(window_ocr_text(case)):
        raise ProductFailure('Delete confirmation did not show target summary')
    case.press_control(['取消', 'Cancel'], role='AXButton')
    wait_ocr_absent(case, ['删除这条历史记录', 'Remove this entry'])
    if clipboard_item_count(case) != 2:
        raise ProductFailure('Cancel deletion changed clipboard history')
    rows = sqlite_rows(
        case.data / 'clipboard-history.sqlite3',
        'SELECT summary FROM clipboard_items ORDER BY sequence DESC')
    if 'qa delete beta' not in [row[0] for row in rows]:
        raise ProductFailure('Cancel deletion removed the target entry')

    case.key(KEY_DOWN)
    case.key(KEY_K, CMD)
    wait_for(lambda: folded_ocr(window_ocr_text(case)), lambda text:
             ('删除此记录' in text or 'deleteentry' in text), STEP_TIMEOUT,
             'Clipboard action menu did not reopen')
    case.key(KEY_DOWN)
    case.key(KEY_DOWN)
    case.key(KEY_RETURN)
    wait_for(lambda: folded_ocr(window_ocr_text(case)), lambda text:
             ('删除这条历史记录' in text or 'removethisentry' in text), STEP_TIMEOUT,
             'Delete confirmation dialog did not reopen')
    case.press_control(['删除此记录', 'Delete Entry'], role='AXButton')
    wait_clipboard_item_count(case, 1)
    rows = sqlite_rows(case.data / 'clipboard-history.sqlite3',
                       'SELECT summary FROM clipboard_items')
    if rows != [('qa delete alpha',)]:
        raise ProductFailure(
            f'Confirmed deletion removed the wrong entry: {rows!r}')
    case.note('delete_flow',
              'bare delete safe; cancel kept; confirm removed beta')


def clipboard_persistence_privacy(case):
    case.launch()
    enable_clipboard_recording(case)
    marker = 'QA clip007 persisted marker 7c1e'
    set_clipboard_text(marker)
    wait_clipboard_item_count(case, 1)
    case.step('Restart and verify persisted history without marker leakage')
    case.relaunch()
    wait_clipboard_item_count(case, 1)
    database = case.data / 'clipboard-history.sqlite3'
    rows = sqlite_rows(database, 'SELECT summary FROM clipboard_items')
    if rows != [(marker,)]:
        raise ProductFailure(f'Clipboard history did not persist: {rows!r}')
    open_clipboard_history_page(case)
    case.wait_text(marker)
    if clipboard_text() != marker:
        raise ProductFailure('Clipboard history changed the system clipboard')
    case.stop()
    allowed = {
        database,
        database.with_name(database.name + '-wal'),
        database.with_name(database.name + '-shm'),
    }
    files = [path for path in case.data.rglob('*') if path.is_file()]
    files += [
        path for path in case.directory.glob('app*.log') if path.is_file()
    ]
    leaks = [
        str(path.relative_to(case.directory))
        for path in files
        if path not in allowed and marker.encode('utf-8') in path.read_bytes()
    ]
    if leaks:
        raise ProductFailure(f'Clipboard marker leaked into: {leaks}')
    case.note('persisted_items', 1)
    case.note('marker_leaks_outside_history', 0)


def file_search_pagination(case):
    root = ensure_phase1_fixtures() / 'files'
    case.launch(seed_settings={'fileSearchEngine': 'direct_scan'})
    authorize_search_root(case, root)
    open_file_search_page(case, 'anywhere-page')
    wait_file_count(case, 160)
    case.step('Scroll through paged file results to the final fixture')
    needle = folded_ocr('anywhere-page-159')
    for attempt in range(20):
        if needle in folded_ocr(window_ocr_text(case)):
            break
        case.ask('scroll', delta=-1500)
        time.sleep(0.2)
    wait_for(lambda: folded_ocr(window_ocr_text(case)),
             lambda text: needle in text, STEP_TIMEOUT,
             'Scrolling did not reach anywhere-page-159.txt')
    case.key(KEY_PAGE_UP)
    case.key(KEY_PAGE_DOWN)
    wait_file_count(case, 160)
    if case.control(
            role='AXTextField',
            labels=FILE_SEARCH_PLACEHOLDERS).get('value') != 'anywhere-page':
        raise ProductFailure('Paging changed the file search query')
    case.step('Change query and verify old page rows do not leak into results')
    case.set_control('z-query-unique',
                     role='AXTextField',
                     labels=FILE_SEARCH_PLACEHOLDERS)
    case.await_value('z-query-unique',
                     role='AXTextField',
                     labels=FILE_SEARCH_PLACEHOLDERS)
    wait_file_count(case, 1)
    wait_window_text(case, 'z-query-unique.txt')
    wait_window_text_absent(case, 'anywhere-page-159')
    case.note('pagination', 'scrolled 0..159; new query excluded old rows')


SCENARIOS = {
    'ENV-001': ('bundle launch and isolated storage', verify_identity),
    'ENV-002':
        ('cold status menu launch and visible keyboard input', status_search),
    'ENV-003': ('invalid data directory overrides are rejected',
                invalid_data_override),
    'ENV-004':
        ('second open reuses the existing single instance', single_instance),
    'ENV-007': ('status menu quit exits cleanly and keeps SQLite healthy',
                quit_cleanup),
    'LCH-003': ('single global hotkey wake and keyboard input', global_hotkey),
    'LCH-008': ('zero-result query does not revive a stale selection',
                launcher_zero_result),
    'SET-001': ('navigate all seven categories and verify page content',
                settings_categories),
    'SET-002': ('fresh data directory exposes documented default settings',
                settings_defaults),
    'CLIP-001':
        ('clipboard history stays off until enabled and does not backfill',
         clipboard_default_and_enable),
    'CLIP-003': ('clipboard history search selects and copies the right entry',
                 clipboard_history_search_copy),
    'NATIVE-002': ('JSON Workspace copy actions preserve token text',
                   native_json_copy_actions),
    'NATIVE-003':
        ('JSON Workspace modes, missing/empty and Ctrl+Tab', native_json_modes),
    'NATIVE-006':
        ('native Text Transform import, uppercase, lowercase and copy',
         native_text_transform),
    'NATIVE-007':
        ('native Text Pad sample, multi-draft tab and discard confirmation',
         native_text_pad),
    'PKG-002': ('Quick Snippets review cancel then approve',
                web_package_cancel_and_approve),
    'FILE-001': ('File Search entry, no implicit scan and parent query return',
                 file_search_entry),
    'FILE-002': ('File Search disabled until authorized and scoped to root',
                 file_search_scope),
    'FILE-004':
        ('File Search query normalization, hidden and exclusion controls',
         file_search_queries),
    'FILE-005': ('File Search type filters cycle with stable query and counts',
                 file_search_filters),
    'FILE-007': ('File Search pagination loads 160 rows without stale results',
                 file_search_pagination),
    'ENV-006': ('isolated data run leaves default personal directory untouched',
                isolated_storage),
    'LCH-006': ('Escape layers clear launcher query and tool page correctly',
                escape_layers),
    'CTX-008': ('unique query marker does not leak into logs or stores',
                context_marker_privacy),
    'SET-007': ('context capture sources toggle off and on with persistence',
                context_capture_settings),
    'ACT-002': ('dangerous URL schemes do not expose external-open actions',
                url_scheme_safety),
    'CLIP-004': ('clipboard duplicate payloads dedupe and queries refresh',
                 clipboard_dedupe_refresh),
    'CLIP-005': (
        'clipboard bare delete edits query and delete confirmation binds target',
        clipboard_delete_confirmation),
    'CLIP-007':
        ('clipboard history persists across restart without marker leakage',
         clipboard_persistence_privacy),
}
UI_REQUIREMENTS = {
    'ENV-002':
        ('accessibility', 'screen_capture', 'post_events', 'ascii_layout'),
    'LCH-003':
        ('accessibility', 'screen_capture', 'post_events', 'ascii_layout'),
    'SET-001': ('accessibility',),
    'ENV-004': ('accessibility',),
    'ENV-007': ('accessibility', 'post_events'),
    'LCH-008': ('accessibility', 'post_events'),
    'SET-002': ('accessibility', 'post_events'),
    'CLIP-001': ('accessibility', 'post_events'),
    'CLIP-003': ('accessibility', 'post_events'),
    'CLIP-004': ('accessibility', 'screen_capture', 'post_events'),
    'CLIP-005': ('accessibility', 'screen_capture', 'post_events'),
    'CLIP-007': ('accessibility', 'post_events'),
    'NATIVE-002': ('accessibility', 'post_events'),
    'NATIVE-003': ('accessibility', 'post_events'),
    'NATIVE-006': ('accessibility', 'screen_capture', 'post_events'),
    'NATIVE-007': ('accessibility', 'post_events'),
    'PKG-002': ('accessibility', 'screen_capture', 'post_events'),
    'FILE-001': ('accessibility', 'post_events'),
    'FILE-002': ('accessibility', 'screen_capture', 'post_events'),
    'FILE-004': ('accessibility', 'screen_capture', 'post_events'),
    'FILE-005': ('accessibility', 'screen_capture', 'post_events'),
    'FILE-007': ('accessibility', 'screen_capture', 'post_events'),
    'ENV-006': ('accessibility', 'screen_capture', 'post_events'),
    'LCH-006': ('accessibility', 'post_events'),
    'CTX-008': ('accessibility', 'post_events'),
    'SET-007': ('accessibility', 'post_events'),
    'ACT-002': ('accessibility', 'screen_capture', 'post_events'),
}


def entries(selected=None):
    if selected:
        unknown = set(selected) - SCENARIOS.keys()
        if unknown:
            raise ValueError(f'Unknown case IDs: {sorted(unknown)}')
    for case_id, (title, _) in SCENARIOS.items():
        if not selected or case_id in selected:
            yield {'id': case_id, 'scenario': title, 'status': 'Pending'}


def run_case(native, identity, run_dir, result):
    directory = run_dir / result['id']
    directory.mkdir()
    case = MacCase(native, identity, directory, result)
    try:
        SCENARIOS[result['id']][1](case)
    except ProductFailure as error:
        result.update(status='Fail', reason=str(error))
    except (Blocked, OSError, sqlite3.Error) as error:
        result.update(status='Blocked', reason=str(error))
    except Exception as error:
        result.update(status='Blocked',
                      reason=f'Runner error: {type(error).__name__}: {error}')
    else:
        result['status'] = 'Pass'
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


def ready_cases(results, facts):
    available = []
    for case in results:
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
    results = list(entries(args.case))
    BUILD.mkdir(exist_ok=True)
    run_dir = Path(tempfile.mkdtemp(prefix='desktop-acceptance-',
                                    dir=BUILD)).resolve()
    print(f'Report: {run_dir / "report.json"}', flush=True)
    print(f'Markdown: {run_dir / "report.md"}', flush=True)
    report = {
        'platform':
            'macos',
        'host':
            platform.platform(),
        'run_id':
            run_dir.name,
        'scope':
            'all_scripted' if args.all else 'selected_scripted',
        'started_at':
            datetime.now(timezone.utc).isoformat(),
        'checkout_head':
            PACKAGE_MANIFEST['commit'] if PACKAGED else git_output(
                'rev-parse', 'HEAD'),
        'checkout_status':
            'test-package' if PACKAGED else git_output(
                'status', '--porcelain=v1', '--untracked-files=all'),
        'input_method':
            'CoreGraphics and Accessibility',
        'cases':
            results,
    }
    if PACKAGED:
        report['test_package'] = PACKAGE_MANIFEST
    try:
        with desktop_lock():
            native = NativeBridge(run_dir)
            original_clipboard = None
            original_input = None
            try:
                original_clipboard = clipboard_bytes()
                original_input = native.ask('input-source').get('id', '')
                environment = {
                    'input_source_before': original_input,
                    'clipboard_backed_up': True,
                }
                report['environment'] = environment
                if original_input and original_input not in (
                        'com.apple.keylayout.ABC', 'com.apple.keylayout.US'):
                    environment['ascii_input_switched'] = bool(
                        native.ask(
                            'select-input-source',
                            expected='com.apple.keylayout.ABC').get('selected'))
                try:
                    available = ready_cases(results, preflight(native, report))
                    if available:
                        identity = prepare_bundle(args, run_dir, report)
                        run_available(native, identity, run_dir, report,
                                      available)
                finally:
                    try:
                        set_clipboard_bytes(original_clipboard)
                        environment['clipboard_restored'] = True
                    except (OSError, subprocess.SubprocessError) as error:
                        environment['clipboard_restore_error'] = str(error)
                    if original_input:
                        try:
                            environment['input_source_restored'] = bool(
                                native.ask(
                                    'select-input-source',
                                    expected=original_input).get('selected'))
                        except Blocked as error:
                            environment['input_restore_error'] = str(error)
            finally:
                native.close()
    except (Blocked, OSError, ValueError, KeyError,
            subprocess.SubprocessError) as error:
        report['blocked_reason'] = str(error)
        for case in results:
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
        report['finished_at'] = datetime.now(timezone.utc).isoformat()
        json_write(run_dir / 'report.json', report)
        write_markdown_report(run_dir / 'report.md', report)
        counts = report['status_counts']
        print('Pass: {}, Fail: {}, Blocked: {}, Pending: {}'.format(
            counts.get('Pass', 0), counts.get('Fail', 0),
            counts.get('Blocked', 0), counts.get('Pending', 0)),
              flush=True)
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
    subcommands.add_parser('list', help='Print the current case inventory')
    execute = subcommands.add_parser(
        'run', help='Run scripted cases and write a report')
    subcommands.add_parser(
        'doctor', help='Check macOS prerequisites without launching Anywhere')
    scope = execute.add_mutually_exclusive_group(required=True)
    scope.add_argument('--case',
                       action='append',
                       help='Case ID, repeat to select several')
    scope.add_argument('--all',
                       action='store_true',
                       help='Run all implemented macOS scenarios')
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
            print(json.dumps(list(entries()), ensure_ascii=False, indent=2))
            return 0
        if args.action == 'doctor':
            return doctor()
        return run(args)
    except (Blocked, OSError, ValueError) as error:
        print(str(error), file=sys.stderr)
        return 2


if __name__ == '__main__':
    sys.exit(main())
