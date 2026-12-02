import js from '@eslint/js';
import vue from 'eslint-plugin-vue';
import { defineConfig } from 'eslint/config';
import globals from 'globals';
import tseslint from 'typescript-eslint';

// Luxon only: enforced here, not by review.
export const luxonOnly = {
  rules: {
    'no-restricted-imports': [
      'error',
      {
        paths: ['date-fns', 'dayjs', 'moment', 'moment-timezone'].map((name) => ({
          name,
          message: 'Use luxon.',
        })),
      },
    ],
    'no-restricted-syntax': [
      'error',
      {
        selector: "CallExpression[callee.property.name='getTime']",
        message: 'Use luxon (DateTime#toMillis).',
      },
      {
        selector: "CallExpression[callee.object.name='Date'][callee.property.name='now']",
        message: 'Use luxon (DateTime.now()).',
      },
      {
        selector: 'VariableDeclarator[id.name=/_MS$/]',
        message: 'Use a luxon Duration instead of a *_MS number.',
      },
    ],
  },
};

export default defineConfig(
  {
    ignores: [
      '**/node_modules/**',
      '**/dist/**',
      '**/.output/**',
      '**/.nuxt/**',
      '**/.next/**',
      'apps/web/out/**',
      '**/.wrangler/**',
      '**/next-env.d.ts',
      '**/.wxt/**',
      '**/.turbo/**',
      '**/generated/**',
      'worktrees/**',
      '**/test-results/**',
      '**/playwright-report/**',
    ],
  },
  js.configs.recommended,
  tseslint.configs.recommended,
  vue.configs['flat/essential'],
  {
    files: ['**/*.vue'],
    languageOptions: { parserOptions: { parser: tseslint.parser } },
  },
  {
    languageOptions: { globals: { ...globals.node, ...globals.browser } },
    rules: {
      '@typescript-eslint/no-unused-vars': ['error', { argsIgnorePattern: '^_' }],
    },
  },
  {
    // TypeScript checks names itself.
    files: ['**/*.ts', '**/*.vue'],
    rules: { 'no-undef': 'off' },
  },
  {
    // Route, layout and root components are named by their file.
    files: ['**/App.vue'],
    rules: { 'vue/multi-word-component-names': 'off' },
  },
  luxonOnly,
);
