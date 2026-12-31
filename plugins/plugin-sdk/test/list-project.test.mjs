import assert from 'node:assert/strict';
import test from 'node:test';
import {execFileSync} from 'node:child_process';
import {mkdtemp, mkdir, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {validateList} from '../tools/list-test.mjs';

test('list validation checks UTF-8 bounds, item IDs and nested actions', () => {
  const action = {id: 'copy', title: 'Copy'};
  const item = {id: 'one', title: '中文', actions: [action]};
  assert.deepEqual(validateList({items: [item]}, 'list'), [item]);
  assert.deepEqual(validateList({emptyTitle: 'No results'}, 'list'), []);
  for (const value of [
    null,
    {items: null},
    {items: [item, item]},
    {items: [{...item, title: '字'.repeat(67)}]},
    {items: [{...item, icon: 'other'}]},
    {items: [{...item, keywords: ['a\nb']}]},
    {items: [{...item, actions: [action, action]}]},
    {items: [{...item, actions: [{...action, closeWindow: 'yes'}]}]},
    {items: Array.from({length: 65}, (_, i) => ({...item, id: String(i)}))},
  ])
    assert.throws(() => validateList(value, 'list'), /Invalid list response/);
});

test('CLI exercises list queries and actions and blocks writes during queries', async t => {
  const project = await mkdtemp(join(tmpdir(), 'anywhere-list-'));
  t.after(() => rm(project, {recursive: true, force: true}));
  const manifest = await readFile(
    new URL('../../examples/quick-snippets/manifest.json', import.meta.url),
  );
  await writeFile(join(project, 'manifest.json'), manifest);
  await mkdir(join(project, 'dist'));
  const run = async source => {
    await writeFile(join(project, 'dist/background.js'), source);
    return execFileSync(
      process.execPath,
      [
        fileURLToPath(new URL('../tools/anywhere-plugin.mjs', import.meta.url)),
        'test',
        project,
      ],
      {encoding: 'utf8', stdio: 'pipe'},
    );
  };
  await assert.rejects(
    run('export const wrong = 1'),
    /Missing background export/,
  );
  await assert.rejects(
    run(`export function snippets() {
    __anywhereInvoke('storage.set', '{"key":"x","value":1}');
    return {items:[]};
  }`),
    /List query snippets attempted denied calls: storage.set/,
  );
  const source = `export function snippets(event) {
    if (event.invocation.commandId !== 'snippets' || event.query !== '') throw Error('wrong invocation');
    if (event.mode === 'query') return {items:[{id:'one',title:'Item',actions:[{id:'copy',title:'Copy'}]}]};
    if (event.mode !== 'action' || event.itemId !== 'one' || event.actionId !== 'copy') throw Error('wrong action');
    __anywhereInvoke('storage.set', '{"key":"x","value":1}');
    return {closeWindow:true};
  }`;
  assert.match(await run(source), /Background Mock passed/);
  await assert.rejects(
    run(source.replace('closeWindow:true', 'closeWindow:42')),
    /Invalid background return/,
  );
});
