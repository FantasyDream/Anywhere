#!/usr/bin/env python3
"""Build the source index from Cargo and the two Core discovery directories."""
import argparse
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / 'docs/catalog.md'


def link(title, path):
    return f'[{title}](../{path.relative_to(ROOT).as_posix()})'


def render():
    metadata = json.loads(
        subprocess.check_output([
            'cargo', 'metadata', '--locked', '--no-deps', '--format-version',
            '1'
        ],
                                cwd=ROOT))
    packages = {
        p['name']: p
        for p in metadata['packages']
        if p['id'] in metadata['workspace_members']
    }
    lines = [
        '# 源码索引', '', '由 [生成脚本](../scripts/generate-docs.py) 生成，请勿手工编辑。', '',
        '## 工作区直接依赖', '', '| 包 | 运行时依赖的工作区包（含平台条件） |', '| --- | --- |'
    ]
    for name, package in sorted(packages.items()):
        deps = sorted({
            d['name']
            for d in package['dependencies']
            if d['kind'] is None and d['name'] in packages
        })
        manifest = Path(package['manifest_path'])
        lines.append(f"| {link(name, manifest)} | {', '.join(deps) or '无'} |")
    core = ROOT / 'crates/anywhere-core'
    lines.extend(['', '## 通过 registration.rs 注册的功能', ''])
    for path in sorted((core / 'src/features').glob('*/registration.rs')):
        lines.append('- ' + link(path.parent.name, path))
    lines.extend(['', '## 应用历史来源', '', '| 应用 | 来源 ID |', '| --- | --- |'])
    for path in sorted(
        (core / 'resources/application-history').glob('*/source.json')):
        source = json.loads(path.read_text(encoding='utf-8'))
        lines.append(f"| {link(source['title'], path)} | `{source['id']}` |")
    return '\n'.join(lines) + '\n'


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    result = render()
    if parser.parse_args().check:
        if not OUTPUT.exists() or OUTPUT.read_text(encoding='utf-8') != result:
            raise SystemExit(
                'Run python3 scripts/generate-docs.py to update docs/catalog.md'
            )
    else:
        OUTPUT.write_text(result, encoding='utf-8')
