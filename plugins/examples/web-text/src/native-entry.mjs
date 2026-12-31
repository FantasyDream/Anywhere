import {
  definePlugin,
  readText,
  workspace,
  writeText,
} from '@anywhere/sdk/native';

const PLUGIN_ID = 'dev.example.text-pad';
const PLUGIN_NAME = 'Text Pad';

function utf8Bytes(text) {
  let bytes = 0;
  for (let index = 0; index < text.length; index++) {
    const code = text.charCodeAt(index);
    if (code < 0x80) bytes += 1;
    else if (code < 0x800) bytes += 2;
    else if (code >= 0xd800 && code <= 0xdbff && index + 1 < text.length) {
      const next = text.charCodeAt(index + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        bytes += 4;
        index++;
      } else {
        bytes += 3;
      }
    } else {
      bytes += 3;
    }
  }
  return bytes;
}

function openWorkspace(event) {
  return {
    source: event.input?.text,
    mode: event.mode ?? 'inspect',
  };
}

function compute(event) {
  const source = readText(event.request.source);
  const characters = Array.from(source).length;
  const lines = source.length === 0 ? 0 : source.split(/\r\n|\r|\n/).length;
  const words = source.trim() ? source.trim().split(/\s+/).length : 0;
  const bytes = utf8Bytes(source);
  const cleaned =
    event.request.mode === 'clean'
      ? source
          .split(/\r\n|\r|\n/)
          .map(line => line.trimEnd())
          .join('\n')
          .trim()
      : source;
  return {
    output: writeText(cleaned),
    count: characters,
    blocks: [
      {
        type: 'metrics',
        title: 'Summary',
        items: [
          {label: 'Characters', value: String(characters)},
          {label: 'Words', value: String(words)},
          {label: 'Lines', value: String(lines)},
          {label: 'UTF-8 Bytes', value: String(bytes)},
        ],
      },
      {
        type: 'badges',
        items: [
          event.request.mode === 'clean' ? 'trimmed' : 'inspect',
          'native-workspace',
        ],
      },
    ],
  };
}

export default definePlugin({
  id: PLUGIN_ID,
  name: PLUGIN_NAME,
  permissions: ['context.read', 'clipboard.writeText'],
  contextTypes: ['core.text'],
  commands: [
    workspace('open', {
      title: PLUGIN_NAME,
      localizedTitles: {zh: '文本草稿示例'},
      keywords: ['text', 'scratchpad', 'pad', 'count'],
      accepts: ['core.text'],
      inputPolicy: 'optional',
      debounceMs: 120,
      modes: [
        {id: 'inspect', title: 'Inspect', prefix: ''},
        {id: 'clean', title: 'Trim Lines', prefix: ''},
      ],
      actions: [{id: 'copy', title: 'Copy Result', kind: 'copyResult'}],
      onOpen: openWorkspace,
      onCompute: compute,
    }),
  ],
});
