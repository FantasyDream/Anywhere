import {visit} from 'jsonc-parser';
import {JSONPathJS} from 'jsonpath-js';
import {validate, transform, formatDocument, MAX_BYTES} from './json.mjs';
import {calculate} from './javascript.mjs';
import {
  QueryError,
  MAX_QUERY_LENGTH,
  formula,
  exactNumber,
} from './expression.mjs';
import {utf8Length} from './text.mjs';
export {QueryError, MAX_QUERY_LENGTH} from './expression.mjs';

const MAX_VALUES = 50000,
  MAX_MATCHES = 10000,
  MAX_VISITS = 200000;
const JSON_OPTIONS = {
  allowTrailingComma: false,
  disallowComments: true,
  allowEmptyContent: false,
};

function buildDocument(text, checkNumbers = false) {
  let root;
  let imprecise = false;
  const stack = [];
  const attach = value => {
    if (!stack.length) {
      root = value;
      return;
    }
    const frame = stack[stack.length - 1];
    if (frame.array) frame.value.push(value);
    else frame.value[frame.key] = value;
  };
  visit(
    text,
    {
      onObjectBegin() {
        const value = Object.create(null);
        attach(value);
        stack.push({value, array: false, key: undefined});
      },
      onObjectProperty(key) {
        stack[stack.length - 1].key = key;
      },
      onObjectEnd() {
        stack.pop();
      },
      onArrayBegin() {
        const value = [];
        attach(value);
        stack.push({value, array: true, key: undefined});
      },
      onArrayEnd() {
        stack.pop();
      },
      onLiteralValue(value, offset, length) {
        if (
          checkNumbers &&
          typeof value === 'number' &&
          !exactNumber(text.slice(offset, offset + length))
        )
          imprecise = true;
        attach(value);
      },
    },
    JSON_OPTIONS,
  );
  return {data: root, imprecise};
}

function simplePathSegments(query) {
  const root = query.rootNode;
  if (!root || root.type !== 'Root' || !Array.isArray(root.segments))
    return undefined;
  const segments = [];
  for (const segment of root.segments) {
    if (!Array.isArray(segment) || segment.length !== 1) return undefined;
    const selector = segment[0];
    if (
      (selector?.type === 'MemberNameShorthand' ||
        selector?.type === 'NameSelector') &&
      typeof selector.member === 'string'
    )
      segments.push(selector.member);
    else if (
      selector?.type === 'IndexSelector' &&
      Number.isSafeInteger(selector.index) &&
      selector.index >= 0
    )
      segments.push(selector.index);
    else return undefined;
  }
  return segments;
}

function pathIsPrefix(path, segments) {
  if (path.length > segments.length) return false;
  for (let index = 0; index < path.length; index++)
    if (path[index] !== segments[index]) return false;
  return true;
}

function extractSimpleFragment(text, segments) {
  let found;
  const containers = [];
  const begin = (offset, pathSupplier) => {
    const path = pathSupplier();
    const prefix = pathIsPrefix(path, segments);
    if (prefix && path.length < segments.length) found = undefined;
    const matched = prefix && path.length === segments.length;
    containers.push(matched ? offset : undefined);
    if (matched || !prefix) return false;
  };
  const end = (offset, length) => {
    const start = containers.pop();
    if (start !== undefined) found = {start, end: offset + length};
  };
  visit(
    text,
    {
      onObjectBegin(offset, _length, _line, _column, pathSupplier) {
        return begin(offset, pathSupplier);
      },
      onArrayBegin(offset, _length, _line, _column, pathSupplier) {
        return begin(offset, pathSupplier);
      },
      onObjectEnd: end,
      onArrayEnd: end,
      onLiteralValue(_value, offset, length, _line, _column, pathSupplier) {
        const path = pathSupplier();
        if (!pathIsPrefix(path, segments)) return;
        if (path.length < segments.length) {
          found = undefined;
          return;
        }
        found = {start: offset, end: offset + length};
      },
    },
    JSON_OPTIONS,
  );
  return found ? text.slice(found.start, found.end) : undefined;
}

function querySegments(text, query, checkNumbers) {
  const document = buildDocument(text, checkNumbers);
  if (checkNumbers && document.imprecise)
    throw new QueryError(
      'Numeric filters would lose precision. Select these values by path instead.',
    );
  const matches = query.pathSegments(bounded(document.data));
  if (matches.length > MAX_MATCHES)
    throw new QueryError('More than 10,000 matches. Use a more specific path.');
  return matches.map(match => match.segments);
}

function extractSegments(text, segments) {
  const targets = new Set(segments.map(item => JSON.stringify(item)));
  const locations = new Map();
  const open = [];
  const begin = (offset, pathSupplier) => {
    const key = JSON.stringify(pathSupplier());
    open.push(targets.has(key) ? {key, start: offset} : undefined);
  };
  const end = (offset, length) => {
    const frame = open.pop();
    if (frame)
      locations.set(frame.key, {start: frame.start, end: offset + length});
  };
  visit(
    text,
    {
      onObjectBegin(offset, _length, _line, _column, pathSupplier) {
        begin(offset, pathSupplier);
      },
      onArrayBegin(offset, _length, _line, _column, pathSupplier) {
        begin(offset, pathSupplier);
      },
      onObjectEnd: end,
      onArrayEnd: end,
      onLiteralValue(_value, offset, length, _line, _column, pathSupplier) {
        const key = JSON.stringify(pathSupplier());
        if (targets.has(key))
          locations.set(key, {start: offset, end: offset + length});
      },
    },
    JSON_OPTIONS,
  );
  return segments.map(item => {
    const location = locations.get(JSON.stringify(item));
    if (!location)
      throw new QueryError('The selected value is no longer available');
    return text.slice(location.start, location.end);
  });
}

function queryPolicy(query) {
  let nodes = 0,
    numericComparison = false;
  function inspect(ast) {
    if (!ast || typeof ast !== 'object') return;
    if (++nodes > 256) throw new QueryError('JSONPath is too complex');
    if (ast.type === 'FunctionExpr' && ['match', 'search'].includes(ast.name)) {
      throw new QueryError('Regular-expression filters are not supported');
    }
    if (ast.type === 'ComparisonExpr') {
      const operands = [ast.left, ast.right];
      numericComparison ||=
        operands.some(
          item => item.type === 'Literal' && typeof item.member === 'number',
        ) || operands.every(item => item.type !== 'Literal');
    }
    for (const child of Object.values(ast)) inspect(child);
  }
  inspect(query.rootNode);
  return numericComparison;
}

function checkLiterals(path) {
  // Mask quoted names/strings before checking numeric literals and indices.
  let plain = '',
    quote = '',
    escaped = false;
  for (const char of path) {
    if (quote) {
      plain += ' ';
      if (escaped) escaped = false;
      else if (char === '\\') escaped = true;
      else if (char === quote) quote = '';
    } else if (char === '"' || char === "'") {
      quote = char;
      plain += ' ';
    } else plain += char;
  }
  for (const token of plain.matchAll(
    /(^|[^\w$.])(-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?)(?=$|[^\w.])/g,
  )) {
    if (!exactNumber(token[2]))
      throw new QueryError(
        'JSONPath numeric literal exceeds numeric precision',
      );
  }
}

function bounded(data) {
  let visits = 0;
  const proxies = new WeakMap();
  function spend(count = 1) {
    if ((visits += count) > MAX_VISITS)
      throw new QueryError('Query is too expensive. Use a more specific path.');
  }
  function wrap(value) {
    if (value === null || typeof value !== 'object') return value;
    if (!proxies.has(value))
      proxies.set(
        value,
        new Proxy(value, {
          get(target, key, receiver) {
            spend();
            return wrap(Reflect.get(target, key, receiver));
          },
          has(target, key) {
            spend();
            return Reflect.has(target, key);
          },
          ownKeys(target) {
            const keys = Reflect.ownKeys(target);
            spend(keys.length);
            return keys;
          },
        }),
      );
    return proxies.get(value);
  }
  return wrap(data);
}

/** One compiled query and successful formatted text are retained, never JSON trees. */
export class QueryEngine {
  #path;
  #query;
  #simple;
  #formatted;
  #spaces;
  #validatedText;
  #validatedNodes;
  #numericComparison;
  clear() {
    this.#path =
      this.#query =
      this.#simple =
      this.#formatted =
      this.#spaces =
      this.#validatedText =
      this.#validatedNodes =
      this.#numericComparison =
        undefined;
  }
  adoptFormatted(text, spaces = 2) {
    this.#formatted = text;
    this.#spaces = spaces;
    this.#validatedText = undefined;
    this.#validatedNodes = undefined;
  }
  // Editing only the formula must not validate/format the entire JSON again.
  // Retain one successful formatted value, never the editor's caret or history.
  format(text, spaces = 2, selection) {
    if (text === this.#formatted && spaces === this.#spaces)
      return {text, selection};
    this.#formatted =
      this.#spaces =
      this.#validatedText =
      this.#validatedNodes =
        undefined;
    const result = formatDocument(text, spaces, selection);
    this.#formatted = result.text;
    this.#spaces = spaces;
    this.#validatedText = result.text;
    this.#validatedNodes = result.nodes;
    return {text: result.text, selection: result.selection};
  }
  evaluate(text, path = '', spaces = 2, mode = 'jsonpath') {
    if (!['jsonpath', 'javascript'].includes(mode))
      throw new QueryError('Unknown formula mode');
    path = formula(path, mode);
    if (path.length > MAX_QUERY_LENGTH)
      throw new QueryError('JSONPath exceeds 1,024 characters');
    // The root alone is a formatting request. Reuse the token-preserving text
    // so the default copy never round-trips the document through JS values.
    if (path === 'this' || path === '$') {
      return {output: this.format(text, spaces).text, count: 1};
    }
    const nodes =
      text === this.#validatedText
        ? this.#validatedNodes
        : validate(text, {maxNodes: MAX_VALUES});
    if (nodes > MAX_VALUES)
      throw new QueryError('Document has too many values to query');
    if (mode === 'javascript')
      return calculate(buildDocument(text, true), path, spaces);
    if (path !== this.#path) {
      this.#path =
        this.#query =
        this.#simple =
        this.#numericComparison =
          undefined;
      checkLiterals(path);
      try {
        this.#query = new JSONPathJS(path);
      } catch {
        throw new QueryError('Invalid JSONPath expression');
      }
      this.#numericComparison = queryPolicy(this.#query);
      this.#simple = simplePathSegments(this.#query);
      this.#path = path;
    }
    if (this.#simple !== undefined) {
      const fragment = extractSimpleFragment(text, this.#simple);
      return {
        output: transform(fragment ?? '[]', 'format', spaces),
        count: fragment === undefined ? 0 : 1,
      };
    }
    const matches = querySegments(text, this.#query, this.#numericComparison);
    if (!matches.length) return {output: '[]', count: 0};
    const fragments = extractSegments(text, matches);
    let bytes = 2;
    for (const fragment of fragments) {
      bytes += utf8Length(fragment) + 1;
      if (bytes > MAX_BYTES) throw new QueryError('Query result exceeds 1 MiB');
    }
    const raw =
      fragments.length === 1 ? fragments[0] : `[${fragments.join(',')}]`;
    return {output: transform(raw, 'format', spaces), count: fragments.length};
  }
}
export function autoFormat(text, spaces = 2, selection) {
  const result = formatDocument(text, spaces, selection);
  return {text: result.text, selection: result.selection};
}
