#!/usr/bin/env python3
"""Capture every reachable UI page of the current Anywhere macOS build.

The run copies the app into an isolated directory, seeds synthetic state, drives
the UI through Accessibility and keyboard navigation, and saves Retina PNGs
plus a manifest. Existing Anywhere processes and the personal data directory
are left untouched.
"""

import argparse
from collections import Counter
from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import sqlite3
import struct
import subprocess
import sys
import tempfile
import time
import zlib

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BUILD = ROOT / 'build'
sys.path.insert(0, str(ROOT / 'scripts/desktop-acceptance'))
import run as desktop  # noqa: E402

KEY_TAB = 48
KEY_RIGHT = 124
NAVIGATION_LABELS = [
    '全局搜索 / 当前应用', 'Universal Search / Current App', 'Search / Current App'
]
IMPORT_LABELS = ['导入', 'Import']
ASCII_INPUT_SOURCES = {
    'com.apple.keylayout.ABC',
    'com.apple.keylayout.US',
}
SETTINGS_IDS = (
    ('general', '10-settings-general'),
    ('shortcuts', '11-settings-shortcuts'),
    ('context', '12-settings-context'),
    ('search', '13-settings-search'),
    ('clipboard', '14-settings-clipboard'),
    ('app-history', '15-settings-app-history'),
    ('features', '16-settings-features'),
)
EXPECTED_SCREENS = (
    'Launcher',
    'Status Menu',
    'Settings',
    'FileSearch',
    'Clipboard',
    'ClipboardShelf',
    'ApplicationHistory',
    'BrowserWorkbench',
    'PluginWorkspace',
    'TextPad',
    'WebPackages',
    'WebList',
    'Tasks',
)


class CaptureFailure(Exception):
    """A UI capture could not be completed."""


class Reporter:

    def __init__(self, output_dir: Path):
        self.log_path = output_dir / 'capture.log'
        self.log_path.parent.mkdir(parents=True, exist_ok=True)
        self.log_path.write_text('', encoding='utf-8')

    def line(self, message: str):
        stamp = datetime.now().strftime('%H:%M:%S')
        rendered = f'[{stamp}] {message}'
        print(rendered, flush=True)
        with self.log_path.open('a', encoding='utf-8') as file:
            file.write(rendered + '\n')


@dataclass
class StatePaths:
    root: Path
    home: Path
    data: Path
    plugins: Path
    fixtures: Path


def iso_now() -> str:
    return datetime.now(timezone.utc).isoformat()


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open('rb') as file:
        for chunk in iter(lambda: file.read(1024 * 1024), b''):
            digest.update(chunk)
    return digest.hexdigest()


def png_dimensions(path: Path) -> tuple[int, int]:
    with path.open('rb') as file:
        header = file.read(24)
    if header[:8] != b'\x89PNG\r\n\x1a\n' or header[12:16] != b'IHDR':
        raise CaptureFailure(f'Not a valid PNG: {path}')
    return struct.unpack('>II', header[16:24])


def write_json(path: Path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + '\n',
                    encoding='utf-8')


def snapshot_tree(root: Path):
    if not root.exists():
        return []
    entries = []
    for path in sorted(root.rglob('*')):
        if not path.is_file():
            continue
        try:
            info = path.stat()
        except OSError:
            continue
        entries.append(
            (str(path.relative_to(root)), info.st_size, info.st_mtime_ns))
    return entries


def make_png(width: int, height: int) -> bytes:
    rows = bytearray()
    for y in range(height):
        rows.append(0)
        for x in range(width):
            red = 42 + int(150 * x / max(1, width - 1))
            green = 112 + int(92 * (1 - y / max(1, height - 1)))
            blue = 190 + int(52 * (1 - y / max(1, height - 1)))
            rows.extend((min(255, red), min(255, green), min(255, blue)))

    def chunk(tag: bytes, payload: bytes) -> bytes:
        return (struct.pack('>I', len(payload)) + tag + payload +
                struct.pack('>I',
                            zlib.crc32(tag + payload) & 0xFFFFFFFF))

    header = struct.pack('>IIBBBBB', width, height, 8, 2, 0, 0, 0)
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', header) +
            chunk(b'IDAT', zlib.compress(bytes(rows), 6)) + chunk(b'IEND', b''))


def create_clipboard_db(path: Path):
    path.parent.mkdir(parents=True, exist_ok=True)
    connection = sqlite3.connect(path)
    try:
        connection.executescript("""
            PRAGMA user_version=6;
            CREATE TABLE clipboard_settings(
                id INTEGER PRIMARY KEY CHECK(id=1),
                recording INTEGER NOT NULL CHECK(recording IN(0,1))
            );
            INSERT INTO clipboard_settings VALUES(1,1);
            CREATE TABLE clipboard_items(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                fingerprint BLOB NOT NULL UNIQUE,
                search_text TEXT NOT NULL,
                summary TEXT NOT NULL,
                kind TEXT NOT NULL,
                copied_at_ms INTEGER NOT NULL,
                sequence INTEGER NOT NULL,
                byte_count INTEGER NOT NULL,
                stored_bytes INTEGER NOT NULL
            );
            CREATE INDEX clipboard_recent ON clipboard_items(sequence DESC);
            CREATE TABLE clipboard_formats(
                item_id INTEGER NOT NULL REFERENCES clipboard_items(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                data BLOB NOT NULL,
                PRIMARY KEY(item_id,name)
            );
            CREATE TABLE clipboard_policy(
                id INTEGER PRIMARY KEY CHECK(id=1),
                paused_until_ms INTEGER,
                retention_days INTEGER NOT NULL CHECK(retention_days IN(0,1,7,30,90))
            );
            INSERT INTO clipboard_policy VALUES(1,NULL,0);
            CREATE VIRTUAL TABLE clipboard_items_fts USING fts5(
                search_text,
                content='clipboard_items',
                content_rowid='id',
                tokenize='trigram'
            );
            CREATE TRIGGER clipboard_items_fts_ai AFTER INSERT ON clipboard_items BEGIN
                INSERT INTO clipboard_items_fts(rowid, search_text) VALUES (new.id, new.search_text);
            END;
            CREATE TRIGGER clipboard_items_fts_ad AFTER DELETE ON clipboard_items BEGIN
                INSERT INTO clipboard_items_fts(clipboard_items_fts, rowid, search_text)
                VALUES ('delete', old.id, old.search_text);
            END;
            CREATE TRIGGER clipboard_items_fts_au AFTER UPDATE OF search_text ON clipboard_items BEGIN
                INSERT INTO clipboard_items_fts(clipboard_items_fts, rowid, search_text)
                VALUES ('delete', old.id, old.search_text);
                INSERT INTO clipboard_items_fts(rowid, search_text) VALUES (new.id, new.search_text);
            END;
        """)
        formats = [
            ('npm run build -- --mode production',
             [('text/plain;charset=utf-8',
               b'npm run build -- --mode production')]),
            ('https://example.com/design-system',
             [('text/plain;charset=utf-8', b'https://example.com/design-system')
             ]),
            ('#3B82F6', [('text/plain;charset=utf-8', b'#3B82F6')]),
            ('{"users":[{"name":"Ada"},{"name":"林"}]}',
             [('text/plain;charset=utf-8',
               '{"users":[{"name":"Ada"},{"name":"林"}]}'.encode())]),
            ('Image', [('public.png', make_png(640, 360))]),
        ]
        now_ms = int(time.time() * 1000)
        for index, (summary_hint, entries) in enumerate(formats, start=1):
            payloads = [(name, data) for name, data in entries]
            names = ' '.join(name for name, _ in payloads)
            has_image = any(name == 'public.png' for name, _ in payloads)
            text = next((data.decode()
                         for name, data in payloads
                         if name == 'text/plain;charset=utf-8'), None)
            if has_image and text is None:
                kind = 'image'
                summary = 'Image'
                search = f'image\n{names}\nimage'.lower()
            elif text is not None:
                single_url = (text.strip().startswith(
                    ('http://', 'https://')) and
                              not any(char.isspace() for char in text.strip()))
                kind = 'link' if single_url else 'text'
                cleaned = ''.join(
                    ' ' if ord(char) < 32 else char for char in text)
                summary = cleaned[:120]
                search = f'{text}\n{names}\n{kind}'.lower()
                if not search.isascii():
                    search = search.lower()
            else:
                kind = 'binary'
                summary = summary_hint
                search = f'{summary}\n{names}\n{kind}'.lower()
            fingerprint = hashlib.sha256()
            for name, data in sorted(payloads):
                fingerprint.update(len(name).to_bytes(8, 'little'))
                fingerprint.update(name.encode())
                fingerprint.update(len(data).to_bytes(8, 'little'))
                fingerprint.update(data)
            byte_count = sum(len(data) for _, data in payloads)
            stored_bytes = byte_count + len(summary) + len(search) + sum(
                len(name) for name, _ in payloads)
            cursor = connection.execute(
                """INSERT INTO clipboard_items(
                    fingerprint, search_text, summary, kind, copied_at_ms,
                    sequence, byte_count, stored_bytes) VALUES(?,?,?,?,?,?,?,?)""",
                (fingerprint.digest(), search, summary, kind, now_ms -
                 (len(formats) - index) * 60000, index, byte_count,
                 stored_bytes))
            item_id = cursor.lastrowid
            for name, data in payloads:
                connection.execute(
                    'INSERT INTO clipboard_formats VALUES(?,?,?)',
                    (item_id, name, data))
        connection.commit()
    finally:
        connection.close()


def write_synthetic_history(home: Path, projects: Path, vaults: Path):

    def write(path: Path, content: str):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding='utf-8')

    for name in ('atlas-api', 'orbit-dashboard', 'pulse-mobile'):
        project = projects / name
        project.mkdir(parents=True, exist_ok=True)
        write(project / 'README.md',
              f'# {name}\n\nSynthetic UI capture project.\n')
    write(projects / 'atlas-api/Cargo.toml',
          '[package]\nname = "atlas-api"\nversion = "0.4.0"\n')
    write(projects / 'atlas-api/src/main.rs',
          'fn main() { println!("atlas"); }\n')
    write(
        projects / 'orbit-dashboard/package.json',
        '{"name":"orbit-dashboard","private":true,"scripts":{"dev":"vite","build":"vite build"}}\n'
    )
    write(projects / 'orbit-dashboard/src/App.tsx',
          'export default function App() { return null; }\n')

    for name, files in {
            'product-notes': [
                'Product Roadmap.md', 'Architecture.md', 'Release Checklist.md'
            ],
            'personal-notes': ['Reading List.md', 'Weekly Plan.md'],
            'design-library': ['Foundations.md', 'Components.md'],
    }.items():
        vault = vaults / name
        vault.mkdir(parents=True, exist_ok=True)
        for file_name in files:
            write(vault / file_name,
                  f'# {file_name[:-3]}\n\nSynthetic vault note.\n')

    cursor_db = home / 'Library/Application Support/Cursor/User/globalStorage/state.vscdb'
    cursor_db.parent.mkdir(parents=True, exist_ok=True)
    connection = sqlite3.connect(cursor_db)
    connection.execute(
        'CREATE TABLE ItemTable(key TEXT PRIMARY KEY, value TEXT)')
    entries = [
        {
            'fileUri': (projects / 'atlas-api/README.md').as_uri(),
            'label': 'Atlas API README.md'
        },
        {
            'folderUri': (projects / 'orbit-dashboard').as_uri()
        },
        {
            'folderUri': (projects / 'atlas-api').as_uri()
        },
        {
            'folderUri': 'vscode-remote://ssh-remote+demo/atlas-api',
            'label': 'atlas-api (SSH)'
        },
    ]
    connection.execute(
        'INSERT INTO ItemTable VALUES (?, ?)',
        ('history.recentlyOpenedPathsList', json.dumps({'entries': entries})))
    connection.commit()
    connection.close()

    idea_xml = (
        home /
        'Library/Application Support/JetBrains/IntelliJIdea2025.3/options/'
        'recentProjects.xml')
    values = ''.join(
        f'<option value="{projects / name}" />' for name in ('atlas-api',
                                                             'orbit-dashboard'))
    write(
        idea_xml, '<application><component name="RecentProjectsManager">'
        f'<option name="recentPaths"><list>{values}</list></option>'
        '</component></application>')

    vaults_json = {
        f'{index:016x}': {
            'path': str(vaults / name),
            'ts': int(time.time() * 1000) - index * 86400000
        } for index, name in enumerate(('product-notes', 'personal-notes',
                                       'design-library'))
    }
    write(home / 'Library/Application Support/obsidian/obsidian.json',
          json.dumps({'vaults': vaults_json}, ensure_ascii=False, indent=2))


def seed_app_history_preferences(data: Path, idea_xml: Path):
    database = data / 'extension-storage.sqlite3'
    connection = sqlite3.connect(database)
    try:
        connection.executescript("""
            PRAGMA user_version=1;
            CREATE TABLE IF NOT EXISTS extension_values(
                namespace TEXT NOT NULL,
                key TEXT NOT NULL,
                value BLOB NOT NULL,
                PRIMARY KEY(namespace,key)
            );
        """)
        preferences = {
            'schema':
                2,
            'sources': [{
                'id': 'idea',
                'mode': 'custom',
                'path': str(idea_xml),
                'action_enabled': True,
            }],
        }
        connection.execute(
            'INSERT OR REPLACE INTO extension_values(namespace,key,value) VALUES(?,?,?)',
            ('application_history', 'sources',
             json.dumps(preferences, ensure_ascii=False).encode('utf-8')))
        connection.commit()
    finally:
        connection.close()


def seed_browser_profile(root: Path, profiles: dict[str, str], bookmarks,
                         history):
    info_cache = {
        profile_id: {
            'name': name
        } for profile_id, name in profiles.items()
    }
    root.mkdir(parents=True, exist_ok=True)
    (root / 'Local State').write_text(json.dumps(
        {
            'profile': {
                'info_cache': info_cache,
                'last_used': next(iter(profiles))
            }
        },
        ensure_ascii=False,
        indent=2),
                                      encoding='utf-8')
    for profile_id in profiles:
        profile = root / profile_id
        profile.mkdir(parents=True, exist_ok=True)
        tree = {
            'roots': {
                'bookmark_bar': {
                    'type':
                        'folder',
                    'name':
                        'Bookmarks Bar',
                    'children': [
                        {
                            'type':
                                'folder',
                            'name':
                                'Workspace',
                            'children': [{
                                'type': 'url',
                                'name': title,
                                'url': url
                            } for title, url in bookmarks[:3]]
                        },
                        {
                            'type': 'url',
                            'name': bookmarks[3][0],
                            'url': bookmarks[3][1]
                        },
                    ],
                },
                'other': {
                    'type': 'folder',
                    'name': 'Other Bookmarks',
                    'children': []
                },
            },
        }
        (profile / 'Bookmarks').write_text(json.dumps(tree,
                                                      ensure_ascii=False,
                                                      indent=2),
                                           encoding='utf-8')
        db = sqlite3.connect(profile / 'History')
        db.execute(
            'CREATE TABLE urls(id INTEGER PRIMARY KEY AUTOINCREMENT, url LONGVARCHAR, '
            'title LONGVARCHAR, visit_count INTEGER NOT NULL, '
            'last_visit_time INTEGER NOT NULL)')
        now_us = int((time.time() + 11644473600) * 1_000_000)
        for index, (title, url) in enumerate(history):
            db.execute(
                'INSERT INTO urls(url, title, visit_count, last_visit_time) '
                'VALUES (?, ?, ?, ?)',
                (url, title, 3 + index, now_us - index * 3_600_000_000))
        db.commit()
        db.close()


def create_synthetic_state(state_root: Path, language: str,
                           theme: str) -> StatePaths:
    home = state_root / 'home'
    data = state_root / 'data'
    plugins = state_root / 'plugins'
    projects = state_root / 'projects'
    vaults = state_root / 'vaults'
    fixtures_root = state_root / 'fixtures'
    fixtures = fixtures_root / 'files'
    for directory in (home, data, plugins, projects, vaults, fixtures_root):
        directory.mkdir(parents=True, exist_ok=True)

    subprocess.run([
        sys.executable,
        str(ROOT / 'scripts/test-package/fixtures.py'),
        str(fixtures_root), '--count', '24'
    ],
                   cwd=ROOT,
                   check=True,
                   stdout=subprocess.DEVNULL)
    for relative, content in desktop.EXTRA_FIXTURES.items():
        path = fixtures_root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding='utf-8')

    write_synthetic_history(home, projects, vaults)
    seed_app_history_preferences(
        data, home /
        'Library/Application Support/JetBrains/IntelliJIdea2025.3/options/'
        'recentProjects.xml')
    seed_browser_profile(
        home / 'Library/Application Support/Google/Chrome',
        {
            'Default': 'Personal',
            'Profile 1': 'Work'
        },
        [
            ('Design System', 'https://example.com/design-system'),
            ('API Reference', 'https://api.example.com/reference'),
            ('Frontend Handbook', 'https://frontend.example.com/handbook'),
            ('Product Docs', 'https://docs.example.com/product'),
        ],
        [
            ('Design System – Foundations',
             'https://example.com/design-system/foundations'),
            ('Atlas API Reference', 'https://api.example.com/reference'),
            ('Release Notes', 'https://example.com/releases/1.4'),
            ('Component Playground', 'https://example.com/playground'),
        ],
    )
    seed_browser_profile(
        home / 'Library/Application Support/Microsoft Edge',
        {'Default': 'Default'},
        [
            ('Edge Docs', 'https://docs.example.com/edge'),
            ('Dashboard', 'https://dashboard.example.com'),
            ('Status', 'https://status.example.com'),
            ('Handbook', 'https://handbook.example.com'),
        ],
        [
            ('Status Board', 'https://status.example.com'),
            ('Dashboard Overview', 'https://dashboard.example.com'),
        ],
    )
    create_clipboard_db(data / 'clipboard-history.sqlite3')
    settings = {
        'currentAppShortcut': 'control+alt+Space',
        'universalShortcut': 'alt+Space',
        'launchAtLogin': False,
        'uiLanguage': language,
        'uiTheme': theme,
        'uiTextScale': 'system',
        'excludedApps': [],
        'applicationSearchPaths': [],
        'captureFinderSelection': True,
        'captureSelectedText': True,
        'captureBrowserCurrentPage': True,
        'captureClipboard': True,
        'fileSearchEnabled': False,
        'homeSearchFiles': False,
        'browserChromeEnabled': True,
        'browserEdgeEnabled': True,
        'fileSearchEngine': 'direct_scan',
        'fileSearchIncludeHidden': True,
        'fileSearchRoots': [],
        'fileSearchExcludedNames': ['node_modules'],
        'actionShortcuts': [],
        'home': {
            'toolIds': ['files', 'clip', 'browser', 'json', 'history'],
            'compact': False
        },
    }
    (data / 'settings.json').write_text(
        json.dumps(settings, ensure_ascii=False, indent=2) + '\n',
        encoding='utf-8')
    return StatePaths(state_root, home, data, plugins, fixtures)


class LocalUICapture:

    def __init__(self, binary: Path):
        self.binary = binary

    def call(self, *args, timeout=30):
        result = subprocess.run([str(self.binary), *map(str, args)],
                                capture_output=True,
                                text=True,
                                timeout=timeout)
        if result.returncode != 0:
            raise CaptureFailure(
                f'UICapture {args[0] if args else ""} failed: {result.stderr.strip()} '
                f'{result.stdout.strip()}')
        output = result.stdout.strip()
        return json.loads(output) if output.startswith('{') else {}

    def list_windows(self):
        return self.call('list').get('windows', [])

    def cg_windows(self):
        return self.call('cg-list').get('windows', [])

    def capture_bounds(self, pid: int, window: dict, output: Path):
        return self.call('window', pid, round(window['x']), round(window['y']),
                         round(window['width']), round(window['height']),
                         output)

    def capture_id(self, window_id: int, output: Path):
        return self.call('window-id', window_id, output)

    def capture_screen(self, x: float, y: float, width: float, height: float,
                       output: Path):
        return self.call('screen', round(x), round(y), round(width),
                         round(height), output)

    def ax_summary(self, pid: int):
        return self.call('ax-summary', pid).get('windows', [])

    def click(self, x: float, y: float, count: int = 1):
        return self.call('click', f'{x:.1f}', f'{y:.1f}', count)

    def frontmost(self):
        return self.call('frontmost')

    def activate_pid(self, pid: int):
        return self.call('activate-pid', pid)

    def activate_bundle(self, bundle_id: str):
        return self.call('activate-bundle', bundle_id)

    def running_bundle(self, bundle_id: str):
        return self.call('running-bundle', bundle_id)

    def terminate_bundle(self, bundle_id: str):
        return self.call('terminate-bundle', bundle_id)


def choose_panel_path(case, target):
    """Choose a file or folder in a native open panel.

    The panel's Go-to-folder sheet ignores an AX-only value update on current
    macOS when a non-ASCII input method is active. Prime the field with a real
    keystroke under the ASCII layout, then submit the full synthetic path.
    """
    original_source = ''
    try:
        original_source = case.native.ask('input-source').get('id', '')
        if original_source not in ASCII_INPUT_SOURCES:
            selected = case.native.ask('select-input-source',
                                       expected='com.apple.keylayout.ABC')
            if not selected.get('selected'):
                raise CaptureFailure(
                    'Could not switch to an ASCII input source for the native panel'
                )
        desktop.wait_for(lambda: case.ask('has-control', labels=['打开', 'Open']),
                         lambda state: state.get('present'),
                         desktop.STEP_TIMEOUT,
                         'Native open panel did not appear')
        # The Open button may appear before the panel becomes key.
        case.ask('activate')
        time.sleep(0.25)
        case.key(desktop.KEY_G, desktop.CMD | desktop.SHIFT)
        desktop.wait_for(
            lambda: case.ask('control-value', identifier='PathTextField'),
            lambda state: state.get('present'), desktop.STEP_TIMEOUT,
            'Go-to-folder field did not appear')
        case.ask('activate')
        time.sleep(0.15)
        case.key(desktop.KEY_BACKSPACE)
        time.sleep(0.15)
        case.key(0)
        time.sleep(0.15)
        case.key(0, desktop.CMD)
        time.sleep(0.15)
        case.set_control(str(target), identifier='PathTextField')
        time.sleep(0.25)
        case.await_value(str(target), identifier='PathTextField')
        case.key(desktop.KEY_RETURN)
        desktop.wait_for(
            lambda: case.ask('control-value', identifier='PathTextField'),
            lambda state: not state.get('present'), desktop.STEP_TIMEOUT,
            'Go-to-folder sheet did not close')
        desktop.wait_for(
            lambda: case.ask(
                'control-value', labels=['打开', 'Open'], role='AXButton'),
            lambda state: state.get('present'), desktop.STEP_TIMEOUT,
            'Native open panel confirmation did not appear')
        case.press_control(['打开', 'Open'], role='AXButton')
        time.sleep(0.2)
    finally:
        if original_source and original_source not in ASCII_INPUT_SOURCES:
            restored = case.native.ask('select-input-source',
                                       expected=original_source)
            if not restored.get('selected'):
                raise CaptureFailure(
                    f'Could not restore input source {original_source!r}')


desktop.choose_panel_path = choose_panel_path


class IsolatedCase(desktop.MacCase):
    """Acceptance bridge without global hotkey or single-instance assumptions."""

    def __init__(self, native, identity, directory, state: StatePaths,
                 language: str, launch_number: int):
        super().__init__(native, identity, directory, {'id': 'UI-CAPTURE'})
        self.state = state
        self.language = language
        self.launch_number = launch_number
        self.data = state.data
        self.plugins = state.plugins
        self.app_log = directory / f'app-{launch_number}.log'
        self.launch_requested = False
        self.pid = None
        self.process = None
        self.log_stream = None

    def log_text(self):
        if not self.app_log.is_file():
            return ''
        return super().log_text()

    def close_process(self):
        process = self.process
        stream = self.log_stream
        self.process = None
        self.log_stream = None
        if process is not None:
            try:
                process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                process.terminate()
                try:
                    process.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=3)
        if stream is not None:
            stream.close()

    def stop(self):
        try:
            super().stop()
        finally:
            self.close_process()
            self.launch_requested = False
            self.pid = None

    def status_action(self, labels, *, activate=True):
        if activate:
            try:
                self.ask('activate')
                time.sleep(0.2)
            except desktop.Blocked:
                pass
        last = None
        deadline = time.monotonic() + desktop.STEP_TIMEOUT
        while time.monotonic() < deadline:
            try:
                self.ask('open-status')
                break
            except desktop.Blocked as error:
                last = str(error)
                time.sleep(0.2)
        else:
            raise desktop.Blocked(
                f'Status item did not open; last observation: {last!r}')
        try:
            desktop.wait_for(lambda: self.ask('pick-status', labels=labels),
                             lambda item: item.get('pressed'),
                             desktop.STEP_TIMEOUT,
                             f'Status menu item not found: {labels!r}')
        except desktop.Blocked:
            try:
                self.ask('cancel-status')
            except desktop.Blocked:
                pass
            raise
        time.sleep(0.25)

    def menu(self, labels):
        self.status_action(labels, activate=True)

    def show_launcher(self):
        try:
            state = self.ask('read-input',
                             identifier=desktop.INPUT_ID,
                             expected='')
        except desktop.Blocked:
            state = {}
        if not state.get('present') or not state.get('focused'):
            self.status_action(desktop.SEARCH_LABELS, activate=True)
        try:
            self.ask('activate')
        except desktop.Blocked:
            pass
        desktop.wait_for(
            lambda: self.ask(
                'read-input', identifier=desktop.INPUT_ID, expected=''),
            lambda item: item.get('present') and item.get('focused'),
            desktop.STEP_TIMEOUT,
            'Launcher search input did not become focused')

    def launch_isolated(self):
        self.launch_requested = True
        environment = desktop.app_environment()
        environment.update({
            'ANYWHERE_DATA_DIR': str(self.data),
            'ANYWHERE_PLUGIN_DIR': str(self.plugins),
            'HOME': str(self.state.home),
            'RUST_LOG': 'anywhere_gpui=debug',
        })
        try:
            self.log_stream = self.app_log.open('wb', buffering=0)
            self.process = subprocess.Popen([self.identity['executable']],
                                            env=environment,
                                            stdin=subprocess.DEVNULL,
                                            stdout=subprocess.DEVNULL,
                                            stderr=self.log_stream,
                                            start_new_session=True)
        except Exception:
            self.close_process()
            self.launch_requested = False
            raise
        self.pid = self.process.pid
        (self.directory / f'launch-{self.launch_number}.log').write_text(
            f'pid={self.pid}\nexecutable={self.identity["executable"]}\n',
            encoding='utf-8')

        def registered():
            returncode = self.process.poll()
            if returncode is not None:
                raise desktop.Blocked(
                    f'Isolated process exited with status {returncode}; '
                    f'log tail: {self.log_text()[-400:]!r}')
            state = self.ask('running')
            targets = state['target_pids']
            if targets == [self.pid]:
                return True
            if targets:
                raise desktop.Blocked(
                    f'Unexpected isolated PIDs: {targets}, expected {self.pid}')
            return False

        try:
            desktop.wait_for(registered, bool, desktop.LAUNCH_TIMEOUT,
                             'The isolated Anywhere process did not appear')
            expected_label = ('current_app=当前应用' if self.language == 'zh' else
                              'current_app=Current App')
            desktop.wait_for(
                lambda: ('status_menu_populated' in self.log_text(
                ) and expected_label in self.log_text() and
                         (self.data / 'usage.sqlite3').is_file()), bool,
                desktop.LAUNCH_TIMEOUT,
                'The isolated runtime did not finish starting')
        except desktop.Blocked as error:
            running = self.ask('running').get('target_pids', [])
            log = self.log_text()
            log_size = self.app_log.stat().st_size if self.app_log.is_file(
            ) else 0
            tail = log[-600:].replace('\n', ' | ')
            diagnostic = desktop.Blocked(
                f'{error}; pid={self.pid} alive={self.pid in running} '
                f'log_bytes={log_size} log_tail={tail!r}')
            self.stop()
            raise diagnostic from error
        time.sleep(0.5)


class Harness:

    def __init__(self, args, output_dir: Path, work_dir: Path,
                 state: StatePaths, identity: dict, native, ui: LocalUICapture,
                 reporter: Reporter):
        self.args = args
        self.output_dir = output_dir
        self.work_dir = work_dir
        self.state = state
        self.identity = identity
        self.native = native
        self.ui = ui
        self.reporter = reporter
        self.case = None
        self.launches = 0
        self.captures = []
        self.failures = []
        self.skipped = []
        self.started_at = iso_now()
        self.default_data = Path.home() / 'Library/Application Support/Anywhere'
        self.default_data_before = snapshot_tree(self.default_data)
        self.frontmost_before = ui.frontmost()

    def launch(self):
        if self.case is not None and self.case.launch_requested:
            self.stop()
        self.launches += 1
        self.case = IsolatedCase(self.native, self.identity, self.work_dir,
                                 self.state, self.args.language, self.launches)
        self.case.launch_isolated()
        self.reporter.line(
            f'Launched isolated app pid={self.case.pid} launch={self.launches}')
        return self.case

    def stop(self):
        if self.case is None:
            return
        try:
            self.case.stop()
        except Exception as error:  # noqa: BLE001 - cleanup must keep going
            self.reporter.line(f'[warn] stop: {error}')
        self.case.launch_requested = False
        self.case.pid = None

    def restart(self):
        self.stop()
        return self.launch()

    def fresh_launcher(self, query=''):
        self.restart()
        self.reset_to_launcher(query)
        return self.case

    def close(self):
        self.stop()
        if self.frontmost_before.get('pid'):
            try:
                self.ui.activate_pid(int(self.frontmost_before['pid']))
            except Exception as error:  # noqa: BLE001
                self.reporter.line(f'[warn] restore frontmost: {error}')

    def main_window(self):
        windows = self.case.windows()
        exact = [
            window for window in windows
            if window.get('identifier') == 'dev.anywhere.window.main'
        ]
        candidates = exact or [
            window for window in windows
            if window.get('title') in ('Anywhere', '设置', 'Settings')
        ]
        candidates = [
            window for window in candidates
            if float(window.get('width', 0)) > 100 and
            float(window.get('height', 0)) >= 72
        ]
        if not candidates:
            raise CaptureFailure(f'No main window found: {windows!r}')
        return max(candidates,
                   key=lambda window: float(window.get('width', 0)) * float(
                       window.get('height', 0)))

    def record(self,
               capture_id: str,
               screen: str,
               state: str,
               title: str,
               description: str,
               window: dict,
               output: Path,
               window_kind='main',
               method='screencapturekit-window'):
        pixel_width, pixel_height = png_dimensions(output)
        if output.stat().st_size < 4000:
            raise CaptureFailure(
                f'Captured image is unexpectedly small: {output}')
        item = {
            'id':
                capture_id,
            'file':
                output.name,
            'title':
                title,
            'screen':
                screen,
            'state':
                state,
            'description':
                description,
            'language':
                self.args.language,
            'theme':
                self.args.theme,
            'synthetic_data':
                True,
            'capture_method':
                method,
            'window_kind':
                window_kind,
            'window_id':
                window.get('identifier', '') if window else '',
            'window_title':
                window.get('title', '') if window else '',
            'logical_size': [
                round(float(window.get('width', 0)), 1),
                round(float(window.get('height', 0)), 1)
            ] if window else None,
            'pixel_size': [pixel_width, pixel_height],
            'sha256':
                sha256_file(output),
            'captured_at':
                iso_now(),
        }
        self.captures = [
            entry for entry in self.captures if entry['id'] != capture_id
        ]
        self.captures.append(item)
        self.captures.sort(key=lambda entry: entry['file'])
        self.write_manifest()
        self.reporter.line(
            f'[shot] {output.name} {pixel_width}x{pixel_height} ({screen} · {state})'
        )
        return item

    def capture_main(self,
                     capture_id: str,
                     screen: str,
                     state: str,
                     title: str,
                     description: str,
                     *,
                     settle=0.45,
                     attempts=4):
        last = None
        for attempt in range(attempts):
            time.sleep(settle if attempt == 0 else 0.35)
            try:
                window = self.main_window()
                output = self.output_dir / f'{capture_id}.png'
                self.ui.capture_bounds(self.case.pid, window, output)
                return self.record(capture_id, screen, state, title,
                                   description, window, output)
            except Exception as error:  # noqa: BLE001 - retry capture-only failures
                last = error
                self.reporter.line(f'[retry] {capture_id}: {error}')
        raise CaptureFailure(f'Could not capture {capture_id}: {last}')

    def capture_identifier(self,
                           identifier: str,
                           capture_id: str,
                           screen: str,
                           state: str,
                           title: str,
                           description: str,
                           window_kind: str,
                           settle=0.45):
        self.case.wait_window_identifier(identifier,
                                         present=True,
                                         timeout=desktop.STEP_TIMEOUT)
        last = None
        for attempt in range(4):
            time.sleep(settle if attempt == 0 else 0.35)
            try:
                windows = [
                    window for window in self.case.windows()
                    if window.get('identifier') == identifier
                ]
                if not windows:
                    raise CaptureFailure(f'Window disappeared: {identifier}')
                window = windows[0]
                output = self.output_dir / f'{capture_id}.png'
                self.ui.capture_bounds(self.case.pid, window, output)
                return self.record(capture_id,
                                   screen,
                                   state,
                                   title,
                                   description,
                                   window,
                                   output,
                                   window_kind=window_kind)
            except Exception as error:  # noqa: BLE001
                last = error
                self.reporter.line(f'[retry] {capture_id}: {error}')
        raise CaptureFailure(f'Could not capture {capture_id}: {last}')

    def capture_cg_window(self, window_id: int, capture_id: str, screen: str,
                          state: str, title: str, description: str,
                          window: dict, window_kind: str):
        output = self.output_dir / f'{capture_id}.png'
        method = 'screencapturekit-window-id'
        try:
            self.ui.capture_id(window_id, output)
        except Exception as error:  # noqa: BLE001 - fallback to built-in window capture
            self.reporter.line(
                f'[warn] SCK popup capture failed, using screencapture: {error}'
            )
            result = subprocess.run([
                '/usr/sbin/screencapture', '-x', '-o', '-t', 'png', '-l',
                str(window_id),
                str(output)
            ],
                                    capture_output=True,
                                    text=True,
                                    timeout=20)
            if result.returncode != 0:
                raise CaptureFailure(
                    f'screencapture -l failed: {result.stderr.strip()}')
            method = 'screencapture-window-id'
        return self.record(capture_id,
                           screen,
                           state,
                           title,
                           description,
                           window,
                           output,
                           window_kind=window_kind,
                           method=method)

    def reset_to_launcher(self, query=''):
        self.case.show_launcher()
        self.case.set_launcher_query(query)
        time.sleep(0.25)

    def click_mode_tab(self, index: int):
        self.case.ask('activate')

        def find_tab():
            for window in self.ui.ax_summary(self.case.pid):
                if window.get('identifier') != 'dev.anywhere.window.main':
                    continue
                radios = []
                for node in window.get('nodes', []):
                    frame = node.get('frame') or []
                    if (node.get('role') == 'AXRadioButton' and
                            len(frame) == 4 and frame[2] > 0 and frame[3] > 0):
                        radios.append(node)
                if not radios:
                    continue
                base_y = min(node['frame'][1] for node in radios)
                cluster = [
                    node for node in radios
                    if abs(node['frame'][1] - base_y) <= 8
                ]
                cluster.sort(key=lambda node: node['frame'][0])
                if len(cluster) > index:
                    return cluster[index]
            return None

        node = desktop.wait_for(find_tab, bool, desktop.STEP_TIMEOUT,
                                f'Mode tab {index} was not exposed')
        frame = node['frame']
        self.ui.click(frame[0] + frame[2] / 2, frame[1] + frame[3] / 2)
        time.sleep(0.3)

    def open_search_action(self, query: str, action_labels):
        self.select_launcher_row(query, action_labels)

    def launcher_nodes(self):
        summary = self.ui.ax_summary(self.case.pid)
        for window in summary:
            if (window.get('identifier') == 'dev.anywhere.window.main' or
                    window.get('title') in ('Anywhere', '设置', 'Settings')):
                return window.get('nodes', [])
        return []

    def select_launcher_row(self, query: str, row_labels, timeout=8):
        self.reset_to_launcher(query)
        self.case.ask('activate')

        def find_row():
            for node in self.launcher_nodes():
                if node.get('role') != 'AXStaticText':
                    continue
                frame = node.get('frame') or []
                if len(frame) != 4 or frame[2] <= 0 or frame[3] <= 0:
                    continue
                text = ' '.join(
                    str(node.get(key, ''))
                    for key in ('title', 'description', 'value')).casefold()
                if any(label.casefold() in text for label in row_labels):
                    return node
            return None

        node = desktop.wait_for(
            find_row, bool, timeout,
            f'Launcher row not found for {query!r}: {row_labels!r}')
        frame = node['frame']
        self.ui.click(frame[0] + frame[2] / 2, frame[1] + frame[3] / 2)
        time.sleep(0.2)
        self.case.ask('activate')
        self.case.key(desktop.KEY_RETURN)
        time.sleep(0.75)

    def wait_dialog(self):
        desktop.wait_for(
            lambda: any(
                node.get('subrole') == 'AXDialog'
                for node in self.launcher_nodes()), bool, desktop.STEP_TIMEOUT,
            'Expected dialog did not open')
        time.sleep(0.25)

    def wait_ax_control(self,
                        *,
                        labels=None,
                        role=None,
                        identifier=None,
                        timeout=8):
        args = {}
        if labels is not None:
            args['labels'] = labels
        if role is not None:
            args['role'] = role
        if identifier is not None:
            args['identifier'] = identifier
        return desktop.wait_for(
            lambda: self.case.ask('control-value', **args),
            lambda state: state.get('present'), timeout,
            f'Expected AX control did not appear: {labels or identifier or role!r}'
        )

    def wait_window_ocr(self, needles, timeout=10):
        folded = [desktop.folded_ocr(needle) for needle in needles]
        return desktop.wait_for(
            lambda: desktop.folded_ocr(
                self.case.ask('ocr-window', labels=[], timeout=timeout).get(
                    'text', '')),
            lambda text: any(needle in text for needle in folded), timeout,
            f'Expected OCR text did not appear: {needles!r}')

    def write_manifest(self, final=False):
        screens = {}
        for capture in self.captures:
            screens[capture['screen']] = screens.get(capture['screen'], 0) + 1
        expected = list(EXPECTED_SCREENS)
        covered = set(screens)
        missing = [screen for screen in expected if screen not in covered]
        manifest = {
            'schema':
                1,
            'generated_at':
                iso_now(),
            'started_at':
                self.started_at,
            'platform':
                'macos' if platform.system() == 'Darwin' else platform.system(),
            'app': {
                'source_bundle': str(self.args.app.resolve()),
                'version': self.identity.get('version'),
                'build': self.identity.get('build'),
                'sha256': self.identity.get('sha256'),
            },
            'environment': {
                'os':
                    platform.platform(),
                'language':
                    self.args.language,
                'theme':
                    self.args.theme,
                'isolated_data':
                    True,
                'isolated_plugins':
                    True,
                'isolated_home':
                    True,
                'clipboard_modified':
                    False,
                'input_source_modified':
                    False,
                'existing_anywhere_pids':
                    self.args.existing_pids,
                'default_data_unchanged':
                    snapshot_tree(self.default_data) ==
                    self.default_data_before,
                'launches':
                    self.launches,
            },
            'summary': {
                'captured': len(self.captures),
                'failed': len(self.failures),
                'skipped': len(self.skipped),
                'screens': screens,
                'missing_screens': missing,
                'complete': not missing and not self.failures,
            },
            'captures':
                self.captures,
            'failures':
                self.failures,
            'skipped':
                self.skipped,
        }
        write_json(self.output_dir / 'manifest.json', manifest)
        if final:
            self.write_readme(manifest)
        return manifest

    def write_readme(self, manifest):
        lines = [
            '# Anywhere UI 自动截图',
            '',
            f'- App: Anywhere `{self.identity.get("version")}` build `{self.identity.get("build")}`',
            f'- 时间: `{manifest["generated_at"]}`',
            f'- 语言/主题: `{self.args.language}` / `{self.args.theme}`',
            f'- 截图数量: **{len(self.captures)}**',
            '- 所有页面均使用隔离的 HOME、数据与插件目录及合成夹具。',
            '',
            '## 页面截图',
            '',
            '| 文件 | Screen | State | 标题 |',
            '| --- | --- | --- | --- |',
        ]
        for capture in self.captures:
            lines.append(
                f'| [{capture["file"]}](./{capture["file"]}) | `{capture["screen"]}` | '
                f'`{capture["state"]}` | {capture["title"]} |')
        if self.skipped:
            lines += ['', '## 未截取项', '']
            for item in self.skipped:
                lines.append(f'- `{item["screen"]}`：{item["reason"]}')
        if self.failures:
            lines += ['', '## 失败项', '']
            for item in self.failures:
                lines.append(f'- `{item["capture"]}`：{item["error"]}')
        (self.output_dir / 'README.md').write_text('\n'.join(lines) + '\n',
                                                   encoding='utf-8')

    def fail(self, capture_id: str, error):
        message = str(error)
        self.failures = [
            item for item in self.failures if item['capture'] != capture_id
        ]
        self.failures.append({
            'capture': capture_id,
            'error': message,
            'at': iso_now()
        })
        self.reporter.line(f'[FAIL] {capture_id}: {message}')
        self.write_manifest()

    def attempt(self, capture_id: str, action):
        try:
            return action()
        except Exception as error:  # noqa: BLE001 - keep collecting other pages
            self.fail(capture_id, error)
            return None


def compile_ui_capture(work_dir: Path):
    return desktop.macos_tool('ui-capture', work_dir)


def resolve_examples(args, reporter: Reporter):
    paths = {
        'native_transform':
            ROOT / 'build/native-examples/'
            'dev.example.native-text-transform.awplugin',
        'web_snippets':
            ROOT / 'build/web-examples/dev.example.quick-snippets.awplugin',
    }
    needed = ['native_transform', 'web_snippets']
    if any(not paths[name].is_file() for name in needed):
        reporter.line('Example packages missing; building plugin examples')
        result = subprocess.run(
            [sys.executable,
             str(ROOT / 'scripts/build-web-examples.py')],
            cwd=ROOT,
            capture_output=True,
            text=True,
            timeout=900)
        (BUILD / 'ui-screenshots-plugin-build.log').write_text(result.stdout +
                                                               result.stderr,
                                                               encoding='utf-8')
        if result.returncode != 0:
            reporter.line(
                '[warn] example package build failed; some pages will be skipped'
            )
    return {name: path for name, path in paths.items() if path.is_file()}


def install_package(harness: Harness, kind: str, package_path: Path):
    harness.reporter.line(
        f'Installing {kind} example package: {package_path.name}')
    case = harness.restart()
    desktop.open_plugin_review(case, kind, package_path)
    harness.capture_main(f'75-{package_path.stem}-approval', 'WebPackages',
                         f'approval={kind}', '插件安装审批', '检查授权范围、来源和确认操作。')
    case.key(desktop.KEY_RETURN, desktop.CMD)
    desktop.wait_for(lambda: case.ask('has-control', labels=IMPORT_LABELS),
                     lambda state: state.get('present'), desktop.STEP_TIMEOUT,
                     'Plugin manager did not return after keyboard approval')
    receipts = (case.data /
                ('native-packages' if kind == 'native' else 'web-packages') /
                'receipts.json')
    desktop.wait_for(lambda: receipts.is_file(), bool, desktop.STEP_TIMEOUT,
                     f'{kind} package receipt was not created')
    time.sleep(0.4)


def capture_launcher_phase(harness: Harness):
    reporter = harness.reporter
    case = harness.launch()
    reporter.line('Phase 1: Launcher, overlays and status menu')
    harness.reset_to_launcher('')
    harness.capture_main('01-launcher-home', 'Launcher', 'empty',
                         'Launcher · 首页', '全局搜索空查询状态。')

    def results():
        harness.reset_to_launcher('JSON Workspace')
        desktop.wait_for(
            lambda: any(
                node.get('role') == 'AXStaticText' and any(
                    label in str(node.get('value', ''))
                    for label in ('JSON 工作台', 'JSON Workspace'))
                for node in harness.launcher_nodes()), bool,
            desktop.STEP_TIMEOUT, 'JSON Workspace search result did not appear')
        harness.capture_main('02-launcher-results', 'Launcher',
                             'query=JSON Workspace', 'Launcher · 搜索结果',
                             '搜索 JSON Workspace 后的结果列表。')

    harness.attempt('02-launcher-results', results)

    def no_results():
        harness.reset_to_launcher('zzzz-no-such-result-xyz')
        harness.capture_main('03-launcher-no-results', 'Launcher',
                             'query=zzzz-no-such-result-xyz', 'Launcher · 无结果',
                             '文件搜索关闭时显示换词提示。')

    harness.attempt('03-launcher-no-results', no_results)

    def root_navigation():
        harness.reset_to_launcher('')
        case.ask('activate')
        desktop.wait_for(
            lambda: case.ask(
                'control-value', labels=NAVIGATION_LABELS, role='AXButton'),
            lambda state: state.get('present'), desktop.STEP_TIMEOUT,
            'Scope navigation control did not appear')
        case.ask('press-control', labels=NAVIGATION_LABELS, role='AXButton')
        time.sleep(0.45)
        harness.capture_main('04-launcher-root-navigation', 'Launcher',
                             'scope navigation', 'Launcher · 根级导航',
                             '全局搜索与当前应用作用域切换导航。')
        case.key(desktop.KEY_ESCAPE)
        time.sleep(0.2)

    harness.attempt('04-launcher-root-navigation', root_navigation)

    def status_menu():
        local_case = harness.fresh_launcher('')
        local_case.ask('activate')
        main = harness.main_window()
        local_case.ask('open-status')
        time.sleep(0.55)
        try:
            candidates = []
            for window in harness.ui.cg_windows():
                if window.get('owner_pid') != local_case.pid:
                    continue
                if float(window.get('width', 0)) < 80 or float(
                        window.get('height', 0)) < 50:
                    continue
                if (abs(float(window.get('x', 0)) - float(main['x'])) <= 4 and
                        abs(float(window.get('y', 0)) - float(main['y'])) <= 4
                        and abs(
                            float(window.get('width', 0)) -
                            float(main['width'])) <= 8 and abs(
                                float(window.get('height', 0)) -
                                float(main['height'])) <= 8):
                    continue
                candidates.append(window)
            if not candidates:
                raise CaptureFailure(
                    'Native status menu popup window was not found')
            popup = max(candidates,
                        key=lambda window: float(window.get('width', 0)) *
                        float(window.get('height', 0)))
            harness.capture_cg_window(
                int(popup['window_id']), '07-status-menu', 'Status Menu',
                'open', '状态栏菜单',
                'macOS 菜单栏 Anywhere 状态菜单：当前应用、全局搜索、运行中的任务、设置与退出。', popup,
                'status-menu')
        finally:
            try:
                local_case.ask('cancel-status')
            except desktop.Blocked:
                pass
            time.sleep(0.2)

    harness.attempt('07-status-menu', status_menu)

    def current_app():
        bundle = 'com.apple.calculator'
        was_running = harness.ui.running_bundle(bundle).get('running', False)
        if not was_running:
            subprocess.run(['/usr/bin/open', '-g', '-a', 'Calculator'],
                           check=False,
                           timeout=10)
            time.sleep(0.8)
        if not harness.ui.activate_bundle(bundle).get('activated'):
            raise CaptureFailure(
                'Could not activate Calculator as a neutral current app')
        time.sleep(0.4)
        # Switch to Current App in a clean process while Calculator is frontmost.
        harness.stop()
        subprocess.run(['/usr/bin/open', '-g', '-a', 'Calculator'],
                       check=False,
                       timeout=10)
        time.sleep(0.25)
        harness.ui.activate_bundle(bundle)
        time.sleep(0.3)
        new_case = harness.launch()
        new_case.status_action(['当前应用', 'Current App'], activate=False)
        try:
            desktop.wait_for(
                lambda: new_case.ask(
                    'read-input', identifier=desktop.INPUT_ID, expected=''),
                lambda item: item.get('present'), desktop.STEP_TIMEOUT,
                'Current App launcher did not appear')
        except desktop.Blocked:
            raise CaptureFailure(
                'Current App launcher did not appear from Calculator')
        time.sleep(0.9)
        harness.capture_main('06-launcher-current-app', 'Launcher',
                             'Current App', 'Launcher · 当前应用',
                             '当前应用作用域页面，显示前台中立应用 Calculator 的可用动作。')
        if not was_running:
            harness.ui.terminate_bundle(bundle)

    harness.attempt('06-launcher-current-app', current_app)
    harness.stop()


def capture_settings_and_files(harness: Harness):
    reporter = harness.reporter
    case = harness.launch()
    reporter.line('Phase 2: Settings and File Search')
    authorized = False
    try:
        desktop.authorize_search_root(case, harness.state.fixtures)
        authorized = True
        reporter.line('Authorized synthetic file-search root')
    except Exception as error:  # noqa: BLE001
        reporter.line(f'[warn] could not authorize search root: {error}')

    def settings():
        case.open_settings()
        language_index = 1 if harness.args.language == 'zh' else 0
        for (category, marker), (category_id, capture_id) in zip(
                zip(desktop.SETTINGS_CATEGORIES, desktop.SETTINGS_MARKERS),
                SETTINGS_IDS):
            labels = list(category)
            markers = list(marker)
            case.open_settings_category(labels, markers)
            time.sleep(0.4)
            harness.capture_main(
                capture_id, 'Settings', f'category={category_id}',
                f'Settings · {labels[language_index]}',
                f'Settings category page: {labels[language_index]}.')
        desktop.close_settings(case)
        time.sleep(0.25)

    harness.attempt('settings', settings)

    def search_and_wait(query, expected_markers):
        case.set_control(query,
                         role='AXTextField',
                         labels=desktop.FILE_SEARCH_PLACEHOLDERS)
        case.await_value(query,
                         role='AXTextField',
                         labels=desktop.FILE_SEARCH_PLACEHOLDERS)
        # AX may publish the resized bounds before ScreenCaptureKit does.
        # Retry only the read, never the query or a user action.
        folded = [desktop.folded_ocr(marker) for marker in expected_markers]
        for attempt in range(4):
            time.sleep(0.35)
            try:
                desktop.wait_for(
                    lambda: desktop.folded_ocr(desktop.window_ocr_text(case)),
                    lambda text: any(marker in text for marker in folded),
                    desktop.STEP_TIMEOUT,
                    f'File search markers did not appear: {expected_markers!r}')
                return
            except desktop.Blocked as error:
                if attempt == 3 or 'matched the target PID and AX bounds' not in str(
                        error):
                    raise

    def file_search():
        harness.select_launcher_row('文件搜索', ['文件搜索', 'File Search'])
        desktop.wait_for(
            lambda: case.ask('control-value',
                             role='AXTextField',
                             labels=desktop.FILE_SEARCH_PLACEHOLDERS),
            lambda state: state.get('present'), desktop.STEP_TIMEOUT,
            'The file search input did not appear')
        harness.capture_main('20-file-search-empty', 'FileSearch', 'empty',
                             'File Search · 空态', '文件搜索页初始状态。')
        search_and_wait('ftqaz', ['ftqaz-archive.zip'])
        case.key(desktop.KEY_DOWN)
        time.sleep(0.2)
        harness.capture_main('21-file-search-results', 'FileSearch',
                             'query=ftqaz', 'File Search · 查询结果',
                             '合成夹具目录中 ftqaz 的 9 项结果。')
        search_and_wait('ftqaz-code.rs', ['ftqaz-code.rs'])
        case.key(desktop.KEY_DOWN)
        time.sleep(0.2)
        harness.capture_main('21b-file-search-single', 'FileSearch',
                             'query=ftqaz-code.rs', 'File Search · 单个结果',
                             '检查短列表的高度和底栏位置。')
        search_and_wait('zzzz-no-match',
                        ['没有匹配文件', '没有匹配的文件', 'No matching files'])
        harness.capture_main('22-file-search-no-results', 'FileSearch',
                             'query=zzzz-no-match', 'File Search · 无结果',
                             '文件搜索无匹配结果状态。')

    if authorized:

        def file_recovery():
            harness.reset_to_launcher('zzzz-no-such-result-xyz')
            harness.wait_window_ocr(['在文件中', 'Search files for'])
            harness.capture_main('03b-launcher-file-recovery', 'Launcher',
                                 'file search enabled', 'Launcher · 文件搜索入口',
                                 '授权测试目录后，检查无结果时的文件搜索入口。')

        harness.attempt('03b-launcher-file-recovery', file_recovery)
        harness.attempt('file-search', file_search)
    else:
        harness.skipped.append({
            'screen':
                'FileSearch',
            'reason':
                'Could not authorize the isolated synthetic search root through NSOpenPanel.',
        })
    harness.stop()


def capture_daily_pages(harness: Harness):
    reporter = harness.reporter
    reporter.line(
        'Phase 3: Clipboard, Shelf, App History and Browser Workbench')

    def clipboard():
        local_case = harness.fresh_launcher('')
        harness.select_launcher_row('剪贴板历史', ['剪贴板历史', 'Clipboard History'])
        desktop.wait_for(
            lambda: local_case.ask('control-value',
                                   role='AXTextField',
                                   labels=desktop.CLIPBOARD_SEARCH_PLACEHOLDERS
                                  ), lambda state: state.get('present'),
            desktop.STEP_TIMEOUT,
            'Clipboard history search input did not appear')
        time.sleep(0.85)
        local_case.key(desktop.KEY_DOWN)
        time.sleep(0.2)
        harness.capture_main('30-clipboard-history', 'Clipboard',
                             'seeded synthetic history',
                             'Clipboard History · 历史记录',
                             '隔离数据库中的合成剪贴板历史与图片检查器。')

        local_case.key(desktop.KEY_K, desktop.CMD)
        harness.capture_main('30b-clipboard-actions', 'Clipboard', 'actions',
                             'Clipboard · 操作菜单', '当前记录的键盘操作菜单。')
        # Only enter the delete prompt for the synthetic item. Cancel it below.
        choices = [
            node for node in harness.launcher_nodes()
            if node.get('role') == 'AXStaticText'
        ]
        delete = next((node for node in choices
                       if node.get('value') in ('删除此记录', 'Delete Entry')), None)
        if not delete:
            raise CaptureFailure('Clipboard delete action is missing')
        x, y, width, height = delete['frame']
        harness.ui.click(x + width / 2, y + height / 2)
        harness.wait_dialog()
        harness.capture_main('30c-clipboard-confirm', 'Clipboard', 'confirm',
                             'Clipboard · 删除确认', '检查取消是否为默认操作。')
        local_case.key(desktop.KEY_ESCAPE)
        time.sleep(0.3)
        for marker, capture_id, title in (
            ('"users"', '30d-clipboard-json', 'JSON'),
            ('#3B82F6', '30e-clipboard-color', 'Color'),
        ):
            local_case.key(desktop.KEY_DOWN)
            time.sleep(0.45)
            harness.capture_main(capture_id, 'Clipboard', marker,
                                 f'Clipboard · {title}',
                                 f'Synthetic {title} inspector.')

    harness.attempt('30-clipboard-history', clipboard)

    def shelf():
        harness.fresh_launcher('')
        harness.open_search_action('剪贴板悬浮窗', ['剪贴板悬浮窗', 'Clipboard Shelf'])
        harness.capture_identifier('dev.anywhere.window.clipboard-shelf',
                                   '31-clipboard-shelf', 'ClipboardShelf',
                                   'history', 'Clipboard Shelf · 悬浮窗',
                                   '独立剪贴板悬浮窗，展示合成历史记录。', 'clipboard-shelf')

    harness.attempt('31-clipboard-shelf', shelf)

    def app_history(source_key, label, capture_id, state, title, description):
        harness.fresh_launcher('')
        harness.select_launcher_row('应用历史', [source_key, label])
        harness.wait_window_ocr(
            ['atlas-api', 'orbit-dashboard', 'Cursor', 'IntelliJ', 'IDEA'])
        time.sleep(0.5)
        harness.capture_main(capture_id, 'ApplicationHistory', state, title,
                             description)

    harness.attempt(
        '40-application-history-cursor',
        lambda: app_history('cursor', 'Cursor', '40-application-history-cursor',
                            'source=Cursor', 'Application History · Cursor',
                            'Cursor 最近项目与文件来源页。'))
    harness.attempt(
        '41-application-history-idea', lambda: app_history(
            'intellij', 'IDEA', '41-application-history-idea',
            'source=IntelliJ IDEA', 'Application History · IDEA',
            'IntelliJ IDEA 最近项目来源页。'))

    def browser_page(row_labels, mode_hint, capture_id, state, title,
                     description):
        harness.fresh_launcher('')
        harness.select_launcher_row('浏览器', row_labels)
        harness.wait_window_ocr(
            [mode_hint, 'Chrome', 'Edge', 'Design System', 'API Reference'])
        time.sleep(0.5)
        harness.capture_main(capture_id, 'BrowserWorkbench', state, title,
                             description)

    harness.attempt(
        '50-browser-chrome-bookmarks', lambda: browser_page(
            ['Chrome 书签', 'Chrome Bookmarks', 'Chrome 书签页'], 'Design System',
            '50-browser-chrome-bookmarks', 'Chrome · Bookmarks',
            'Browser Workbench · Chrome 书签', 'Chrome 合成个人资料的书签视图。'))
    harness.attempt(
        '51-browser-chrome-history', lambda: browser_page(
            ['Chrome 历史记录', 'Chrome History'
            ], 'Design System', '51-browser-chrome-history', 'Chrome · History',
            'Browser Workbench · Chrome 历史记录', 'Chrome 合成个人资料的历史记录视图。'))
    harness.attempt(
        '52-browser-edge-bookmarks', lambda:
        browser_page(['Edge 书签', 'Edge Bookmarks'], 'Edge Docs',
                     '52-browser-edge-bookmarks', 'Edge · Bookmarks',
                     'Browser Workbench · Edge 书签', 'Edge 合成个人资料的书签视图。'))
    harness.stop()


def capture_workspaces(harness: Harness, examples: dict, install_errors: dict):
    reporter = harness.reporter
    reporter.line('Phase 4: Native workspaces, Text Pad, WebList')

    def json_workspace():
        local_case = harness.fresh_launcher('')
        harness.open_search_action('JSON Workspace',
                                   ['JSON 工作台', 'JSON Workspace'])
        harness.wait_ax_control(identifier='plugin-workspace-input')
        harness.capture_main('60-json-workspace-empty', 'PluginWorkspace',
                             'empty', 'JSON Workspace · 空态',
                             '内置原生 JSON 工作台空状态。')
        harness.click_mode_tab(1)
        document = '{"users":[{"name":"Ada"},{"name":"林"}],"active":true}'
        local_case.set_control(document, identifier='plugin-workspace-input')
        local_case.await_value(document, identifier='plugin-workspace-input')
        local_case.set_control('.users[1].name',
                               identifier='plugin-workspace-formula')
        local_case.await_value('.users[1].name',
                               identifier='plugin-workspace-formula')
        local_case.press_control(['运行', 'Run'], role='AXButton')
        desktop.wait_for(
            lambda: local_case.ask('control-value',
                                   identifier='plugin-workspace-output'),
            lambda state: state.get('value') == '"林"', desktop.STEP_TIMEOUT,
            'JSONPath output did not become "林"')
        harness.capture_main('61-json-workspace-jsonpath', 'PluginWorkspace',
                             'JSONPath=.users[1].name',
                             'JSON Workspace · JSONPath',
                             'JSONPath 查询输出了中文姓名结果。')

    harness.attempt('json-workspace', json_workspace)

    def text_pad():
        harness.fresh_launcher('')
        harness.select_launcher_row('Text Pad', ['文本草稿', 'Text Pad'])
        harness.wait_ax_control(identifier='text-pad-editor')
        time.sleep(0.4)
        harness.capture_main('62-native-text-pad', 'TextPad', 'empty',
                             '文本草稿 · 空态', '内置原生文本草稿页面。')
        harness.case.press_control(['示例', 'Sample'], role='AXButton')
        time.sleep(0.25)
        harness.case.key(desktop.KEY_ESCAPE)
        harness.wait_dialog()
        harness.capture_main('63-text-pad-discard', 'TextPad', 'discard',
                             '文本草稿 · 关闭确认', '草稿尚未复制时的关闭确认。')
        harness.case.key(desktop.KEY_ESCAPE)

    harness.attempt('62-native-text-pad', text_pad)

    if 'native_transform' in examples:

        def text_transform():
            local_case = harness.fresh_launcher('')
            query = '文本转换' if harness.args.language == 'zh' else 'Text Transform'
            harness.open_search_action(query, ['文本转换', 'Text Transform'])
            harness.wait_ax_control(identifier='plugin-workspace-input')
            harness.click_mode_tab(0)
            local_case.set_control('', identifier='plugin-workspace-input')
            local_case.await_value('', identifier='plugin-workspace-input')
            time.sleep(0.5)
            harness.capture_main('70-text-transform-empty', 'PluginWorkspace',
                                 'empty', 'Text Transform · 空态',
                                 '原生 Text Transform 插件空态。')
            local_case.set_control('Anywhere 测试',
                                   identifier='plugin-workspace-input')
            local_case.await_value('Anywhere 测试',
                                   identifier='plugin-workspace-input')
            local_case.press_control(['运行', 'Run'], role='AXButton')
            desktop.wait_for(
                lambda: local_case.ask('control-value',
                                       identifier='plugin-workspace-output'),
                lambda state: state.get('value') == 'ANYWHERE 测试',
                desktop.STEP_TIMEOUT,
                'Text Transform uppercase output did not appear')
            harness.capture_main('71-text-transform-result', 'PluginWorkspace',
                                 'uppercase', 'Text Transform · 大写结果',
                                 'Text Transform 对合成输入执行大写转换。')

        harness.attempt('text-transform', text_transform)
    else:
        harness.skipped.append({
            'screen':
                'PluginWorkspace',
            'reason':
                install_errors.get(
                    'native_transform',
                    'Native Text Transform example package is unavailable.'),
        })

    if 'web_snippets' in examples:

        def web_list():
            harness.fresh_launcher('')
            harness.select_launcher_row(
                'Quick Snippets' if harness.args.language == 'en' else '常用代码片段',
                ['Quick Snippets', '常用代码片段', '代码片段'])
            harness.wait_window_ocr(['Quick Snippets', '常用代码片段', 'snippets'])
            time.sleep(0.65)
            harness.capture_main('82-web-list-quick-snippets', 'WebList',
                                 'list', 'WebList · Quick Snippets',
                                 'Web 插件列表页面，展示可复制代码片段。')

        harness.attempt('82-web-list-quick-snippets', web_list)
    else:
        harness.skipped.append({
            'screen':
                'WebList',
            'reason':
                install_errors.get(
                    'web_snippets',
                    'Quick Snippets example package is unavailable.'),
        })

    harness.stop()


def capture_packages_and_tasks(harness: Harness):
    reporter = harness.reporter
    reporter.line('Phase 5: WebPackages and Tasks')

    def packages():
        local_case = harness.fresh_launcher('')
        desktop.open_plugin_manager(local_case, 'web')
        time.sleep(0.5)
        harness.capture_main('80-packages-web-tools', 'WebPackages',
                             'tab=web-tools', 'WebPackages · Web 工具',
                             '工具管理页的 Web 工具列表。')
        local_case.ask('activate')
        local_case.press_control(['原生插件', 'Native plugins'], role='AXButton')
        time.sleep(0.55)
        harness.capture_main('81-packages-native-plugins', 'WebPackages',
                             'tab=native-plugins', 'WebPackages · 原生插件',
                             '工具管理页的原生插件列表。')
        local_case.press_control(['全部', 'All'], role='AXButton')
        time.sleep(0.55)
        harness.capture_main('81b-packages-all', 'WebPackages', 'tab=all',
                             'WebPackages · 全部', '工具管理页的全部插件列表。')

    harness.attempt('packages', packages)

    def tasks():
        local_case = harness.fresh_launcher('')
        local_case.menu(
            ['运行中的任务…', 'Running Tasks…', '运行中的任务...', 'Running Tasks...'])
        harness.capture_identifier('dev.anywhere.window.tasks', '90-tasks',
                                   'Tasks', 'empty', 'Tasks · 空态',
                                   '独立运行中的任务窗口，尚无任务。', 'tasks')

    harness.attempt('tasks', tasks)
    harness.stop()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        '--app',
        type=Path,
        default=Path('/Applications/Anywhere.app'),
        help=
        'Anywhere.app to copy and capture (default: /Applications/Anywhere.app)'
    )
    parser.add_argument(
        '--output',
        type=Path,
        help='Output directory (default: build/ui-screenshots-<timestamp>)')
    parser.add_argument('--language', choices=('zh', 'en'), default='zh')
    parser.add_argument('--theme', choices=('dark', 'light'), default='dark')
    parser.add_argument(
        '--keep-work',
        action='store_true',
        help='Keep the isolated app/state work directory for debugging')
    parser.add_argument('--list',
                        action='store_true',
                        help='Print planned screens and exit')
    args = parser.parse_args()

    if args.list:
        print(
            json.dumps(
                {
                    'screens':
                        EXPECTED_SCREENS,
                    'phases': [
                        'launcher', 'settings/files',
                        'clipboard/history/browser', 'workspaces/web-list',
                        'packages/tasks'
                    ],
                },
                ensure_ascii=False,
                indent=2))
        return 0
    if platform.system() != 'Darwin':
        print('This capture script requires macOS.', file=sys.stderr)
        return 2
    app = args.app.resolve()
    if not app.is_dir() or app.suffix != '.app':
        print(f'Not a macOS app bundle: {app}', file=sys.stderr)
        return 2
    output_dir = (args.output or
                  (BUILD /
                   f'ui-screenshots-{datetime.now().strftime("%Y%m%d-%H%M%S")}')
                 ).resolve()
    output_dir.mkdir(parents=True, exist_ok=True)
    reporter = Reporter(output_dir)
    reporter.line(f'Output: {output_dir}')
    BUILD.mkdir(exist_ok=True)
    work_dir = Path(tempfile.mkdtemp(prefix='ui-screenshots-work-', dir=BUILD))
    app_copy = work_dir / 'Anywhere.app'
    success = False
    harness = None
    try:
        subprocess.run(['/usr/bin/ditto',
                        str(app), str(app_copy)],
                       check=True,
                       timeout=120)
        identity = desktop.bundle_identity(app_copy, work_dir / 'build.log')
        state = create_synthetic_state(work_dir / 'state', args.language,
                                       args.theme)
        ui_binary = compile_ui_capture(work_dir)
        ui = LocalUICapture(ui_binary)
        native = desktop.NativeBridge(work_dir)
        args.existing_pids = native.ask('doctor').get('existing_pids', [])
        native.ask('calibrate', timeout=60)
        reporter.line(
            f'Existing Anywhere PID(s): {args.existing_pids} (left untouched)')
        harness = Harness(args, output_dir, work_dir, state, identity, native,
                          ui, reporter)
        harness.write_manifest()
        # Text Transform accepts every query, including the no-results fixture.
        capture_launcher_phase(harness)
        capture_settings_and_files(harness)
        capture_daily_pages(harness)
        examples = resolve_examples(args, reporter)
        install_errors = {}
        for name, kind in (('native_transform', 'native'), ('web_snippets',
                                                            'web')):
            if name not in examples:
                continue
            try:
                install_package(harness, kind, examples[name])
            except Exception as error:  # noqa: BLE001
                install_errors[name] = str(error)
                harness.fail(f'install-{name}', error)
                reporter.line(f'[warn] could not install {name}: {error}')
        harness.stop()
        capture_workspaces(harness, examples, install_errors)
        capture_packages_and_tasks(harness)
        harness.skipped.append({
            'screen':
                'UnsupportedTool',
            'reason':
                'No formal UI entry without an intentionally malformed plugin; not fabricated.',
        })
        manifest = harness.write_manifest(final=True)
        success = manifest['summary']['complete']
        reporter.line(
            f'Done: {manifest["summary"]["captured"]} screenshots, '
            f'{manifest["summary"]["failed"]} failures, '
            f'{manifest["summary"]["missing_screens"]} missing screens')
        return 0 if success else 1
    except Exception as error:  # noqa: BLE001
        reporter.line(f'[FATAL] {type(error).__name__}: {error}')
        if harness is not None:
            harness.fail('capture-run', error)
            harness.write_manifest(final=True)
        return 2
    finally:
        if harness is not None:
            try:
                harness.close()
            except Exception as error:  # noqa: BLE001
                reporter.line(f'[warn] cleanup: {error}')
        if args.keep_work:
            reporter.line(f'Work directory kept: {work_dir}')
        else:
            shutil.rmtree(work_dir, ignore_errors=True)


if __name__ == '__main__':
    raise SystemExit(main())
