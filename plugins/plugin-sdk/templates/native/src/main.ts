import {
  definePlugin,
  readText,
  workspace,
  writeText,
} from '@anywhere/sdk/native';

const PLUGIN_ID = 'dev.example.native-text';
const PLUGIN_NAME = 'Native Text';

export default definePlugin({
  id: PLUGIN_ID,
  name: PLUGIN_NAME,
  permissions: ['context.read', 'clipboard.writeText'],
  contextTypes: ['core.text'],
  commands: [
    workspace('open', {
      title: PLUGIN_NAME,
      keywords: ['text', 'native', 'workspace'],
      accepts: ['core.text'],
      inputPolicy: 'optional',
      modes: [{id: 'text', title: 'Text', prefix: ''}],
      actions: [{id: 'copy-result', title: 'Copy result', kind: 'copyResult'}],
      debounceMs: 150,
      onOpen: event => {
        if (event.event !== 'open' && event.event !== 'contextChanged')
          return {};
        const source = event.context?.text;
        return source ? {source, mode: 'text'} : {mode: 'text'};
      },
      onCompute: event => {
        if (event.event !== 'compute') return {};
        const text = readText(event.request.source).toUpperCase();
        return {output: writeText(text)};
      },
    }),
  ],
});
