// @vitest-environment happy-dom
import { DEFAULT_POLICY, type Policy } from '@blockodile/core';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { checkFiles, guardFiles, guardPaste, guardUpload } from './guard';
import type { GuardMessage } from './messages';
import { showNotice } from './notice';

vi.mock('./notice', () => ({ showNotice: vi.fn() }));

const ANTHROPIC = `sk-ant-api03-${'a'.repeat(95)}`;
const GITHUB = `ghp_${'a1B2c3D4e5'.repeat(3)}abcdef`;
const ENV_POLICY: Policy = {
  ...DEFAULT_POLICY,
  agents: { ...DEFAULT_POLICY.agents, protectedFiles: ['.env'] },
};

const trusted = <T extends Event>(event: T, isTrusted = true): T =>
  Object.defineProperty(event, 'isTrusted', { value: isTrusted });

/** A paste as the browser hands it to the capture listener. */
const paste = (text: string, files: File[] = [], isTrusted = true, html = '') =>
  ({
    isTrusted,
    type: 'paste',
    target: null,
    composedPath: () => [],
    clipboardData: {
      files,
      types: html ? ['text/plain', 'text/html'] : ['text/plain'],
      getData: (type: string) => (type === 'text/plain' ? text : type === 'text/html' ? html : ''),
    },
    preventDefault: vi.fn(),
    stopImmediatePropagation: vi.fn(),
  }) as unknown as ClipboardEvent & {
    preventDefault: ReturnType<typeof vi.fn>;
    stopImmediatePropagation: ReturnType<typeof vi.fn>;
  };

const file = (name: string, text: string) => new File([text], name);

/** A file input holding `files`: happy-dom can't fill one, and `value = ''` empties it as in a browser. */
function fileInput(files: File[]) {
  const input = document.createElement('input');
  input.type = 'file';
  let held = files;
  Object.defineProperty(input, 'files', {
    get: () => held,
    set: (list: Iterable<File>) => (held = Array.from(list)),
    configurable: true,
  });
  Object.defineProperty(input, 'value', {
    get: () => '',
    set: () => (held = []),
    configurable: true,
  });
  document.body.append(input);
  return input;
}

/** Dispatches `type` on `input` and hands the event to `guard`, as a capture listener would. */
function fire(input: HTMLInputElement, type: string, guard: (e: Event) => void, isTrusted = true) {
  const listener = (e: Event) => guard(e);
  input.addEventListener(type, listener, true);
  input.dispatchEvent(trusted(new Event(type, { bubbles: true }), isTrusted));
  input.removeEventListener(type, listener, true);
}

const send = vi.fn<(m: GuardMessage) => boolean>();
beforeEach(() => {
  vi.mocked(showNotice).mockReset();
  send.mockReset().mockReturnValue(true);
  document.body.replaceChildren();
});

describe('guardPaste', () => {
  it('a pasted secret is blocked and logged by its rule only', () => {
    const event = paste(`key ${ANTHROPIC}`);

    guardPaste(DEFAULT_POLICY, event, send);

    expect(event.preventDefault).toHaveBeenCalled();
    expect(event.stopImmediatePropagation).toHaveBeenCalled();
    expect(vi.mocked(showNotice).mock.calls[0]![0]).toContain('holds a secret (anthropic-key)');
    expect(send).toHaveBeenCalledOnce();
    expect(send.mock.calls[0]![0]).toStrictEqual({
      type: 'log',
      kind: 'secret',
      decision: 'block',
      rule: 'secrets:anthropic-key',
    });
  });

  it('an orphaned page still blocks', () => {
    send.mockReturnValue(false);
    const event = paste(ANTHROPIC);

    guardPaste(DEFAULT_POLICY, event, send);

    expect(event.preventDefault).toHaveBeenCalled();
    expect(vi.mocked(showNotice).mock.calls[0]![0]).toContain('Reload this page');
  });

  it('a clean paste goes through', () => {
    const event = paste('hello');
    guardPaste(DEFAULT_POLICY, event, send);
    expect(event.preventDefault).not.toHaveBeenCalled();
    expect(send).not.toHaveBeenCalled();
    expect(showNotice).not.toHaveBeenCalled();
  });

  it("a page's own synthetic paste is ignored", () => {
    const event = paste(ANTHROPIC, [], false);
    guardPaste(DEFAULT_POLICY, event, send);
    expect(event.preventDefault).not.toHaveBeenCalled();
    expect(send).not.toHaveBeenCalled();
    expect(showNotice).not.toHaveBeenCalled();
  });

  it('a paste under warn is blocked too', () => {
    const event = paste(ANTHROPIC);
    guardPaste({ ...DEFAULT_POLICY, secrets: { action: 'warn' } }, event, send);
    expect(event.preventDefault).toHaveBeenCalled();
    expect(send.mock.calls[0]![0]).toMatchObject({ decision: 'block' });
  });

  it('a secret only in the pasted html is blocked', () => {
    const event = paste('see the page', [], true, `<p>${ANTHROPIC}</p>`);
    guardPaste(DEFAULT_POLICY, event, send);
    expect(event.preventDefault).toHaveBeenCalled();
    expect(send.mock.calls[0]![0]).toMatchObject({ rule: 'secrets:anthropic-key' });
  });

  it('a paste that cannot be checked is blocked', () => {
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    const event = paste(ANTHROPIC);
    guardPaste({} as Policy, event, send);
    expect(event.preventDefault).toHaveBeenCalled();
    expect(showNotice).toHaveBeenCalledWith(
      "Blockodile couldn't check this paste, so it was blocked.",
    );
  });

  it('a paste carrying a protected file is held and logged', async () => {
    const event = paste('', [file('.env', 'A=1')]);
    guardPaste(ENV_POLICY, event, send);
    expect(event.preventDefault).toHaveBeenCalled();
    await vi.waitFor(() => expect(send).toHaveBeenCalledOnce());
    expect(send.mock.calls[0]![0]).toStrictEqual({
      type: 'log',
      kind: 'file',
      decision: 'block',
      rule: 'files:.env',
    });
  });
});

describe('checkFiles', () => {
  it('names the protected file and the rule', async () => {
    expect(await checkFiles(ENV_POLICY, [file('.env', 'x')])).toEqual({
      decision: 'block',
      rule: 'files:.env',
      kind: 'file',
      what: '.env is a protected file',
    });
  });

  it('a file holding a secret is blocked', async () => {
    expect(await checkFiles(DEFAULT_POLICY, [file('notes.txt', `t=${GITHUB}`)])).toEqual({
      decision: 'block',
      rule: 'secrets:github-token',
      kind: 'secret',
      what: 'notes.txt holds a secret (github-token)',
    });
  });

  it('checks every name before it reads any file', async () => {
    const unread = {
      name: 'notes.txt',
      slice: () => ({ text: () => Promise.reject(new Error('read before the names')) }),
    };
    expect(
      await checkFiles(ENV_POLICY, [unread as unknown as File, file('.env', 'A=1')]),
    ).toMatchObject({
      rule: 'files:.env',
    });
  });

  it('blocks when a file cannot be read', async () => {
    const broken = {
      name: 'x.txt',
      slice: () => ({ text: () => Promise.reject(new Error('io')) }),
    };
    await expect(checkFiles(DEFAULT_POLICY, [broken as unknown as File])).rejects.toThrow('io');
  });
});

describe('guardFiles', () => {
  it('a protected file name is blocked on upload', async () => {
    const files = [file('.env', 'A=1')];
    const input = fileInput(files);
    const replay = vi.fn();

    fire(input, 'change', (e) => guardFiles(ENV_POLICY, e, files, send, replay));

    await vi.waitFor(() => expect(send).toHaveBeenCalledOnce());
    expect(send.mock.calls[0]![0]).toMatchObject({ kind: 'file', rule: 'files:.env' });
    expect(input.files).toHaveLength(0);
    expect(replay).not.toHaveBeenCalled();
    expect(vi.mocked(showNotice).mock.calls[0]![0]).toContain('.env is a protected file');
  });

  it('a file holding a secret is blocked', async () => {
    const files = [file('notes.txt', GITHUB)];
    const input = fileInput(files);
    const replay = vi.fn();

    fire(input, 'change', (e) => guardFiles(DEFAULT_POLICY, e, files, send, replay));

    await vi.waitFor(() => expect(send).toHaveBeenCalledOnce());
    expect(send.mock.calls[0]![0]).toMatchObject({ kind: 'secret', rule: 'secrets:github-token' });
    expect(replay).not.toHaveBeenCalled();
  });

  it('a clean upload is replayed once, and the replay is not checked again', async () => {
    const files = [file('notes.txt', 'hello')];
    const input = fileInput(files);
    const replay = vi.fn();
    const guard = (e: Event) => guardFiles(DEFAULT_POLICY, e, files, send, replay);

    fire(input, 'change', guard);
    await vi.waitFor(() => expect(replay).toHaveBeenCalledOnce());
    fire(input, 'change', guard, false);
    await new Promise((r) => setTimeout(r, 10));

    expect(replay).toHaveBeenCalledOnce();
    expect(send).not.toHaveBeenCalled();
  });

  describe('the 512 kB limit', () => {
    const LIMIT = 512 * 1024;
    // Spaces, not letters: the key must start at a word boundary to be a key at all.
    const run = async (text: string) => {
      const files = [file('big.txt', text)];
      const replay = vi.fn();
      guardFiles(DEFAULT_POLICY, trusted(new Event('change')), files, send, replay);
      await vi.waitFor(() => expect(replay.mock.calls.length + send.mock.calls.length).toBe(1));
      return replay;
    };

    it('a key ending at the limit is found', async () => {
      const replay = await run(' '.repeat(LIMIT - ANTHROPIC.length) + ANTHROPIC);
      expect(send).toHaveBeenCalledOnce();
      expect(replay).not.toHaveBeenCalled();
    });

    it('a key starting after the limit is not read, and the upload goes through', async () => {
      const replay = await run(' '.repeat(LIMIT) + ANTHROPIC);
      expect(replay).toHaveBeenCalledOnce();
      expect(send).not.toHaveBeenCalled();
    });
  });

  it('stops the original event before the page sees it', () => {
    const files = [file('a.txt', 'hello')];
    const input = fileInput(files);
    const page = vi.fn();
    input.addEventListener('change', page);
    fire(input, 'change', (e) => guardFiles(DEFAULT_POLICY, e, files, send, vi.fn()));
    expect(page).not.toHaveBeenCalled();
  });

  it('a check that throws blocks', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    const files = [file('a.txt', 'hello')];
    const input = fileInput(files);
    const replay = vi.fn();

    fire(input, 'change', (e) => guardFiles({} as Policy, e, files, send, replay));

    await vi.waitFor(() =>
      expect(showNotice).toHaveBeenCalledWith(
        "Blockodile couldn't check this upload, so it was blocked.",
      ),
    );
    expect(replay).not.toHaveBeenCalled();
  });

  it('an orphaned page still blocks an upload', async () => {
    send.mockReturnValue(false);
    const files = [file('.env', '')];
    const input = fileInput(files);
    fire(input, 'change', (e) => guardFiles(ENV_POLICY, e, files, send, vi.fn()));
    await vi.waitFor(() => expect(showNotice).toHaveBeenCalled());
    expect(vi.mocked(showNotice).mock.calls[0]![0]).toContain('Reload this page');
  });
});

describe('guardUpload', () => {
  it('takes the files off the input while they are checked, and puts them back on allow', async () => {
    const files = [file('notes.txt', 'hello')];
    const input = fileInput(files);
    const seen: [string, boolean, File[]][] = [];
    for (const type of ['input', 'change']) {
      input.addEventListener(type, (e) =>
        seen.push([e.type, !!e.isTrusted, Array.from((e.target as HTMLInputElement).files!)]),
      );
    }

    // The page's own `change` handler, as one in a shadow root would run: the files are gone.
    fire(input, 'input', (e) => guardUpload(DEFAULT_POLICY, e, send));
    expect(input.files).toHaveLength(0);
    await vi.waitFor(() => expect(seen).toHaveLength(2));

    expect(seen).toEqual([
      ['input', false, files],
      ['change', false, files],
    ]);
    expect(input.files).toEqual(files);
    expect(send).not.toHaveBeenCalled();
  });

  it('a trusted change after the input is not checked again', async () => {
    const input = fileInput([file('notes.txt', 'hello')]);
    const changes: boolean[] = [];
    input.addEventListener('change', (e) => changes.push(!!e.isTrusted));
    const guard = (e: Event) => guardUpload(DEFAULT_POLICY, e, send);

    fire(input, 'input', guard);
    fire(input, 'change', guard);
    await vi.waitFor(() => expect(input.files).toHaveLength(1));

    expect(changes.filter(Boolean)).toHaveLength(1);
    expect(changes.filter((t) => !t)).toHaveLength(1);
  });

  /** A trusted drop of `files` onto `input`, through the guard. */
  function dropOn(input: HTMLInputElement, files: File[], policy = DEFAULT_POLICY) {
    const drop = trusted(new Event('drop', { bubbles: true, cancelable: true }));
    Object.defineProperty(drop, 'dataTransfer', { value: { files } });
    input.addEventListener('drop', (e) => guardUpload(policy, e, send), true);
    input.dispatchEvent(drop);
  }

  it('a clean file dropped onto a bare input is replayed as a drop, then given to the input', async () => {
    const input = fileInput([file('earlier.txt', 'x')]);
    const seen: [string, boolean][] = [];
    for (const type of ['drop', 'input', 'change'])
      input.addEventListener(type, (e) => seen.push([e.type, !!e.isTrusted]));
    const dropped = [file('new.txt', 'hello')];

    dropOn(input, dropped);
    await vi.waitFor(() => expect(seen).toHaveLength(3));

    expect(seen).toEqual([
      ['drop', false],
      ['input', false],
      ['change', false],
    ]);
    expect(input.files).toEqual(dropped);
  });

  it('a drop the page takes itself leaves the input alone', async () => {
    const earlier = [file('earlier.txt', 'x')];
    const input = fileInput(earlier);
    const drops: boolean[] = [];
    input.addEventListener('drop', (e) => {
      drops.push(!!e.isTrusted);
      e.preventDefault();
    });

    dropOn(input, [file('new.txt', 'hello')]);
    await vi.waitFor(() => expect(drops).toEqual([false]));

    expect(input.files).toEqual(earlier);
  });

  it('a blocked file dropped onto an input leaves its selection alone', async () => {
    const earlier = [file('earlier.txt', 'x')];
    const input = fileInput(earlier);

    dropOn(input, [file('.env', 'A=1')], ENV_POLICY);
    await vi.waitFor(() => expect(send).toHaveBeenCalledOnce());

    expect(input.files).toEqual(earlier);
  });

  it('ignores typing in a text field', () => {
    const text = document.createElement('input');
    document.body.append(text);
    fire(text, 'input', (e) => guardUpload(DEFAULT_POLICY, e, send));
    expect(send).not.toHaveBeenCalled();
  });

  it('a protected file in an input is blocked and the input cleared', async () => {
    const input = fileInput([file('.env', 'A=1')]);
    const clear = vi.spyOn(input, 'value', 'set');
    fire(input, 'change', (e) => guardUpload(ENV_POLICY, e, send));
    await vi.waitFor(() => expect(send).toHaveBeenCalledOnce());
    expect(clear).toHaveBeenCalledWith('');
  });
});
