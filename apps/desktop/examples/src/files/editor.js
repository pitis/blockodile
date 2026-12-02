// The CodeMirror the files example inlines (`build.mjs`): what its page uses, on `window.cm`.
import { indentWithTab } from '@codemirror/commands';
import { css } from '@codemirror/lang-css';
import { html } from '@codemirror/lang-html';
import { javascript } from '@codemirror/lang-javascript';
import { json } from '@codemirror/lang-json';
import { markdown } from '@codemirror/lang-markdown';
import { python } from '@codemirror/lang-python';
import { rust } from '@codemirror/lang-rust';
import { HighlightStyle, syntaxHighlighting } from '@codemirror/language';
import { EditorState, Transaction } from '@codemirror/state';
import { keymap } from '@codemirror/view';
import { tags } from '@lezer/highlight';
import { EditorView, basicSetup } from 'codemirror';

window.cm = {
  EditorView,
  EditorState,
  Transaction,
  basicSetup,
  keymap,
  indentWithTab,
  HighlightStyle,
  syntaxHighlighting,
  tags,
  languages: { css, html, javascript, json, markdown, python, rust },
};
