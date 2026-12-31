import {utf8Length} from './text.mjs';
import {visit, printParseErrorCode} from 'jsonc-parser';
export const MAX_BYTES = 1024 * 1024;
export class JsonToolError extends Error {
  constructor(message, offset = 0, text = '') {
    const before = text.slice(0, offset).split('\n');
    const line = before.length,
      column = before.at(-1).length + 1;
    super(`${message} · line ${line}, column ${column}`);
    this.offset = offset;
    this.line = line;
    this.column = column;
  }
}
export class JsonSyntaxError extends JsonToolError {
  constructor(code, offset, text) {
    const syntax = printParseErrorCode(code);
    super(syntax, offset, text);
    this.syntax = syntax;
  }
}
const NON_ASCII = /[^\x20-\x7e\t\n\r]/;
function byteLength(text) {
  return NON_ASCII.test(text) ? utf8Length(text) : text.length;
}
export function validate(text, {maxNodes = Infinity} = {}) {
  if (!text.trim()) throw new JsonToolError('Enter JSON to begin');
  if (text.length > MAX_BYTES || byteLength(text) > MAX_BYTES)
    throw new JsonToolError('Input exceeds 1 MiB');
  let first,
    depth = 0,
    nodes = 0;
  const begin = offset => {
    if (++depth > 128)
      throw new JsonToolError('Nesting exceeds 128 levels', offset, text);
    if (++nodes > maxNodes)
      throw new JsonToolError(
        'Document has too many values to query',
        offset,
        text,
      );
  };
  const count = (_, offset) => {
    if (++nodes > maxNodes)
      throw new JsonToolError(
        'Document has too many values to query',
        offset,
        text,
      );
  };
  const end = () => depth--;
  visit(
    text,
    {
      onObjectBegin: begin,
      onObjectEnd: end,
      onArrayBegin: begin,
      onArrayEnd: end,
      onLiteralValue: count,
      onError(code, offset) {
        first ??= new JsonSyntaxError(code, offset, text);
      },
    },
    {
      allowTrailingComma: false,
      disallowComments: true,
      allowEmptyContent: false,
    },
  );
  if (first) throw first;
  return nodes;
}
function parseFormat(
  text,
  {mode = 'format', spaces = 2, selection, maxNodes} = {},
) {
  if (mode === 'validate') {
    const nodes = validate(text, {maxNodes});
    return {text, selection, nodes};
  }
  if (!['format', 'minify'].includes(mode) || ![2, 4].includes(spaces))
    throw new Error('Unsupported format');
  if (!text.trim()) throw new JsonToolError('Enter JSON to begin');
  if (text.length > MAX_BYTES || byteLength(text) > MAX_BYTES)
    throw new JsonToolError('Input exceeds 1 MiB');

  const parts = [];
  const chunks = [];
  const shouldMap =
    mode === 'format' &&
    selection &&
    !(selection.start === 0 && selection.end === 0);
  let first;
  let depth = 0;
  let nodes = 0;
  let mappedStart, mappedEnd;
  let bytes = 0,
    outputLength = 0,
    outputDepth = 0,
    previousOpen = false;
  const append = (value, ascii = true) => {
    bytes += ascii ? value.length : byteLength(value);
    if (bytes > MAX_BYTES)
      throw new JsonToolError('Formatted output exceeds 1 MiB');
    outputLength += value.length;
    parts.push(value);
    if (parts.length >= 512) {
      chunks.push(parts.join(''));
      parts.length = 0;
    }
  };
  const newline = () => append('\n' + ' '.repeat(outputDepth * spaces));
  const emit = (kind, offset, length, isString = false) => {
    if (first) return;
    const raw = text.slice(offset, offset + length);
    const ascii = !isString;
    if (mode === 'minify') {
      append(raw, ascii);
      return;
    }
    if (kind === 'close') {
      outputDepth--;
      if (!previousOpen) newline();
    } else if (previousOpen) newline();
    if (shouldMap) {
      const tokenEnd = offset + length;
      if (
        mappedStart === undefined &&
        selection.start < text.length &&
        selection.start <= tokenEnd
      )
        mappedStart = outputLength + Math.max(0, selection.start - offset);
      if (
        mappedEnd === undefined &&
        selection.end < text.length &&
        selection.end <= tokenEnd
      )
        mappedEnd = outputLength + Math.max(0, selection.end - offset);
    }
    append(raw, ascii);
    if (kind === 'open') outputDepth++;
    else if (kind === 'comma') newline();
    else if (kind === 'colon') append(' ');
    previousOpen = kind === 'open';
  };
  const begin = offset => {
    if (++depth > 128)
      throw new JsonToolError('Nesting exceeds 128 levels', offset, text);
    if (++nodes > (maxNodes ?? Infinity))
      throw new JsonToolError(
        'Document has too many values to query',
        offset,
        text,
      );
  };
  visit(
    text,
    {
      onObjectBegin(offset, length) {
        begin(offset);
        emit('open', offset, length);
      },
      onObjectProperty(_property, offset, length) {
        emit('value', offset, length, true);
      },
      onObjectEnd(offset, length) {
        depth--;
        emit('close', offset, length);
      },
      onArrayBegin(offset, length) {
        begin(offset);
        emit('open', offset, length);
      },
      onArrayEnd(offset, length) {
        depth--;
        emit('close', offset, length);
      },
      onLiteralValue(_value, offset, length) {
        if (++nodes > (maxNodes ?? Infinity))
          throw new JsonToolError(
            'Document has too many values to query',
            offset,
            text,
          );
        if (first) return;
        emit('value', offset, length, text.charCodeAt(offset) === 34);
      },
      onSeparator(character, offset, length) {
        emit(character === ',' ? 'comma' : 'colon', offset, length);
      },
      onError(code, offset) {
        first ??= new JsonSyntaxError(code, offset, text);
      },
    },
    {
      allowTrailingComma: false,
      disallowComments: true,
      allowEmptyContent: false,
    },
  );
  if (first) throw first;
  if (parts.length) chunks.push(parts.join(''));
  const formatted = chunks.length ? chunks.join('') : '';
  if (!shouldMap || formatted === text)
    return {text: formatted, selection, nodes};
  return {
    text: formatted,
    selection: {
      ...selection,
      start: mappedStart ?? formatted.length,
      end: mappedEnd ?? formatted.length,
    },
    nodes,
  };
}
/** Token-preserving formatting: large integers, exponents, escapes, duplicate keys
 * and ordering are never round-tripped through JS numbers or object properties. */
export function formatDocument(text, spaces = 2, selection) {
  return parseFormat(text, {mode: 'format', spaces, selection});
}
export function transform(text, mode = 'format', spaces = 2) {
  return parseFormat(text, {mode, spaces}).text;
}
