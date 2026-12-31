import gts from 'gts';
import globals from 'globals';
import {fileURLToPath} from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));

export default [
  ...gts,
  {
    files: ['**/*.{js,mjs,ts}'],
    languageOptions: {globals: globals.browser},
    rules: {'prettier/prettier': ['error', {}, {usePrettierrc: true}]},
  },
  {
    files: ['**/test/**/*.mjs', '**/tools/**/*.mjs', '**/build.mjs'],
    languageOptions: {globals: globals.node},
  },
  {
    files: ['**/*.cjs'],
    languageOptions: {globals: globals.node, sourceType: 'commonjs'},
  },
  {
    files: [
      'plugins/examples/background-context/**/*.ts',
      'plugins/plugin-sdk/templates/background/**/*.ts',
      'plugins/plugin-sdk/templates/native/**/*.ts',
      'plugins/plugin-sdk/templates/list/**/*.ts',
    ],
    languageOptions: {
      parserOptions: {
        project: './scripts/code-style/tsconfig-plugins.json',
        tsconfigRootDir: root,
      },
    },
  },
  {
    files: ['plugins/plugin-sdk/src/**/*.ts'],
    languageOptions: {
      parserOptions: {
        project: './plugins/plugin-sdk/tsconfig.json',
        tsconfigRootDir: root,
      },
    },
  },
];
