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

function toTitleCase(text) {
  return text.replace(/\p{L}+/gu, word => {
    const chars = Array.from(word);
    if (chars.length === 0) return word;
    return chars[0].toUpperCase() + chars.slice(1).join('').toLowerCase();
  });
}

function splitGraphemes(text) {
  if (typeof Intl !== 'undefined' && typeof Intl.Segmenter === 'function') {
    const segmenter = new Intl.Segmenter(undefined, {granularity: 'grapheme'});
    return Array.from(segmenter.segment(text), item => item.segment);
  }
  const clusters = [];
  for (const ch of text) {
    if (clusters.length > 0 && /\p{M}|\u200d|\ufe0f/u.test(ch)) {
      clusters[clusters.length - 1] += ch;
    } else if (
      clusters.length > 0 &&
      clusters[clusters.length - 1].endsWith('\u200d')
    ) {
      clusters[clusters.length - 1] += ch;
    } else {
      clusters.push(ch);
    }
  }
  return clusters;
}

function reverseGraphemeText(text) {
  const eol = text.includes('\r\n') ? '\r\n' : '\n';
  return text
    .split(/\r\n|\n|\r/)
    .map(line => splitGraphemes(line).reverse().join(''))
    .join(eol);
}

function cleanBlankLines(text) {
  const eol = text.includes('\r\n') ? '\r\n' : '\n';
  return text
    .split(/\r\n|\n/)
    .filter(line => line.trim().length > 0)
    .join(eol);
}

function transform(text, mode) {
  switch (mode) {
    case 'lower':
      return text.toLowerCase();
    case 'title':
      return toTitleCase(text);
    case 'reverse':
      return reverseGraphemeText(text);
    case 'clean':
      return cleanBlankLines(text);
    case 'upper':
    default:
      return text.toUpperCase();
  }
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
      keywords: [
        'text',
        'uppercase',
        'lowercase',
        'titlecase',
        'reverse',
        'clean',
        'transform',
        '大小写',
        '反转',
        '空行',
      ],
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
        {
          id: 'title',
          title: 'Title Case',
          localizedTitles: {en: 'Title Case', zh: '标题格式'},
          prefix: '',
        },
        {
          id: 'reverse',
          title: 'Reverse',
          localizedTitles: {en: 'Reverse', zh: '反转文字'},
          prefix: '',
        },
        {
          id: 'clean',
          title: 'Clean Lines',
          localizedTitles: {en: 'Clean Lines', zh: '清除空行'},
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
