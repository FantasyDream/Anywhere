import {
  command,
  definePlugin,
  readStorage,
  readText,
  resolver,
  workspace,
  writeText,
} from '@anywhere/sdk/native';
import {resolveJsonContexts} from './contexts.mjs';
import {
  computeWorkspace,
  openWorkspace,
  prepareWorkspacePaste,
  workspaceAction,
} from './native.mjs';

function resolveJson(context) {
  if (!context.text) return [];
  return resolveJsonContexts({kind: 'text', text: readText(context.text)});
}

function openJsonWorkspace({context}) {
  if (!context?.text) return {};
  const opened = openWorkspace(readText(context.text));
  return opened === null ? {} : {source: writeText(opened)};
}

function pasteJsonWorkspace({source, wholeDocument}) {
  const result = prepareWorkspacePaste(readText(source), wholeDocument);
  if (!result.consumed) return {consumed: false};
  return {consumed: true, replacement: writeText(result.replacement)};
}

async function computeJsonWorkspace({request}) {
  const source = readText(request.source);
  const result = computeWorkspace({
    source,
    mode: request.mode,
    formula: request.formula,
    spaces: request.indentation,
    selection: request.selection,
    sourceFormatted: request.sourceFormatted,
  });
  const reply = {};
  let formattedHandle;
  if (result.formatted !== undefined) {
    formattedHandle = writeText(result.formatted);
    reply.formatted = formattedHandle;
  }
  if (result.selection !== undefined) reply.selection = result.selection;
  if (result.output !== undefined) {
    if (formattedHandle !== undefined && result.output === result.formatted) {
      reply.output = formattedHandle;
    } else if (result.output === source) {
      reply.output = request.source;
    } else {
      reply.output = writeText(result.output);
    }
  }
  if (result.count !== undefined) reply.count = result.count;
  if (result.spans !== undefined) reply.spans = result.spans;
  if (result.outputSpans !== undefined) reply.outputSpans = result.outputSpans;
  if (result.diagnostic !== undefined)
    reply.diagnostics = [
      {
        ...result.diagnostic,
        code: result.diagnostic.code ?? 'QUERY_ERROR',
      },
    ];
  return reply;
}

function actJsonWorkspace({source, actionId, indentation}) {
  return {
    copied: writeText(workspaceAction(readText(source), actionId, indentation)),
  };
}

async function readIndent() {
  try {
    return (await readStorage('indent')) === 4 ? 4 : 2;
  } catch (error) {
    if (error?.code !== 'STORAGE_UNAVAILABLE') throw error;
    return 2;
  }
}

async function copyJsonCommand(context, id) {
  if (!context.text) throw new Error('The command requires JSON context');
  const source = readText(context.text);
  const spaces = await readIndent();
  return {copied: writeText(workspaceAction(source, id, spaces))};
}

export async function copyFormatted(event) {
  return copyJsonCommand(event, 'copy-format');
}

export async function copyMinified(event) {
  return copyJsonCommand(event, 'copy-minify');
}

export async function copyEscaped(event) {
  return copyJsonCommand(event, 'copy-escaped');
}

const plugin = definePlugin({
  id: 'dev.anywhere.json-workspace',
  name: 'JSON Workspace',
  permissions: ['context.read', 'clipboard.writeText', 'storage.local'],
  contextTypes: ['core.text', 'plugin.dev.anywhere.json-workspace.json'],
  storageKeys: ['indent'],
  resolvers: [
    resolver(
      'json-document',
      ['core.text'],
      ['plugin.dev.anywhere.json-workspace.json'],
      resolveJson,
    ),
  ],
  commands: [
    workspace('open', {
      title: 'JSON Workspace',
      localizedTitles: {
        en: 'JSON Workspace',
        zh: 'JSON 工作台',
      },
      keywords: [
        'json',
        'jsonpath',
        'javascript',
        'query',
        'format',
        '格式化',
        '查询',
      ],
      accepts: ['plugin.dev.anywhere.json-workspace.json'],
      inputPolicy: 'optional',
      modes: [
        {
          id: 'javascript',
          prefix: 'this',
          title: 'JavaScript',
          localizedTitles: {en: 'JavaScript', zh: 'JavaScript'},
        },
        {
          id: 'jsonpath',
          prefix: '$',
          title: 'JSONPath',
          localizedTitles: {en: 'JSONPath', zh: 'JSONPath'},
        },
      ],
      actions: [
        {
          id: 'copy-format',
          kind: 'plugin',
          title: 'Copy formatted',
          localizedTitles: {en: 'Copy formatted', zh: '复制格式化'},
        },
        {
          id: 'copy-minify',
          kind: 'plugin',
          title: 'Copy minified',
          localizedTitles: {en: 'Copy minified', zh: '复制压缩'},
        },
        {
          id: 'copy-escaped',
          kind: 'plugin',
          title: 'Copy escaped',
          localizedTitles: {en: 'Copy escaped', zh: '复制转义'},
        },
        {
          id: 'copy-result',
          kind: 'copyResult',
          title: 'Copy result',
          localizedTitles: {en: 'Copy result', zh: '复制结果'},
        },
      ],
      debounceMs: 300,
      onOpen: openJsonWorkspace,
      onPaste: pasteJsonWorkspace,
      onCompute: computeJsonWorkspace,
      onAction: actJsonWorkspace,
    }),
    command('copy-format', {
      title: 'Copy Formatted JSON',
      localizedTitles: {
        en: 'Copy Formatted JSON',
        zh: '复制格式化 JSON',
      },
      keywords: ['json', 'copy', 'format', '复制格式化JSON'],
      accepts: ['plugin.dev.anywhere.json-workspace.json'],
      inputPolicy: 'required',
      handler: copyFormatted,
    }),
    command('copy-minify', {
      title: 'Copy Minified JSON',
      localizedTitles: {
        en: 'Copy Minified JSON',
        zh: '复制压缩 JSON',
      },
      keywords: ['json', 'copy', 'minify', 'compact', '复制压缩JSON'],
      accepts: ['plugin.dev.anywhere.json-workspace.json'],
      inputPolicy: 'required',
      handler: copyMinified,
    }),
    command('copy-escaped', {
      title: 'Copy Escaped JSON',
      localizedTitles: {
        en: 'Copy Escaped JSON',
        zh: '复制转义 JSON',
      },
      keywords: ['json', 'copy', 'escape', '复制转义JSON'],
      accepts: ['plugin.dev.anywhere.json-workspace.json'],
      inputPolicy: 'required',
      handler: copyEscaped,
    }),
  ],
});

export default plugin;
