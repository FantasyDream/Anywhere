import {decodeDocument, prepareJsonAction} from './actions.mjs';
import {QueryError, QueryEngine} from './query.mjs';
import {highlightJson} from './highlight.mjs';

function selection(value) {
  if (
    !value ||
    !Number.isSafeInteger(value.start) ||
    !Number.isSafeInteger(value.end)
  )
    return undefined;
  return {
    start: value.start,
    end: value.end,
    direction: ['forward', 'backward', 'none'].includes(value.direction)
      ? value.direction
      : 'none',
  };
}

function diagnostic(error, target) {
  const message =
    typeof error === 'string'
      ? error
      : typeof error?.message === 'string'
        ? error.message
        : '';
  if (
    error === null ||
    error === undefined ||
    /out of memory|memory limit/i.test(message)
  ) {
    return {
      target,
      code: 'MEMORY_LIMIT',
      message: 'Native plugin memory limit exceeded',
    };
  }
  const result = {
    target,
    message: error instanceof Error ? error.message : String(error),
  };
  if (typeof error?.syntax === 'string') result.code = error.syntax;
  else if (error instanceof QueryError) result.code = 'QUERY_ERROR';
  if (Number.isSafeInteger(error?.line)) result.line = error.line;
  if (Number.isSafeInteger(error?.column)) result.column = error.column;
  return result;
}

function highlight(text) {
  const spans = highlightJson(text);
  if (!spans?.length) return undefined;
  return spans.map(span => {
    let kind = span.color;
    if (kind === 'literal') {
      kind = text.slice(span.start, span.end) === 'null' ? 'null' : 'boolean';
    }
    return {start: span.start, end: span.end, kind};
  });
}

/** Decode a launch document for manual editing, retaining invalid input as-is. */
export function openWorkspace(source) {
  if (typeof source !== 'string' || source.length === 0) return null;
  try {
    return decodeDocument(source).text;
  } catch {
    return source;
  }
}

/** Only a whole-document replacement may consume an escaped container paste. */
export function prepareWorkspacePaste(text, wholeDocument) {
  if (!wholeDocument || typeof text !== 'string' || !text)
    return {consumed: false};
  try {
    const document = decodeDocument(text);
    if (!document.escaped || document.text === text) return {consumed: false};
    return {consumed: true, replacement: document.text};
  } catch {
    return {consumed: false};
  }
}

/** Compute one display document. A formatting success is preserved when a formula fails. */
export function computeWorkspace({
  source,
  mode = 'javascript',
  formula = '',
  spaces = 2,
  selection: requestedSelection,
  sourceFormatted = false,
}) {
  const engine = new QueryEngine();
  const indent = spaces === 4 ? 4 : 2;
  let displayed = source;
  let formatted;
  let mappedSelection;
  if (sourceFormatted) {
    engine.adoptFormatted(source, indent);
  } else {
    try {
      const formattedResult = engine.format(
        source,
        indent,
        selection(requestedSelection),
      );
      displayed = formattedResult.text;
      if (displayed !== source) {
        formatted = displayed;
        mappedSelection = selection(formattedResult.selection);
      }
    } catch (error) {
      const spans = highlight(source);
      return {
        ...(spans ? {spans} : {}),
        diagnostic: diagnostic(error, 'input'),
      };
    }
  }
  const spans = highlight(displayed);
  try {
    const result = engine.evaluate(displayed, formula, indent, mode);
    const outputSpans = highlight(result.output);
    return {
      ...(formatted !== undefined ? {formatted} : {}),
      ...(mappedSelection ? {selection: mappedSelection} : {}),
      output: result.output,
      count: result.count,
      ...(spans ? {spans} : {}),
      ...(outputSpans ? {outputSpans} : {}),
    };
  } catch (error) {
    return {
      ...(formatted !== undefined ? {formatted} : {}),
      ...(mappedSelection ? {selection: mappedSelection} : {}),
      ...(spans ? {spans} : {}),
      diagnostic: diagnostic(error, 'formula'),
    };
  }
}

export function workspaceAction(source, actionId, spaces = 2) {
  return prepareJsonAction(source, actionId, spaces === 4 ? 4 : 2);
}
