import {
  definePlugin,
  readText,
  workspace,
  writeText,
} from '@anywhere/sdk/native';

function contextText(context) {
  if (!context) return null;
  if (context.text) return readText(context.text);
  if (typeof context.value === 'string') return context.value;
  return null;
}

function transform(text, mode) {
  return mode === 'lower' ? text.toLowerCase() : text.toUpperCase();
}

function onOpen(event) {
  const text = contextText(event.context);
  return text === null ? {} : {source: writeText(text), mode: event.mode};
}

function onCompute(event) {
  const request = event.request;
  const text = readText(request.source);
  return {
    output: writeText(transform(text, request.mode)),
    spans: [],
  };
}

function onAction(event) {
  const source =
    event.source !== undefined
      ? readText(event.source)
      : event.output !== undefined
        ? readText(event.output)
        : '';
  const text =
    event.actionId === 'copy-upper' ? transform(source, 'upper') : source;
  return {copied: writeText(text)};
}

export default definePlugin({
  id: 'dev.example.native-text-transform',
  name: 'Text Transform',
  permissions: ['context.read', 'clipboard.writeText'],
  contextTypes: ['core.text'],
  commands: [
    workspace('transform', {
      title: 'Text Transform',
      localizedTitles: {
        en: 'Text Transform',
        zh: '文本转换',
      },
      keywords: ['text', 'uppercase', 'lowercase', 'transform', '大小写'],
      accepts: ['core.text'],
      inputPolicy: 'optional',
      modes: [
        {
          id: 'upper',
          title: 'UPPERCASE',
          localizedTitles: {en: 'UPPERCASE', zh: '大写'},
          prefix: '',
        },
        {
          id: 'lower',
          title: 'lowercase',
          localizedTitles: {en: 'lowercase', zh: '小写'},
          prefix: '',
        },
      ],
      actions: [
        {
          id: 'copy-upper',
          title: 'Copy uppercase',
          localizedTitles: {
            en: 'Copy uppercase',
            zh: '复制大写结果',
          },
          kind: 'plugin',
        },
        {
          id: 'copy-result',
          title: 'Copy result',
          localizedTitles: {
            en: 'Copy result',
            zh: '复制结果',
          },
          kind: 'copyResult',
        },
      ],
      debounceMs: 300,
      onOpen,
      onCompute,
      onAction,
    }),
  ],
});
