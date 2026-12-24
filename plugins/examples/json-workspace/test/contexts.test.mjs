import test from 'node:test';
import assert from 'node:assert/strict';
import {
  resolveJsonContexts,
  JSON_CONTEXT,
  MAX_RECOGNITION_BYTES,
} from '../src/contexts.mjs';
import {utf8Length} from '../src/text.mjs';

const source = '{"n":900719925474099312345,"n":1e9999,"s":"中文🚀\\n"}';
const input = text => ({kind: 'text', source: 'selected_text', text});
test('UTF-8 budgets match Web encoding without requiring browser APIs', () => {
  for (const text of [
    '',
    'ASCII',
    '中文🚀',
    '\ud800',
    '\udc00',
    '\ud800x\udc00',
    '\ufeff\n',
  ])
    assert.equal(utf8Length(text), new TextEncoder().encode(text).length);
});

test('resolver recognizes containers and escaped containers without rounding source tokens', () => {
  const plain = resolveJsonContexts(input(source));
  assert.deepEqual(plain, [{typeId: JSON_CONTEXT, value: {text: source}}]);
  let encoded = source;
  for (let layer = 0; layer < 4; layer++) {
    encoded = JSON.stringify(encoded);
    const contexts = resolveJsonContexts(input(encoded));
    assert.deepEqual(contexts, plain);
    assert.deepEqual(resolveJsonContexts(input(encoded.slice(1, -1))), plain);
  }
  for (const text of [
    'word',
    '123',
    'null',
    'true',
    '"hello"',
    '{broken}',
    '[1,]',
    JSON.stringify(encoded),
  ])
    assert.deepEqual(resolveJsonContexts(input(text)), []);
  assert.deepEqual(
    resolveJsonContexts({kind: 'empty', reason: 'no_object'}),
    [],
  );
  assert.deepEqual(
    resolveJsonContexts(input(' '.repeat(MAX_RECOGNITION_BYTES) + '{}')),
    [],
  );
});
