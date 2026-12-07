#!/usr/bin/env python3
"""Generate deterministic local fixtures for an Anywhere test build."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess


def write(path: Path, content: str) -> dict[str, str | int]:
    path.parent.mkdir(parents=True, exist_ok=True)
    data = content.encode()
    path.write_bytes(data)
    return {
        'path': path.as_posix(),
        'bytes': len(data),
        'sha256': hashlib.sha256(data).hexdigest(),
    }


def generate(root: Path, count: int, add: bool) -> dict:
    git_env = {
        key: value
        for key, value in os.environ.items()
        if not key.upper().startswith('GIT_')
    }
    git_env.update(GIT_TRACE2_EVENT='0', GIT_TRACE2_PERF='0', GIT_TRACE2='0')
    root.mkdir(parents=True, exist_ok=True)
    if any(root.iterdir()) and not add:
        raise SystemExit(
            'The fixture destination is not empty. Choose another directory or pass --add.'
        )

    files = root / 'files'
    nested = files / 'nested' / 'deeper'
    records = [
        write(files / 'plain.txt', 'Anywhere synthetic file fixture\n'),
        write(files / 'unicode-中文-é.txt', 'Unicode filename and content\n'),
        write(files / '.hidden-fixture.txt', 'Hidden file fixture\n'),
        write(nested / 'report.md',
              '# Synthetic report\n\nAcceptance fixture.\n'),
        write(
            files / f"{'long-name-' * 16}fixture.txt",
            'Long filename fixture\n',
        ),
        write(
            root / 'json' / 'sample.json',
            json.dumps(
                {
                    'fixture': 'anywhere-test-package',
                    'unicode': '中文',
                    'items': list(range(8)),
                },
                ensure_ascii=False,
                indent=2,
            ) + '\n',
        ),
    ]
    for index in range(count):
        records.append(
            write(
                files / 'pagination' / f'anywhere-page-{index:03}.txt',
                f'pagination fixture {index:03}\n',
            ))

    repository = root / 'git' / 'repository'
    repository.mkdir(parents=True, exist_ok=True)
    write(repository / 'README.md', '# Synthetic Git Repository\n')
    write(repository / 'src' / 'main.rs', 'fn main() {}\n')
    if not (repository / '.git').exists():
        subprocess.run(
            ['git', 'init', '--quiet',
             str(repository)],
            check=True,
            env=git_env,
            stdout=subprocess.DEVNULL,
        )
    subprocess.run(
        ['git', '-C', str(repository), 'add', '.'],
        check=True,
        env=git_env,
        stdout=subprocess.DEVNULL,
    )
    staged = subprocess.run(
        ['git', '-C',
         str(repository), 'diff', '--cached', '--quiet'],
        check=False,
        env=git_env,
    )
    if staged.returncode == 1:
        subprocess.run(
            [
                'git',
                '-C',
                str(repository),
                '-c',
                'user.name=Anywhere Test Fixture',
                '-c',
                'user.email=fixtures@example.invalid',
                '-c',
                'commit.gpgsign=false',
                '-c',
                f'core.hooksPath={os.devnull}',
                'commit',
                '--quiet',
                '-m',
                'Synthetic fixture',
            ],
            check=True,
            env=git_env,
            stdout=subprocess.DEVNULL,
        )
    elif staged.returncode != 0:
        raise subprocess.CalledProcessError(staged.returncode, staged.args)

    manifest = {
        'schema': 1,
        'version': 1,
        'root': str(root.resolve()),
        'generated_files': len(records),
        'file_search_root': str(files.resolve()),
        'git_repository': str(repository.resolve()),
        'files': records,
    }
    path = root / 'manifest.json'
    path.write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + '\n',
        encoding='utf-8',
    )
    return manifest


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('destination', type=Path)
    parser.add_argument('--count', type=int, default=160)
    parser.add_argument(
        '--add',
        action='store_true',
        help='add to an existing non-empty fixture directory',
    )
    args = parser.parse_args()
    if args.count < 0 or args.count > 10_000:
        parser.error('--count must be between 0 and 10000')
    manifest = generate(args.destination.resolve(), args.count, args.add)
    print(json.dumps(manifest, ensure_ascii=False, indent=2))
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
