import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {createRequire} from 'node:module';
import {basename, dirname, join, resolve} from 'node:path';

const DEFAULT_PLATFORMS = ['macos', 'windows'];
const PERMISSION_NAMES = new Set([
  'context.read',
  'clipboard.writeText',
  'storage.local',
  'network.https',
]);
const INPUT_POLICIES = new Set(['none', 'optional', 'required']);
const PLUGIN_FIELDS = new Set([
  'id',
  'name',
  'permissions',
  'contextTypes',
  'storageKeys',
  'networkDomains',
  'resolvers',
  'commands',
]);
const WORKSPACE_FIELDS = new Set([
  'title',
  'localizedTitles',
  'keywords',
  'accepts',
  'inputPolicy',
  'modes',
  'actions',
  'debounceMs',
  'onOpen',
  'onPaste',
  'onCompute',
  'onAction',
]);
const WORKSPACE_HANDLERS = new Set([
  'onOpen',
  'onPaste',
  'onCompute',
  'onAction',
]);
const MODE_FIELDS = new Set(['id', 'title', 'localizedTitles', 'prefix']);
const ACTION_FIELDS = new Set([
  'id',
  'title',
  'localizedTitles',
  'icon',
  'shortcut',
  'kind',
]);
const COMMAND_FIELDS = new Set([
  'title',
  'localizedTitles',
  'subtitle',
  'icon',
  'keywords',
  'accepts',
  'inputPolicy',
  'handler',
]);
const KNOWN_CALLS = new Set([
  'definePlugin',
  'resolver',
  'workspace',
  'command',
]);
const STARTS_STATEMENT = new Set([
  'const',
  'let',
  'var',
  'export',
  'import',
  'function',
  'class',
  'async',
  'type',
  'interface',
  'enum',
  'namespace',
  'declare',
]);
const CONTINUATIONS = new Set([
  '.',
  '?.',
  '[',
  '(',
  '?',
  ':',
  '+',
  '-',
  '*',
  '/',
  '%',
  '**',
  '&&',
  '||',
  '??',
  '==',
  '===',
  '!=',
  '!==',
  '<',
  '>',
  '<=',
  '>=',
  '=',
  '+=',
  '-=',
  '*=',
  '/=',
  '%=',
  '&=',
  '|=',
  '^=',
  '<<',
  '>>',
  '>>>',
  '&',
  '|',
  '^',
  'in',
  'instanceof',
  'as',
  'satisfies',
]);
const PUNCTUATORS = [
  '>>>=',
  '===',
  '!==',
  '>>>',
  '**=',
  '&&=',
  '||=',
  '??=',
  '=>',
  '...',
  '?.',
  '??',
  '==',
  '!=',
  '<=',
  '>=',
  '++',
  '--',
  '+=',
  '-=',
  '*=',
  '/=',
  '%=',
  '&=',
  '|=',
  '^=',
  '<<',
  '>>',
  '**',
  '&&',
  '||',
];
const REGEX_PREFIX_WORDS = new Set([
  'return',
  'throw',
  'case',
  'delete',
  'void',
  'typeof',
  'instanceof',
  'in',
  'of',
  'new',
  'yield',
  'await',
  'else',
  'do',
]);

function location(reader, token) {
  const at = token ?? reader.tokens.at(-1);
  return at ? `${reader.filename}:${at.line}:${at.column}` : reader.filename;
}

function fail(reader, message, token) {
  throw new Error(`${location(reader, token)}: ${message}`);
}

function decodeEscapes(raw) {
  let value = '';
  for (let index = 0; index < raw.length; index++) {
    const character = raw[index];
    if (character !== '\\') {
      value += character;
      continue;
    }
    index++;
    const escaped = raw[index];
    if (escaped === undefined) throw new Error('Unterminated escape sequence');
    switch (escaped) {
      case 'b':
        value += '\b';
        break;
      case 'f':
        value += '\f';
        break;
      case 'n':
        value += '\n';
        break;
      case 'r':
        value += '\r';
        break;
      case 't':
        value += '\t';
        break;
      case 'v':
        value += '\v';
        break;
      case '0':
        value += '\0';
        break;
      case 'x': {
        const digits = raw.slice(index + 1, index + 3);
        if (!/^[0-9a-fA-F]{2}$/.test(digits))
          throw new Error('Invalid hexadecimal escape');
        value += String.fromCharCode(Number.parseInt(digits, 16));
        index += 2;
        break;
      }
      case 'u': {
        if (raw[index + 1] === '{') {
          const end = raw.indexOf('}', index + 2);
          if (end < 0) throw new Error('Unterminated Unicode escape');
          const digits = raw.slice(index + 2, end);
          if (!/^[0-9a-fA-F]{1,6}$/.test(digits))
            throw new Error('Invalid Unicode escape');
          const point = Number.parseInt(digits, 16);
          if (point > 0x10ffff) throw new Error('Invalid Unicode code point');
          value += String.fromCodePoint(point);
          index = end;
        } else {
          const digits = raw.slice(index + 1, index + 5);
          if (!/^[0-9a-fA-F]{4}$/.test(digits))
            throw new Error('Invalid Unicode escape');
          value += String.fromCharCode(Number.parseInt(digits, 16));
          index += 4;
        }
        break;
      }
      case '\n':
        break;
      case '\r':
        if (raw[index + 1] === '\n') index++;
        break;
      default:
        value += escaped;
        break;
    }
  }
  return value;
}

function tokenize(source, filename) {
  let index = 0;
  let line = 1;
  let column = 1;

  const step = () => {
    const character = source[index++];
    if (character === '\r') {
      if (source[index] === '\n') index++;
      line++;
      column = 1;
      return '\n';
    }
    if (character === '\n') {
      line++;
      column = 1;
    } else {
      column++;
    }
    return character;
  };
  const error = (message, at) =>
    new Error(
      `${filename}:${at?.line ?? line}:${at?.column ?? column}: ${message}`,
    );
  const regexAllowed = previous => {
    if (!previous) return true;
    if (previous.type === 'punct')
      return ![')', ']', '}', '++', '--'].includes(previous.value);
    if (previous.type === 'ident')
      return REGEX_PREFIX_WORDS.has(previous.value);
    return false;
  };

  const skipTrivia = () => {
    for (;;) {
      while (/\s/.test(source[index] ?? '')) step();
      if (source[index] === '/' && source[index + 1] === '/') {
        while (index < source.length && step() !== '\n');
        continue;
      }
      if (source[index] === '/' && source[index + 1] === '*') {
        const at = {line, column};
        step();
        step();
        while (
          index < source.length &&
          !(source[index] === '*' && source[index + 1] === '/')
        )
          step();
        if (index >= source.length)
          throw error('Unterminated block comment', at);
        step();
        step();
        continue;
      }
      return;
    }
  };

  const readQuoted = (quote, template = false) => {
    const at = {line, column};
    step();
    let raw = '';
    let dynamic = false;
    while (index < source.length) {
      const character = step();
      if (character === '\\') {
        raw += '\\';
        if (index >= source.length)
          throw error('Unterminated escape sequence', at);
        raw += step();
        continue;
      }
      if (character === quote) {
        if (dynamic)
          return {
            type: 'template',
            value: null,
            line: at.line,
            column: at.column,
          };
        try {
          return {
            type: template ? 'template' : 'string',
            value: decodeEscapes(raw),
            line: at.line,
            column: at.column,
          };
        } catch (errorValue) {
          throw error(errorValue.message, at);
        }
      }
      if (!template && (character === '\n' || character === '\r'))
        throw error('Unterminated string literal', at);
      if (template && character === '$' && source[index] === '{') {
        dynamic = true;
        step();
        let depth = 1;
        let previous = null;
        while (depth > 0) {
          const inner = nextToken(previous);
          if (!inner) throw error('Unterminated template expression', at);
          previous = inner;
          if (inner.type === 'punct') {
            if (inner.value === '{') depth++;
            else if (inner.value === '}') depth--;
          }
        }
        continue;
      }
      raw += character;
    }
    throw error('Unterminated string literal', at);
  };

  const readRegex = () => {
    const at = {line, column};
    step();
    let raw = '/';
    let inClass = false;
    while (index < source.length) {
      const character = step();
      if (character === '\n')
        throw error('Unterminated regular expression', at);
      raw += character;
      if (character === '\\') {
        if (index >= source.length)
          throw error('Unterminated regular expression', at);
        raw += step();
        continue;
      }
      if (character === '[') inClass = true;
      else if (character === ']') inClass = false;
      else if (character === '/' && !inClass) {
        while (/[a-z]/i.test(source[index] ?? '')) raw += step();
        return {type: 'regex', value: raw, line: at.line, column: at.column};
      }
    }
    throw error('Unterminated regular expression', at);
  };

  function nextToken(previous) {
    skipTrivia();
    if (index >= source.length) return null;
    const at = {line, column};
    const character = source[index];
    if (character === '"' || character === "'")
      return readQuoted(character, false);
    if (character === '`') return readQuoted('`', true);
    if (character === '/' && regexAllowed(previous)) return readRegex();
    if (/[A-Za-z_$]/.test(character)) {
      let value = '';
      while (/[A-Za-z0-9_$]/.test(source[index] ?? '')) value += step();
      return {type: 'ident', value, line: at.line, column: at.column};
    }
    if (
      /\d/.test(character) ||
      (character === '.' && /\d/.test(source[index + 1] ?? ''))
    ) {
      const match =
        /^(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|0[oO][0-7_]+|(?:\d[\d_]*(?:\.[\d_]*)?|\.\d[\d_]*)(?:[eE][+-]?\d[\d_]*)?)n?/.exec(
          source.slice(index),
        );
      if (!match) throw error('Invalid numeric literal', at);
      const raw = match[0];
      for (let offset = 0; offset < raw.length; offset++) step();
      if (raw.endsWith('n'))
        return {type: 'bigint', value: raw, line: at.line, column: at.column};
      const value = Number(raw.replaceAll('_', ''));
      if (!Number.isFinite(value)) throw error('Invalid numeric literal', at);
      return {type: 'number', value, line: at.line, column: at.column};
    }
    const punctuator = PUNCTUATORS.find(value =>
      source.startsWith(value, index),
    );
    if (punctuator) {
      for (let offset = 0; offset < punctuator.length; offset++) step();
    } else {
      step();
    }
    const value = punctuator ?? source[index - 1];
    return {type: 'punct', value, line: at.line, column: at.column};
  }

  const tokens = [];
  let previous = null;
  for (;;) {
    const token = nextToken(previous);
    if (!token) break;
    tokens.push(token);
    previous = token;
  }
  return tokens;
}

class Reader {
  constructor(tokens, filename) {
    this.tokens = tokens;
    this.filename = filename;
    this.pos = 0;
  }

  peek(offset = 0) {
    return this.tokens[this.pos + offset];
  }

  take() {
    return this.tokens[this.pos++];
  }

  atEnd() {
    return this.pos >= this.tokens.length;
  }

  fail(message, token = this.peek()) {
    fail(this, message, token);
  }

  expect(value) {
    const token = this.peek();
    if (!token || token.value !== value)
      this.fail(`Expected "${value}"`, token);
    return this.take();
  }
}

const isBoundary = token =>
  !token ||
  (token.type === 'punct' && [',', ';', '}', ']', ')'].includes(token.value));

const continuesExpression = token =>
  token && (CONTINUATIONS.has(token.value) || token.type === 'template');

function consumeTypeSuffix(reader) {
  while (
    reader.peek()?.type === 'ident' &&
    ['as', 'satisfies'].includes(reader.peek().value)
  ) {
    reader.take();
    let depth = 0;
    let previous = null;
    while (!reader.atEnd()) {
      const token = reader.peek();
      if (depth === 0 && isBoundary(token)) break;
      if (
        depth === 0 &&
        previous &&
        token.line > previous.line &&
        !continuesExpression(token)
      )
        break;
      const consumed = reader.take();
      if (consumed.type === 'punct') {
        if (['(', '[', '{'].includes(consumed.value)) depth++;
        else if ([')', ']', '}'].includes(consumed.value)) depth--;
      }
      previous = consumed;
    }
  }
}

function skipExpression(reader, startPos) {
  let paren = 0;
  let bracket = 0;
  let brace = 0;
  let previous = null;
  while (!reader.atEnd()) {
    const token = reader.peek();
    if (paren === 0 && bracket === 0 && brace === 0) {
      if (isBoundary(token)) break;
      if (
        previous &&
        token.line > previous.line &&
        STARTS_STATEMENT.has(token.value)
      )
        break;
    }
    const consumed = reader.take();
    if (consumed.type === 'punct') {
      if (consumed.value === '(') paren++;
      else if (consumed.value === ')' && paren > 0) paren--;
      else if (consumed.value === '[') bracket++;
      else if (consumed.value === ']' && bracket > 0) bracket--;
      else if (consumed.value === '{') brace++;
      else if (consumed.value === '}' && brace > 0) brace--;
    }
    previous = consumed;
  }
  return {
    kind: 'opaque',
    loc: reader.tokens[startPos] ?? reader.tokens.at(-1),
  };
}

function findMatchingParen(tokens, open) {
  let depth = 0;
  for (let index = open; index < tokens.length; index++) {
    const token = tokens[index];
    if (token.type !== 'punct') continue;
    if (token.value === '(') depth++;
    else if (token.value === ')') {
      depth--;
      if (depth === 0) return index;
    }
  }
  return -1;
}

function isArrowStart(reader) {
  const token = reader.peek();
  if (!token) return false;
  if (token.value === 'function') return true;
  if (token.value === 'async') {
    const next = reader.peek(1);
    if (!next) return false;
    if (next.value === 'function') return true;
    if (next.value === '=>') return true;
    if (next.type === 'ident' && reader.peek(2)?.value === '=>') return true;
    if (next.value === '(') {
      const close = findMatchingParen(reader.tokens, reader.pos + 1);
      return close > 0 && arrowAfterParameters(reader.tokens, close);
    }
    return false;
  }
  if (token.type === 'ident') return reader.peek(1)?.value === '=>';
  if (token.value === '(') {
    const close = findMatchingParen(reader.tokens, reader.pos);
    return close > 0 && arrowAfterParameters(reader.tokens, close);
  }
  return false;
}

function arrowAfterParameters(tokens, close) {
  let index = close + 1;
  if (tokens[index]?.value === '=>') return true;
  if (tokens[index]?.value !== ':') return false;
  let depth = 0;
  for (index++; index < tokens.length; index++) {
    const token = tokens[index];
    if (token.type === 'punct') {
      if (['(', '[', '{'].includes(token.value)) depth++;
      else if ([')', ']', '}'].includes(token.value)) {
        if (depth === 0) return false;
        depth--;
      } else if (token.value === '=>' && depth === 0) return true;
      else if (token.value === ';' && depth === 0) return false;
    } else if (token.value === 'export' || token.value === 'const')
      return false;
  }
  return false;
}

function parseCall(reader, callee, loc) {
  reader.expect('(');
  const args = [];
  while (reader.peek() && reader.peek().value !== ')') {
    args.push(parseValue(reader));
    if (reader.peek()?.value === ',') reader.take();
    else if (reader.peek()?.value !== ')')
      reader.fail('Expected "," or ")" in call arguments');
  }
  reader.expect(')');
  return {kind: 'call', callee, args, loc};
}

function parseArray(reader) {
  const open = reader.expect('[');
  const items = [];
  while (reader.peek() && reader.peek().value !== ']') {
    if (reader.peek().value === '...')
      reader.fail('Array spread is not supported in static metadata');
    items.push(parseValue(reader));
    if (reader.peek()?.value === ',') reader.take();
    else if (reader.peek()?.value !== ']')
      reader.fail('Expected "," or "]" in static array');
  }
  reader.expect(']');
  consumeTypeSuffix(reader);
  return {kind: 'array', items, loc: open};
}

function parseObject(reader) {
  const open = reader.expect('{');
  const entries = [];
  const keys = new Set();
  while (reader.peek() && reader.peek().value !== '}') {
    if (reader.peek().value === '...')
      reader.fail('Object spread is not supported in static metadata');
    if (reader.peek().value === '[')
      reader.fail('Computed keys are not supported in static metadata');
    const keyToken = reader.take();
    if (keyToken.type !== 'ident' && keyToken.type !== 'string')
      reader.fail('Expected a static property name', keyToken);
    const key = keyToken.value;
    if (keys.has(key))
      reader.fail(`Duplicate static property "${key}"`, keyToken);
    keys.add(key);
    let value;
    if (reader.peek()?.value === ':') {
      reader.take();
      value = parseValue(reader);
    } else if (reader.peek()?.value === ',' || reader.peek()?.value === '}') {
      value = {kind: 'ident', name: key, loc: keyToken};
    } else {
      reader.fail('Expected ":" after a static property name');
    }
    entries.push({key, keyLoc: keyToken, value});
    if (reader.peek()?.value === ',') reader.take();
    else if (reader.peek()?.value !== '}')
      reader.fail('Expected "," or "}" in static object');
  }
  reader.expect('}');
  consumeTypeSuffix(reader);
  return {kind: 'object', entries, loc: open};
}

function parsePrimary(reader) {
  const start = reader.pos;
  const token = reader.peek();
  if (!token) reader.fail('Expected an expression');
  if (token.type === 'string')
    return {kind: 'string', value: reader.take().value, loc: token};
  if (token.type === 'number')
    return {kind: 'number', value: reader.take().value, loc: token};
  if (token.type === 'template') {
    reader.take();
    if (token.value === null) return {kind: 'opaque', loc: token};
    return {kind: 'string', value: token.value, loc: token};
  }
  if (token.type === 'ident') {
    if (token.value === 'true' || token.value === 'false') {
      reader.take();
      return {kind: 'boolean', value: token.value === 'true', loc: token};
    }
    if (token.value === 'null') {
      reader.take();
      return {kind: 'null', value: null, loc: token};
    }
    if (isArrowStart(reader)) {
      skipExpression(reader, start);
      return {kind: 'handler', loc: token};
    }
    reader.take();
    const next = reader.peek();
    if (next?.value === '(') {
      if (KNOWN_CALLS.has(token.value))
        return parseCall(reader, token.value, token);
      return skipExpression(reader, start);
    }
    if (next?.value === '.' || next?.value === '?.' || next?.value === '[')
      return skipExpression(reader, start);
    return {kind: 'ident', name: token.value, loc: token};
  }
  if (token.value === '(') {
    if (isArrowStart(reader)) {
      skipExpression(reader, start);
      return {kind: 'handler', loc: token};
    }
    reader.take();
    const inner = parseValue(reader);
    reader.expect(')');
    return inner;
  }
  if (token.value === '[') return parseArray(reader);
  if (token.value === '{') return parseObject(reader);
  return skipExpression(reader, start);
}

function parseValue(reader) {
  const start = reader.pos;
  const value = parsePrimary(reader);
  if (reader.pos === start)
    reader.fail('Unsupported or incomplete static expression', reader.peek());
  consumeTypeSuffix(reader);
  const previous = reader.tokens[reader.pos - 1];
  const next = reader.peek();
  if (
    next &&
    !isBoundary(next) &&
    !(previous && next.line > previous.line && !continuesExpression(next))
  )
    return skipExpression(reader, start);
  return value;
}

function skipStatement(reader) {
  let paren = 0;
  let bracket = 0;
  let brace = 0;
  let previous = null;
  while (!reader.atEnd()) {
    const token = reader.peek();
    if (
      paren === 0 &&
      bracket === 0 &&
      brace === 0 &&
      previous &&
      token.line > previous.line &&
      STARTS_STATEMENT.has(token.value)
    )
      return;
    const consumed = reader.take();
    if (consumed.type === 'punct') {
      if (consumed.value === '(') paren++;
      else if (consumed.value === ')' && paren > 0) paren--;
      else if (consumed.value === '[') bracket++;
      else if (consumed.value === ']' && bracket > 0) bracket--;
      else if (consumed.value === '{') brace++;
      else if (consumed.value === '}' && brace > 0) brace--;
      if (consumed.value === ';' && paren === 0 && bracket === 0 && brace === 0)
        return;
    }
    previous = consumed;
  }
}

function skipImport(reader) {
  while (!reader.atEnd()) {
    const token = reader.take();
    if (token.type === 'string') {
      if (reader.peek()?.value === ';') reader.take();
      return;
    }
    if (token.value === ';') return;
  }
}

function skipTypeUntilEquals(reader) {
  if (reader.peek()?.value !== ':') return;
  reader.take();
  let paren = 0;
  let bracket = 0;
  let brace = 0;
  while (!reader.atEnd()) {
    const token = reader.peek();
    if (token.value === '=' && paren === 0 && bracket === 0 && brace === 0)
      return;
    const consumed = reader.take();
    if (consumed.type === 'punct') {
      if (consumed.value === '(') paren++;
      else if (consumed.value === ')' && paren > 0) paren--;
      else if (consumed.value === '[') bracket++;
      else if (consumed.value === ']' && bracket > 0) bracket--;
      else if (consumed.value === '{') brace++;
      else if (consumed.value === '}' && brace > 0) brace--;
    }
  }
  reader.fail('Expected "=" after the constant type annotation');
}

function parseConst(reader, bindings) {
  reader.expect('const');
  while (!reader.atEnd()) {
    if (reader.peek()?.type !== 'ident') {
      skipStatement(reader);
      return;
    }
    const nameToken = reader.take();
    skipTypeUntilEquals(reader);
    if (reader.peek()?.value !== '=') {
      reader.fail(`Expected "=" after const ${nameToken.value}`, nameToken);
    }
    reader.take();
    const value = parseValue(reader);
    if (bindings.has(nameToken.value))
      reader.fail(`Duplicate static binding "${nameToken.value}"`, nameToken);
    bindings.set(nameToken.value, value);
    if (reader.peek()?.value === ',') {
      reader.take();
      continue;
    }
    if (reader.peek()?.value === ';') reader.take();
    return;
  }
}

function parseModule(source, filename) {
  const reader = new Reader(tokenize(source, filename), filename);
  const bindings = new Map();
  const expressions = [];
  let defaultExport = null;
  while (!reader.atEnd()) {
    const statementStart = reader.pos;
    const token = reader.peek();
    if (token.value === ';') {
      reader.take();
      continue;
    }
    if (token.value === 'import') {
      skipImport(reader);
      continue;
    }
    if (token.value === 'export') {
      reader.take();
      if (reader.peek()?.value === 'default') {
        reader.take();
        defaultExport = parseValue(reader);
        if (reader.peek()?.value === ';') reader.take();
        continue;
      }
      if (reader.peek()?.value === 'const') {
        parseConst(reader, bindings);
        continue;
      }
      skipStatement(reader);
      continue;
    }
    if (token.value === 'const') {
      parseConst(reader, bindings);
      continue;
    }
    if (
      [
        'let',
        'var',
        'function',
        'class',
        'interface',
        'type',
        'enum',
        'namespace',
        'declare',
      ].includes(token.value) ||
      (token.value === 'async' && reader.peek(1)?.value === 'function')
    ) {
      skipStatement(reader);
      continue;
    }
    const expression = parseValue(reader);
    expressions.push(expression);
    if (reader.peek()?.value === ';') reader.take();
    if (reader.pos === statementStart)
      reader.fail('Unable to parse module statement', token);
  }
  return {reader, bindings, expressions, defaultExport};
}

function derefWithSeen(node, bindings, reader, seen, path) {
  if (node.kind !== 'ident') return {value: node, seen};
  if (!bindings.has(node.name))
    fail(
      reader,
      `Unknown static reference "${node.name}" while resolving ${path}`,
      node.loc,
    );
  if (seen.has(node.name))
    fail(reader, `Cyclic static reference "${node.name}"`, node.loc);
  const nextSeen = new Set(seen);
  nextSeen.add(node.name);
  return derefWithSeen(
    bindings.get(node.name),
    bindings,
    reader,
    nextSeen,
    path,
  );
}

function deref(node, bindings, reader, seen = new Set(), path = 'value') {
  return derefWithSeen(node, bindings, reader, seen, path).value;
}

function expectObject(node, bindings, reader, path) {
  const value = deref(node, bindings, reader, new Set(), path);
  if (value.kind !== 'object')
    fail(reader, `${path} must be a static object literal`, value.loc);
  return value;
}

function expectArray(node, bindings, reader, path) {
  const value = deref(node, bindings, reader, new Set(), path);
  if (value.kind !== 'array')
    fail(reader, `${path} must be a static array literal`, value.loc);
  return value;
}

function staticValue(node, bindings, reader, path, seen = new Set()) {
  const resolved = derefWithSeen(node, bindings, reader, seen, path);
  const value = resolved.value;
  switch (value.kind) {
    case 'string':
    case 'number':
    case 'boolean':
      return value.value;
    case 'null':
      return null;
    case 'array':
      return value.items.map((item, index) =>
        staticValue(item, bindings, reader, `${path}[${index}]`, resolved.seen),
      );
    case 'object': {
      const output = {};
      for (const entry of value.entries)
        output[entry.key] = staticValue(
          entry.value,
          bindings,
          reader,
          `${path}.${entry.key}`,
          resolved.seen,
        );
      return output;
    }
    case 'handler':
    case 'opaque':
    case 'call':
      fail(reader, `${path} must be a static value`, value.loc);
      return undefined;
    default:
      fail(reader, `Unsupported static value for ${path}`, value.loc);
  }
}

function assertHandler(node, bindings, reader, path) {
  let value = node;
  if (node.kind === 'ident' && bindings.has(node.name))
    value = deref(node, bindings, reader, new Set(), path);
  if (value.kind === 'handler' || value.kind === 'opaque') return;
  if (value.kind === 'ident') return;
  fail(reader, `${path} must be a function or handler identifier`, value.loc);
}

function stringList(node, bindings, reader, path) {
  const value = staticValue(node, bindings, reader, path);
  if (typeof value === 'string') return {value: [value], loc: node.loc};
  if (
    !Array.isArray(value) ||
    value.some(item => typeof item !== 'string' || !item)
  )
    fail(reader, `${path} must be a string or an array of strings`, node.loc);
  return {value, loc: node.loc};
}

function objectEntries(object, allowed, reader, path) {
  const entries = new Map();
  for (const entry of object.entries) {
    if (!allowed.has(entry.key))
      fail(reader, `Unknown field ${path}.${entry.key}`, entry.keyLoc);
    entries.set(entry.key, entry);
  }
  return entries;
}

function stringArrayField(entries, key, bindings, reader, path) {
  const entry = entries.get(key);
  if (!entry) return [];
  const value = staticValue(entry.value, bindings, reader, `${path}.${key}`);
  if (
    !Array.isArray(value) ||
    value.some(item => typeof item !== 'string' || !item)
  )
    fail(reader, `${path}.${key} must be an array of strings`, entry.keyLoc);
  return value;
}

function localizedTitlesField(entries, bindings, reader, path) {
  const entry = entries.get('localizedTitles');
  if (!entry) return undefined;
  const value = staticValue(
    entry.value,
    bindings,
    reader,
    `${path}.localizedTitles`,
  );
  if (
    !value ||
    typeof value !== 'object' ||
    Array.isArray(value) ||
    Object.values(value).some(item => typeof item !== 'string')
  )
    fail(
      reader,
      `${path}.localizedTitles must map strings to strings`,
      entry.keyLoc,
    );
  return value;
}

function parseResolverCall(call, bindings, reader) {
  if (call.args.length !== 4)
    fail(
      reader,
      'resolver() expects (id, accepts, produces, handler)',
      call.loc,
    );
  const id = staticValue(call.args[0], bindings, reader, 'resolver.id');
  if (typeof id !== 'string' || !id)
    fail(reader, 'resolver id must be a non-empty string', call.args[0].loc);
  const accepts = stringList(
    call.args[1],
    bindings,
    reader,
    'resolver.accepts',
  ).value;
  const produces = stringList(
    call.args[2],
    bindings,
    reader,
    'resolver.produces',
  ).value;
  if (!accepts.length || !produces.length)
    fail(reader, 'resolver accepts/produces cannot be empty', call.loc);
  assertHandler(call.args[3], bindings, reader, 'resolver.handler');
  return {id, accepts, produces};
}

function parseModeList(entries, bindings, reader, path) {
  const entry = entries.get('modes');
  if (!entry) return [];
  const items = expectArray(entry.value, bindings, reader, `${path}.modes`);
  const ids = new Set();
  return items.items.map((item, index) => {
    const modePath = `${path}.modes[${index}]`;
    const object = expectObject(item, bindings, reader, modePath);
    const fields = objectEntries(object, MODE_FIELDS, reader, modePath);
    const id = requireStaticField(
      fields,
      'id',
      'string',
      bindings,
      reader,
      modePath,
    );
    if (ids.has(id))
      fail(
        reader,
        `Duplicate workspace mode id "${id}"`,
        fields.get('id').keyLoc,
      );
    ids.add(id);
    const title = requireStaticField(
      fields,
      'title',
      'string',
      bindings,
      reader,
      modePath,
    );
    const prefixEntry = fields.get('prefix');
    if (!prefixEntry)
      fail(reader, `Missing required field ${modePath}.prefix`, object.loc);
    const prefix = staticValue(
      prefixEntry.value,
      bindings,
      reader,
      `${modePath}.prefix`,
    );
    if (
      typeof prefix !== 'string' ||
      Buffer.byteLength(prefix) > 64 ||
      /[\p{Cc}\p{Cs}]/u.test(prefix)
    )
      fail(
        reader,
        `${modePath}.prefix must be a string up to 64 UTF-8 bytes without control characters`,
        prefixEntry.keyLoc,
      );
    const localizedTitles = localizedTitlesField(
      fields,
      bindings,
      reader,
      modePath,
    );
    return {
      id,
      title,
      ...(localizedTitles ? {localizedTitles} : {}),
      prefix,
    };
  });
}

function requireStaticField(fields, key, kind, bindings, reader, path) {
  const entry = fields.get(key);
  if (!entry) fail(reader, `Missing required field ${path}.${key}`);
  const value = staticValue(entry.value, bindings, reader, `${path}.${key}`);
  if (typeof value !== kind || (kind === 'string' && !value))
    fail(reader, `${path}.${key} must be a non-empty ${kind}`, entry.keyLoc);
  return value;
}

function parseActionList(entries, bindings, reader, path) {
  const entry = entries.get('actions');
  if (!entry) return [];
  const items = expectArray(entry.value, bindings, reader, `${path}.actions`);
  if (items.items.length > 16)
    fail(reader, `${path}.actions cannot contain more than 16 actions`);
  const ids = new Set();
  let copyResults = 0;
  return items.items.map((item, index) => {
    const actionPath = `${path}.actions[${index}]`;
    const object = expectObject(item, bindings, reader, actionPath);
    const fields = objectEntries(object, ACTION_FIELDS, reader, actionPath);
    const id = requireStaticField(
      fields,
      'id',
      'string',
      bindings,
      reader,
      actionPath,
    );
    if (ids.has(id))
      fail(
        reader,
        `Duplicate workspace action id "${id}"`,
        fields.get('id').keyLoc,
      );
    ids.add(id);
    const title = requireStaticField(
      fields,
      'title',
      'string',
      bindings,
      reader,
      actionPath,
    );
    const kind = requireStaticField(
      fields,
      'kind',
      'string',
      bindings,
      reader,
      actionPath,
    );
    if (kind !== 'plugin' && kind !== 'copyResult')
      fail(
        reader,
        `${actionPath}.kind must be "plugin" or "copyResult"`,
        fields.get('kind').keyLoc,
      );
    if (kind === 'copyResult' && ++copyResults > 1)
      fail(
        reader,
        'A workspace may declare at most one copyResult action',
        fields.get('kind').keyLoc,
      );
    const localizedTitles = localizedTitlesField(
      fields,
      bindings,
      reader,
      actionPath,
    );
    const iconEntry = fields.get('icon');
    const shortcutEntry = fields.get('shortcut');
    const icon = iconEntry
      ? staticValue(iconEntry.value, bindings, reader, `${actionPath}.icon`)
      : undefined;
    const shortcut = shortcutEntry
      ? staticValue(
          shortcutEntry.value,
          bindings,
          reader,
          `${actionPath}.shortcut`,
        )
      : undefined;
    if (
      icon !== null &&
      icon !== undefined &&
      (typeof icon !== 'string' || !icon)
    )
      fail(reader, `${actionPath}.icon must be a string`, iconEntry.keyLoc);
    if (
      shortcut !== null &&
      shortcut !== undefined &&
      (typeof shortcut !== 'string' || !shortcut)
    )
      fail(
        reader,
        `${actionPath}.shortcut must be a string`,
        shortcutEntry.keyLoc,
      );
    return {
      id,
      title,
      ...(localizedTitles ? {localizedTitles} : {}),
      ...(icon !== null && icon !== undefined ? {icon} : {}),
      ...(shortcut !== null && shortcut !== undefined ? {shortcut} : {}),
      kind,
    };
  });
}

function inputPolicyField(entries, bindings, reader, path) {
  const entry = entries.get('inputPolicy');
  if (!entry) fail(reader, `Missing required field ${path}.inputPolicy`);
  const policy = staticValue(
    entry.value,
    bindings,
    reader,
    `${path}.inputPolicy`,
  );
  if (typeof policy !== 'string' || !INPUT_POLICIES.has(policy))
    fail(
      reader,
      `${path}.inputPolicy must be "none", "optional", or "required"`,
      entry.keyLoc,
    );
  return policy;
}

function validateInputPolicy(entries, accepts, policy, reader, path) {
  const acceptsEntry = entries.get('accepts');
  const policyEntry = entries.get('inputPolicy');
  if (policy === 'none' && accepts.length > 0)
    fail(
      reader,
      `${path}.accepts must be empty when inputPolicy is "none"`,
      acceptsEntry?.keyLoc ?? policyEntry?.keyLoc,
    );
  if (policy !== 'none' && accepts.length === 0)
    fail(
      reader,
      `${path}.accepts must not be empty when inputPolicy is "${policy}"`,
      acceptsEntry?.keyLoc ?? policyEntry?.keyLoc,
    );
}

function parseWorkspaceCall(call, bindings, reader) {
  if (call.args.length !== 2)
    fail(reader, 'workspace() expects (id, config)', call.loc);
  const id = staticValue(call.args[0], bindings, reader, 'workspace.id');
  if (typeof id !== 'string' || !id)
    fail(reader, 'workspace id must be a non-empty string', call.args[0].loc);
  const configPath = `workspace(${id})`;
  const config = expectObject(call.args[1], bindings, reader, configPath);
  const entries = objectEntries(config, WORKSPACE_FIELDS, reader, configPath);
  const title = requireStaticField(
    entries,
    'title',
    'string',
    bindings,
    reader,
    configPath,
  );
  const localizedTitles = localizedTitlesField(
    entries,
    bindings,
    reader,
    configPath,
  );
  const keywords = stringArrayField(
    entries,
    'keywords',
    bindings,
    reader,
    configPath,
  );
  const acceptsEntry = entries.get('accepts');
  const accepts = acceptsEntry
    ? stringList(acceptsEntry.value, bindings, reader, `${configPath}.accepts`)
        .value
    : [];
  const inputPolicy = inputPolicyField(entries, bindings, reader, configPath);
  validateInputPolicy(entries, accepts, inputPolicy, reader, configPath);
  for (const handler of WORKSPACE_HANDLERS) {
    const entry = entries.get(handler);
    if (entry)
      assertHandler(entry.value, bindings, reader, `${configPath}.${handler}`);
  }
  let debounceMs = 300;
  const debounceEntry = entries.get('debounceMs');
  if (debounceEntry) {
    const value = staticValue(
      debounceEntry.value,
      bindings,
      reader,
      `${configPath}.debounceMs`,
    );
    if (!Number.isInteger(value) || value < 0 || value > 5000)
      fail(
        reader,
        `${configPath}.debounceMs must be an integer from 0 to 5000`,
        debounceEntry.keyLoc,
      );
    debounceMs = value;
  }
  const modes = parseModeList(entries, bindings, reader, configPath);
  const actions = parseActionList(entries, bindings, reader, configPath);
  if (modes.length < 1 || modes.length > 6)
    fail(
      reader,
      `${configPath}.modes must contain 1 to 6 modes`,
      entries.get('modes')?.keyLoc ?? config.loc,
    );
  return {
    id,
    title,
    ...(localizedTitles ? {localizedTitles} : {}),
    keywords,
    accepts,
    inputPolicy,
    entrypoint: id,
    runtime: 'workspace',
    page: {modes, actions, debounceMs},
  };
}

function parseCommandCall(call, bindings, reader) {
  if (call.args.length !== 2)
    fail(reader, 'command() expects (id, config)', call.loc);
  const id = staticValue(call.args[0], bindings, reader, 'command.id');
  if (typeof id !== 'string' || !id)
    fail(reader, 'command id must be a non-empty string', call.args[0].loc);
  const configPath = `command(${id})`;
  const config = expectObject(call.args[1], bindings, reader, configPath);
  const entries = objectEntries(config, COMMAND_FIELDS, reader, configPath);
  const title = requireStaticField(
    entries,
    'title',
    'string',
    bindings,
    reader,
    configPath,
  );
  const localizedTitles = localizedTitlesField(
    entries,
    bindings,
    reader,
    configPath,
  );
  const subtitleEntry = entries.get('subtitle');
  const iconEntry = entries.get('icon');
  const subtitle = subtitleEntry
    ? staticValue(
        subtitleEntry.value,
        bindings,
        reader,
        `${configPath}.subtitle`,
      )
    : undefined;
  const icon = iconEntry
    ? staticValue(iconEntry.value, bindings, reader, `${configPath}.icon`)
    : undefined;
  if (
    subtitle !== null &&
    subtitle !== undefined &&
    typeof subtitle !== 'string'
  )
    fail(
      reader,
      `${configPath}.subtitle must be a string`,
      subtitleEntry.keyLoc,
    );
  if (
    icon !== null &&
    icon !== undefined &&
    (typeof icon !== 'string' || !icon)
  )
    fail(reader, `${configPath}.icon must be a string`, iconEntry.keyLoc);
  const keywords = stringArrayField(
    entries,
    'keywords',
    bindings,
    reader,
    configPath,
  );
  const acceptsEntry = entries.get('accepts');
  const accepts = acceptsEntry
    ? stringList(acceptsEntry.value, bindings, reader, `${configPath}.accepts`)
        .value
    : [];
  const inputPolicy = inputPolicyField(entries, bindings, reader, configPath);
  validateInputPolicy(entries, accepts, inputPolicy, reader, configPath);
  const handler = entries.get('handler');
  if (!handler)
    fail(reader, `Missing required field ${configPath}.handler`, config.loc);
  assertHandler(handler.value, bindings, reader, `${configPath}.handler`);
  return {
    id,
    title,
    ...(localizedTitles ? {localizedTitles} : {}),
    ...(subtitle !== null && subtitle !== undefined ? {subtitle} : {}),
    ...(icon !== null && icon !== undefined ? {icon} : {}),
    keywords,
    accepts,
    inputPolicy,
    entrypoint: id,
    runtime: 'background',
  };
}

function parsePermissionList(node, bindings, reader) {
  const items = expectArray(node, bindings, reader, 'definePlugin.permissions');
  const permissions = items.items.map((item, index) => {
    const value = staticValue(
      item,
      bindings,
      reader,
      `definePlugin.permissions[${index}]`,
    );
    if (typeof value !== 'string' || !PERMISSION_NAMES.has(value))
      fail(
        reader,
        `definePlugin.permissions[${index}] is not a supported permission`,
        item.loc,
      );
    return value;
  });
  if (new Set(permissions).size !== permissions.length)
    fail(reader, 'definePlugin.permissions contains duplicates', node.loc);
  return permissions;
}

export function parseNativeEntry(source, filename = 'native-entry.ts') {
  const {reader, bindings, expressions, defaultExport} = parseModule(
    source,
    filename,
  );
  const candidates = new Set();
  for (const node of bindings.values()) {
    if (node.kind === 'call' && node.callee === 'definePlugin')
      candidates.add(node);
  }
  for (const node of [
    ...expressions,
    ...(defaultExport ? [defaultExport] : []),
  ]) {
    const resolved =
      node.kind === 'ident' && !bindings.has(node.name)
        ? node
        : deref(node, bindings, reader);
    if (resolved.kind === 'call' && resolved.callee === 'definePlugin')
      candidates.add(resolved);
  }
  if (candidates.size !== 1)
    fail(
      reader,
      `Expected exactly one definePlugin() call, found ${candidates.size}`,
    );
  const [call] = candidates;
  if (call.args.length !== 1)
    fail(reader, 'definePlugin() expects one static object', call.loc);
  const definition = expectObject(
    call.args[0],
    bindings,
    reader,
    'definePlugin',
  );
  const fields = objectEntries(
    definition,
    PLUGIN_FIELDS,
    reader,
    'definePlugin',
  );
  const id = requireStaticField(
    fields,
    'id',
    'string',
    bindings,
    reader,
    'definePlugin',
  );
  const name = requireStaticField(
    fields,
    'name',
    'string',
    bindings,
    reader,
    'definePlugin',
  );
  const permissionNode = fields.get('permissions')?.value;
  if (!permissionNode)
    fail(
      reader,
      'Missing required field definePlugin.permissions',
      definition.loc,
    );
  const permissionNames = parsePermissionList(permissionNode, bindings, reader);
  const contextEntry = fields.get('contextTypes');
  const contextTypes = contextEntry
    ? staticValue(
        contextEntry.value,
        bindings,
        reader,
        'definePlugin.contextTypes',
      )
    : [];
  if (
    !Array.isArray(contextTypes) ||
    contextTypes.some(item => typeof item !== 'string' || !item)
  )
    fail(
      reader,
      'definePlugin.contextTypes must be an array of strings',
      contextEntry?.keyLoc,
    );
  const storageEntry = fields.get('storageKeys');
  const storageKeys = storageEntry
    ? staticValue(
        storageEntry.value,
        bindings,
        reader,
        'definePlugin.storageKeys',
      )
    : [];
  if (
    !Array.isArray(storageKeys) ||
    storageKeys.some(item => typeof item !== 'string' || !item)
  )
    fail(
      reader,
      'definePlugin.storageKeys must be an array of strings',
      storageEntry?.keyLoc,
    );
  if (permissionNames.includes('context.read') && contextTypes.length === 0)
    fail(
      reader,
      'context.read requires definePlugin.contextTypes',
      contextEntry?.keyLoc ?? definition.loc,
    );
  const domains = fields.get('networkDomains');
  const networkDomains = domains
    ? staticValue(
        domains.value,
        bindings,
        reader,
        'definePlugin.networkDomains',
      )
    : [];
  if (
    !Array.isArray(networkDomains) ||
    permissionNames.includes('network.https') !== networkDomains.length > 0
  )
    fail(
      reader,
      'network.https requires matching networkDomains',
      domains?.keyLoc ?? definition.loc,
    );
  const permissions = permissionNames.map(permission => {
    if (permission === 'network.https')
      return {name: permission, domains: networkDomains};
    if (permission === 'context.read')
      return {name: permission, types: [...contextTypes]};
    if (permission === 'clipboard.writeText') return {name: permission};
    return {name: permission, keys: [...storageKeys]};
  });
  const resolverEntry = fields.get('resolvers');
  const resolverItems = resolverEntry
    ? expectArray(
        resolverEntry.value,
        bindings,
        reader,
        'definePlugin.resolvers',
      )
    : {items: []};
  const resolvers = resolverItems.items.map((item, index) => {
    const resolved = deref(
      item,
      bindings,
      reader,
      new Set(),
      `definePlugin.resolvers[${index}]`,
    );
    if (resolved.kind !== 'call' || resolved.callee !== 'resolver')
      fail(
        reader,
        `definePlugin.resolvers[${index}] must call resolver()`,
        resolved.loc,
      );
    return parseResolverCall(resolved, bindings, reader);
  });
  const commandEntry = fields.get('commands');
  const commandItems = commandEntry
    ? expectArray(commandEntry.value, bindings, reader, 'definePlugin.commands')
    : {items: []};
  const commands = commandItems.items.map((item, index) => {
    const resolved = deref(
      item,
      bindings,
      reader,
      new Set(),
      `definePlugin.commands[${index}]`,
    );
    if (
      resolved.kind !== 'call' ||
      (resolved.callee !== 'workspace' && resolved.callee !== 'command')
    )
      fail(
        reader,
        `definePlugin.commands[${index}] must call workspace() or command()`,
        resolved.loc,
      );
    return resolved.callee === 'workspace'
      ? parseWorkspaceCall(resolved, bindings, reader)
      : parseCommandCall(resolved, bindings, reader);
  });
  const resolverIds = new Set();
  for (const resolver of resolvers) {
    if (resolverIds.has(resolver.id))
      fail(reader, `Duplicate resolver id "${resolver.id}"`);
    resolverIds.add(resolver.id);
  }
  const commandIds = new Set();
  for (const command of commands) {
    if (commandIds.has(command.id))
      fail(reader, `Duplicate command id "${command.id}"`);
    commandIds.add(command.id);
  }
  return {
    id,
    name,
    permissions,
    contextTypes: [...contextTypes],
    storageKeys: [...storageKeys],
    resolvers,
    commands,
  };
}

async function loadEsbuild(entry, provided) {
  if (provided) {
    if (typeof provided.build !== 'function')
      throw new Error('options.esbuild must expose build().');
    return provided;
  }
  for (const base of [
    join(dirname(entry), 'package.json'),
    join(process.cwd(), 'package.json'),
  ]) {
    try {
      const loaded = createRequire(base)('esbuild');
      if (loaded && typeof loaded.build === 'function') return loaded;
    } catch {
      // The next candidate path may still provide esbuild.
    }
  }
  try {
    const loaded = await import('esbuild');
    if (loaded && typeof loaded.build === 'function') return loaded;
  } catch {
    // Report the consistent error below when no esbuild is available.
  }
  throw new Error(
    'esbuild is required to build a native plugin. Install it beside the plugin or pass options.esbuild.',
  );
}

export async function buildNativePlugin(options = {}) {
  if (!options || typeof options.entry !== 'string' || !options.entry)
    throw new Error('buildNativePlugin requires an entry file path.');
  const entry = resolve(options.entry);
  const outDir = resolve(options.outDir ?? 'dist');
  const outputDirectoryName = basename(outDir) || 'dist';
  const source = await readFile(entry, 'utf8');
  const parsed = parseNativeEntry(source, entry);
  const version = options.version ?? '0.1.0';
  const platforms = [...(options.platforms ?? DEFAULT_PLATFORMS)];
  if (
    platforms.length === 0 ||
    platforms.some(
      platform => platform !== 'macos' && platform !== 'windows',
    ) ||
    new Set(platforms).size !== platforms.length
  )
    throw new Error(
      'platforms must contain unique "macos" and/or "windows" values.',
    );
  if (options.icon !== undefined) {
    if (typeof options.icon !== 'string' || !options.icon)
      throw new Error('icon must be a non-empty package-relative path.');
  }
  const manifest = {
    schemaVersion: 1,
    id: parsed.id,
    name: parsed.name,
    version,
    apiVersion: '1',
    platforms,
    entry: `${outputDirectoryName}/plugin.js`,
    ...(options.icon ? {icon: options.icon} : {}),
    permissions: parsed.permissions,
    storageKeys: parsed.storageKeys,
    resolvers: parsed.resolvers,
    commands: parsed.commands,
  };
  const outfile = join(outDir, 'plugin.js');
  await mkdir(outDir, {recursive: true});
  const esbuild = await loadEsbuild(entry, options.esbuild);
  await esbuild.build({
    entryPoints: [entry],
    outfile,
    ...(options.alias ? {alias: options.alias} : {}),
    bundle: true,
    format: 'esm',
    platform: 'neutral',
    mainFields: ['module', 'main'],
    target: 'esnext',
    minify: true,
    legalComments: 'eof',
  });
  if (options.manifestPath !== undefined) {
    if (typeof options.manifestPath !== 'string' || !options.manifestPath)
      throw new Error('manifestPath must be a non-empty file path.');
    const manifestPath = resolve(options.manifestPath);
    await mkdir(dirname(manifestPath), {recursive: true});
    await writeFile(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
  }
  return {manifest, outfile};
}
