import { evaluateFileName, evaluateSecrets, type Policy } from '@blockodile/core';
import type { GuardMessage } from './messages';
import { showNotice } from './notice';

// A cap on what one upload costs the page; a secret deeper in a big file isn't found.
const READ_LIMIT = 512 * 1024;
const ORPHANED = " Reload this page: Blockodile was updated, so this block wasn't logged.";

type Send = (message: GuardMessage) => boolean;
export type FileCheck =
  | { decision: 'allow' }
  | { decision: 'block'; rule: string; kind: 'secret' | 'file'; what: string };

const noun = (event: Event) => (event.type === 'paste' ? 'paste' : 'upload');

/** The real target: a window listener sees a shadow root's host instead of the input inside. */
const origin = (event: Event) => event.composedPath()[0] ?? event.target;

function stop(event: Event) {
  event.preventDefault();
  event.stopImmediatePropagation();
}

function blocked(send: Send, event: Event, kind: 'secret' | 'file', rule: string, what: string) {
  // The host's schema caps a rule at 200 characters.
  const sent = send({ type: 'log', kind, decision: 'block', rule: rule.slice(0, 200) });
  showNotice(`Blockodile blocked this ${noun(event)}: ${what}.${sent ? '' : ORPHANED}`);
}

function unchecked(event: Event, error: unknown) {
  console.warn('Blockodile: check failed', error);
  showNotice(`Blockodile couldn't check this ${noun(event)}, so it was blocked.`);
}

/** Every name first, then the start of each file. A file that can't be read rejects. */
export async function checkFiles(policy: Policy, files: File[]): Promise<FileCheck> {
  for (const file of files) {
    const named = evaluateFileName(policy, file.name);
    if (named.decision !== 'allow') {
      return {
        decision: 'block',
        rule: named.rule,
        kind: 'file',
        what: `${file.name} is a protected file`,
      };
    }
  }
  for (const file of files) {
    const found = evaluateSecrets(policy, await file.slice(0, READ_LIMIT).text());
    if (found.decision !== 'allow') {
      return {
        decision: 'block',
        rule: found.rule,
        kind: 'secret',
        what: `${file.name} holds a secret (${found.types.join(', ')})`,
      };
    }
  }
  return { decision: 'allow' };
}

/** The file input an `input` or `change` came from. A drop onto one is not it. */
function fileInputOf(event: Event) {
  const target = origin(event);
  const fromDialog = event.type === 'input' || event.type === 'change';
  return fromDialog && target instanceof HTMLInputElement && target.type === 'file' ? target : null;
}

/**
 * Holds a trusted upload back until its files are checked, then replays it or drops it. Any
 * non-allow verdict blocks, and so does a check that fails. An untrusted event is the replay (or
 * the page's own): never checked.
 */
export function guardFiles(
  policy: Policy,
  event: Event,
  files: File[],
  send: Send,
  replay: () => void,
): void {
  if (!event.isTrusted) return;
  stop(event);
  // At once, not on a block: a handler inside a shadow root gets the `change` that never reaches
  // the window, and would read the files while they are checked.
  const input = fileInputOf(event);
  if (input) input.value = '';
  void (async () => {
    try {
      const result = await checkFiles(policy, files);
      if (result.decision === 'allow') return replay();
      blocked(send, event, result.kind, result.rule, result.what);
    } catch (error) {
      unchecked(event, error);
    }
  })();
}

/**
 * An event the page takes as the original. Built now, not when the check ends: the clipboard and
 * drag data are gone by then. Its listeners see the files and nothing else of the original.
 */
function replayer(event: Event, files: File[]): () => void {
  const data = new DataTransfer();
  for (const file of files) data.items.add(file);
  const give = (input: HTMLInputElement) => {
    input.files = data.files;
    input.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
    input.dispatchEvent(new Event('change', { bubbles: true }));
  };
  const input = fileInputOf(event);
  if (input) return () => give(input);
  const target = origin(event) ?? document;
  const init = { bubbles: true, cancelable: true, composed: true };
  if (event.type === 'paste') {
    const clipboard = (event as ClipboardEvent).clipboardData;
    for (const type of clipboard?.types ?? []) {
      if (type !== 'Files') data.setData(type, clipboard!.getData(type));
    }
    return () =>
      target.dispatchEvent(new ClipboardEvent('paste', { ...init, clipboardData: data }));
  }
  const { clientX, clientY } = event as DragEvent;
  return () => {
    const drop = new DragEvent('drop', { ...init, clientX, clientY, dataTransfer: data });
    // A replayed drop has no default action: a file input the page leaves it to gets the files here.
    if (target.dispatchEvent(drop) && target instanceof HTMLInputElement && target.type === 'file')
      give(target);
  };
}

/** A paste is checked for secrets in its text, and for files if it carries any. */
export function guardPaste(policy: Policy, event: ClipboardEvent, send: Send): void {
  if (!event.isTrusted) return;
  try {
    const clipboard = event.clipboardData;
    // Every type is replayed to the page when files ride along, so every type is scanned.
    const types = new Set(['text/plain', ...(clipboard?.types ?? [])]);
    types.delete('Files');
    for (const type of types) {
      const verdict = evaluateSecrets(policy, clipboard?.getData(type) ?? '');
      if (verdict.decision === 'allow') continue;
      stop(event);
      blocked(
        send,
        event,
        'secret',
        verdict.rule,
        `it holds a secret (${verdict.types.join(', ')})`,
      );
      return;
    }
    const files = Array.from(clipboard?.files ?? []);
    if (files.length > 0) guardFiles(policy, event, files, send, replayer(event, files));
  } catch (error) {
    stop(event);
    unchecked(event, error);
  }
}

/** A file input's `input` and `change`, or a drop: the files named in it are checked. */
export function guardUpload(policy: Policy, event: Event, send: Send): void {
  if (!event.isTrusted) return;
  try {
    const list =
      event.type === 'drop' ? (event as DragEvent).dataTransfer?.files : fileInputOf(event)?.files;
    const files = Array.from(list ?? []);
    if (files.length > 0) guardFiles(policy, event, files, send, replayer(event, files));
  } catch (error) {
    stop(event);
    unchecked(event, error);
  }
}
