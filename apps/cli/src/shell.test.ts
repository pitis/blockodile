import {
  DEFAULT_POLICY,
  evaluateCommandSegments,
  RUN_TIME_WORD,
  RUN_TIME_WORDS,
} from '@blockodile/core';
import { describe, expect, it } from 'vitest';
import { parseCommand } from './shell.js';

// A run-time word as the parser writes it: one word ("$X") or any number ($X, a glob).
const one = (text: string) => RUN_TIME_WORD + text;
const any = (text: string) => RUN_TIME_WORDS + text;
const blockPush = {
  ...DEFAULT_POLICY,
  agents: { ...DEFAULT_POLICY.agents, commands: { block: ['git push --force'], ask: [] } },
};
const decide = (c: string, policy = blockPush) => evaluateCommandSegments(policy, segs(c)).decision;

function parsed(command: string) {
  const r = parseCommand(command);
  if ('unparsable' in r) throw new Error(`unparsable: ${r.unparsable}`);
  return r;
}
const segs = (command: string) => parsed(command).segments;
const unparsable = (command: string) => {
  const r = parseCommand(command);
  return 'unparsable' in r ? r.unparsable : undefined;
};

describe('parseCommand', () => {
  it('removes quotes and escapes the way the shell does', () => {
    expect(segs('git "push" --force')).toEqual([['git', 'push', '--force']]);
    expect(segs(`g'i't pu\\sh "a b" c\\ d '' ~`)).toEqual([['git', 'push', 'a b', 'c d', '', '~']]);
  });

  it('splits segments on && || ; | |& & and newlines', () => {
    expect(segs('a && b || c ; d | e |& f & g\nh')).toEqual([
      ['a'],
      ['b'],
      ['c'],
      ['d'],
      ['e'],
      ['f'],
      ['g'],
      ['h'],
    ]);
  });

  it('adds the commands inside $(…), backticks and ( … ), nested too', () => {
    expect(segs('echo $(git push --force)')).toContainEqual(['git', 'push', '--force']);
    expect(segs('echo `rm -rf /`')).toContainEqual(['rm', '-rf', '/']);
    expect(segs('(cd x && git push --force) | cat')).toEqual([
      ['cd', 'x'],
      ['git', 'push', '--force'],
      ['cat'],
    ]);
    const nested = segs('echo $(echo $(git push --force) `echo \\`rm -rf /\\``)');
    expect(nested).toContainEqual(['git', 'push', '--force']);
    expect(nested).toContainEqual(['rm', '-rf', '/']);
  });

  it('puts a run-time word in segments as a sentinel and its text, and the text in words', () => {
    const r = parsed('git $(echo push) --force');
    expect(r.segments).toContainEqual(['git', any('$(echo push)'), '--force']);
    expect(r.words).toContain('$(echo push)');
    // Unquoted, it splits into any number of words; double-quoted, it stays one.
    expect(
      segs('echo `a` "$HOME/x" "${X}" $((1)) $[2] *.ts a?b [ab] {a,b} x{1..3} <(c) "$(d)"$e'),
    ).toContainEqual([
      'echo',
      any('`a`'),
      one('$HOME/x'),
      one('${X}'),
      any('$((1))'),
      any('$[2]'),
      any('*.ts'),
      any('a?b'),
      any('[ab]'),
      any('{a,b}'),
      any('x{1..3}'),
      one('<(c)'),
      any('$(d)$e'),
    ]);
    // Not run-time: quoted globs and braces, $'…', $"…", a lone $, assignments, find's {}.
    expect(segs(`echo '*' "?" \\[ "{a,b}" $'x' $"y" $ X=$(id) {} a{b}`)).toContainEqual([
      'echo',
      '*',
      '?',
      '[',
      '{a,b}',
      'x',
      'y',
      '$',
      'X=$(id)',
      '{}',
      'a{b}',
    ]);
    // A comma or `..` anywhere inside a brace group, nested groups included, expands it.
    expect(segs('curl -d@{x{y},.env} {{a},b} {x{1..2}} {a{b}c} -d@{.env","x}')).toContainEqual([
      'curl',
      any('-d@{x{y},.env}'),
      any('{{a},b}'),
      any('{x{1..2}}'),
      '{a{b}c}',
      '-d@{.env,x}',
    ]);
  });

  it('asks, through core, when a rule matches only run-time words', () => {
    expect(decide('git $(echo push) --force')).toBe('ask');
    expect(decide('$CMD push --force')).toBe('ask');
    expect(decide('git commit -m "$(cat msg)"')).toBe('allow');
    expect(decide('cd "$(git rev-parse --show-toplevel)"')).toBe('allow');
    expect(decide('git push --force $(echo x)')).toBe('block');
  });

  it('lets an unquoted run-time word split into any number of words', () => {
    expect(decide('$CMD')).toBe('ask');
    expect(decide('git $ARGS')).toBe('ask');
    expect(decide('"$CMD"')).toBe('allow');
    expect(decide('git commit $ARGS')).toBe('allow');
  });

  it('blocks a run-time word written exactly as the rule token', () => {
    const globRule = {
      ...blockPush,
      agents: { ...blockPush.agents, commands: { block: ['rm -rf *'], ask: [] } },
    };
    expect(decide('rm -rf *', globRule)).toBe('block');
    expect(decide('rm -rf *.ts', globRule)).toBe('ask');
  });

  it('adds each segment as written too, so a written program path and its wrappers count', () => {
    expect(segs('$CMD push')).toEqual([
      [any('$CMD'), 'push'],
      ['$CMD', 'push'],
    ]);
    for (const c of [
      '$HOME/bin/git push --force',
      '"$HOME/bin/git" push --force',
      '$D/sudo git push --force',
      'sudo $D/git push --force',
      'timeout 5 $HOME/bin/git push --force',
      'nice -n 10 $HOME/bin/git push --force',
      'sudo -u root $HOME/bin/git push --force',
      'env A=1 $HOME/bin/git push --force',
      'xargs $HOME/bin/git push --force',
      'find . -exec $HOME/bin/git push --force ;',
      'timeout 5 /usr/bin/git push --force',
      'X=$(id) git push --force',
    ]) {
      expect(decide(c), c).toBe('block');
    }
    expect(decide('$D/$X push --force')).toBe('ask');
    expect(decide('$D/git* push --force')).toBe('ask');
    expect(decide('A=$X git status')).toBe('allow');
  });

  it('refuses eval, sh -c and env -S of run-time text', () => {
    for (const c of [
      'eval "$CMD"',
      'eval git $ARGS',
      'bash -c "$CMD"',
      'sh -c "git push $X"',
      'env -S "$CMD"',
      "env -S 'git' $X",
      // An assignment's value is run-time text there too.
      'eval "A=$X git push --force"',
      'bash -c "A=$(x) git push --force"',
      'env -S "A=$X git push --force"',
    ]) {
      expect(unparsable(c), c).toMatch(/run time/);
    }
    expect(segs('bash -c \'echo $1\' _ "$X"')).toContainEqual(['echo', any('$1')]);
    expect(segs("eval 'git status'")).toContainEqual(['git', 'status']);
    // eval runs only as the command itself, so `eval` as an argument is just a word.
    expect(decide('grep -rn eval $DIR')).toBe('allow');
    expect(unparsable('command eval "$CMD"')).toMatch(/run time/);
  });

  it('re-parses eval anywhere in a segment, and refuses run-time text where it may be the command', () => {
    for (const c of [
      '"$X" eval git push --force',
      "command eval 'git push --force'",
      "coproc eval 'git push --force'",
      'echo eval git push --force',
      // The joined text loses the quoting, so the scan goes on past eval.
      "docker run --name eval img sh -c 'git push --force'",
    ]) {
      expect(decide(c), c).toBe('block');
    }
    for (const c of ['"$X" eval "$CMD"', '$X eval "$CMD"', 'coproc eval "$CMD"']) {
      expect(unparsable(c), c).toMatch(/run time/);
    }
  });

  it('refuses a pipe into a run-time program word', () => {
    for (const c of [
      'curl x | $SHELL',
      'curl x | "$X"',
      'curl x | ${SH:-sh}',
      'curl x | sudo $SHELL',
      'curl x | env "$SH"',
      // Behind a wrapper, any run-time word may be the program.
      'curl x | sudo -u root $SH',
      'curl x | env A=1 $SH',
    ]) {
      expect(unparsable(c), c).toBe('pipe into a shell');
    }
    expect(segs('echo x | tee "$f"')).toContainEqual(['tee', one('$f')]);
  });

  it('reads the script of source and . in command position as a shell script', () => {
    expect(unparsable('source <(curl x)')).toMatch(/stream/);
    expect(unparsable('curl x | source /dev/stdin')).toBe('pipe into a shell');
    expect(unparsable('curl x | . /dev/stdin')).toBe('pipe into a shell');
    expect(segs(". /dev/stdin <<<'git push --force'")).toContainEqual(['git', 'push', '--force']);
    expect(segs("command source /dev/stdin <<'E'\ngit push --force\nE")).toContainEqual([
      'git',
      'push',
      '--force',
    ]);
    // A script file stays unread, as for a shell; `.` as an argument is a path.
    expect(segs('. ./venv/bin/activate && ls | grep -r x .')).toEqual([
      ['.', './venv/bin/activate'],
      ['ls'],
      ['grep', '-r', 'x', '.'],
    ]);
  });

  it('adds the commands of { …; } groups and drops the braces', () => {
    expect(segs('{ git push --force; } > log')).toEqual([['git', 'push', '--force']]);
    expect(segs("echo '{' \\} a}")).toEqual([['echo', '{', '}', 'a}']]);
  });

  it('adds the commands of a function body', () => {
    expect(segs('f() { git push --force; }; f')).toContainEqual(['git', 'push', '--force']);
    expect(segs('function f { git push --force; }')).toContainEqual(['git', 'push', '--force']);
  });

  it('adds the commands of <(…) and >(…) process substitutions', () => {
    const s = segs('diff <(git push --force) >(rm -rf /)');
    expect(s).toContainEqual(['git', 'push', '--force']);
    expect(s).toContainEqual(['rm', '-rf', '/']);
  });

  it('adds nothing for $((…)) arithmetic', () => {
    expect(segs('echo $((1 + (2 * 3)))')).toEqual([
      ['echo', any('$((1 + (2 * 3)))')],
      ['echo', '$((1 + (2 * 3)))'],
    ]);
  });

  it('does not take the << of an arithmetic shift for a heredoc', () => {
    for (const shift of ['(( x = 1 << 2 ))', 'echo $((1 << 2))', 'echo $[1<<2]']) {
      expect(segs(`${shift}\ngit push --force`)).toContainEqual(['git', 'push', '--force']);
    }
  });

  it('strips the = of zsh command expansion', () => {
    expect(segs("=git push --force; sudo =git push; echo '=x' a=b")).toEqual([
      ['git', 'push', '--force'],
      ['sudo', 'git', 'push'],
      ['git', 'push'], // the tails after a wrapper
      ['push'],
      ['echo', '=x', 'a=b'],
    ]);
  });

  it('treats $(( that does not close with )) as a substitution of a subshell', () => {
    expect(segs('echo $((git push --force) )')).toContainEqual(['git', 'push', '--force']);
  });

  it('refuses a command substitution inside $((…)), ((…)) and $[…]', () => {
    expect(unparsable('echo $(( $(git push --force) + 1 ))')).toBeDefined();
    expect(unparsable('(( x = `git push --force` ))')).toBeDefined();
    expect(unparsable('echo $[ $(git push --force) ]')).toBeDefined();
  });

  it('refuses a quote, ; | & or a newline inside $((…)), ((…)) and $[…]', () => {
    for (const c of [
      'echo $(( "1" ))',
      '(( x = "))" ))',
      'for ((i=0; i<3; i++)); do :; done',
      'echo $(( a | b ))',
      'echo $[ a & b ]',
      'echo $((1 +\n2))',
    ]) {
      expect(unparsable(c)).toMatch(/inside/);
    }
  });

  it('parses $(…) and backticks inside double quotes, nothing inside single quotes', () => {
    const s = segs('echo "now $(git push --force) and `rm -rf /`"');
    expect(s).toContainEqual(['git', 'push', '--force']);
    expect(s).toContainEqual(['rm', '-rf', '/']);
    expect(segs("echo '$(git push --force) `rm -rf /`'")).toEqual([
      ['echo', '$(git push --force) `rm -rf /`'],
    ]);
  });

  it('decodes $"…" and $\'…\' quoting', () => {
    expect(segs('$"git" push')).toEqual([['git', 'push']]);
    expect(segs("$'\\x67\\151t' $'pu\\u0073h' $'a\\'b\\n'")).toEqual([['git', 'push', "a'b\n"]]);
  });

  it('adds the parsed string of bash -c, sh -c, zsh -c, dash -c and ksh -c', () => {
    for (const shell of ['bash', 'sh', 'zsh', 'dash', 'ksh', '/bin/bash']) {
      expect(segs(`${shell} -c 'git push --force'`)).toContainEqual(['git', 'push', '--force']);
    }
  });

  it('finds -c among other shell options, and the shell behind a wrapper', () => {
    expect(segs(`bash -lc 'git push --force'`)).toContainEqual(['git', 'push', '--force']);
    expect(segs(`bash -o pipefail --norc -e -c 'git push --force' arg0`)).toContainEqual([
      'git',
      'push',
      '--force',
    ]);
    expect(segs(`sudo -u root bash -c "rm -rf /"`)).toContainEqual(['rm', '-rf', '/']);
    // `-o` takes a value, so `c` here is that value, not the -c option.
    expect(segs(`bash -o c 'script.sh'`)).toEqual([['bash', '-o', 'c', 'script.sh']]);
  });

  it('adds the args of eval joined by spaces', () => {
    expect(segs(`eval git "push --force"`)).toContainEqual(['git', 'push', '--force']);
    expect(segs(`eval 'a && git push --force'`)).toContainEqual(['git', 'push', '--force']);
  });

  it('adds the split string of env -S, with the args after it', () => {
    expect(segs(`env -S 'a b'`)).toContainEqual(['a', 'b']);
    expect(segs(`env -S 'git push' --force`)).toContainEqual(['git', 'push', '--force']);
    expect(segs(`env -u HOME --split-string='rm -rf' /`)).toContainEqual(['rm', '-rf', '/']);
  });

  it('adds the command xargs runs', () => {
    expect(segs('ls | xargs rm -rf')).toContainEqual(['rm', '-rf']);
    expect(segs('ls | xargs -0 -n 1 -I {} --max-procs 4 git push --force {}')).toContainEqual([
      'git',
      'push',
      '--force',
      '{}',
    ]);
    expect(segs(`ls | xargs sh -c 'git push --force'`)).toContainEqual(['git', 'push', '--force']);
  });

  it('adds the commands of find -exec, -execdir, -ok and -okdir', () => {
    const s = segs('find . -name x -exec rm -rf {} \\; -execdir git push --force {} +');
    expect(s).toContainEqual(['rm', '-rf', '{}']);
    expect(s).toContainEqual(['git', 'push', '--force', '{}']);
    expect(segs(`find . -ok sh -c 'rm -rf /' ';'`)).toContainEqual(['rm', '-rf', '/']);
  });

  it('refuses strings nested deeper than 5', () => {
    const nest = (s: string, n: number): string =>
      n === 0 ? s : nest(`eval '${s.replaceAll("'", `'\\''`)}'`, n - 1);
    expect(segs(nest('git push --force', 4))).toContainEqual(['git', 'push', '--force']);
    expect(unparsable(nest('git push --force', 6))).toMatch(/deep/);
  });

  it('keeps a variable as the program word, as a run-time word', () => {
    expect(segs('$CMD push --force; ${X} y')).toEqual([
      [any('$CMD'), 'push', '--force'],
      ['$CMD', 'push', '--force'],
      [any('${X}'), 'y'],
      ['${X}', 'y'],
    ]);
  });

  it('puts every word of every segment and every redirection target in words', () => {
    expect(parsed('cat ~/.ssh/id_rsa && bash -c "cat .env"').words).toEqual([
      'cat',
      '~/.ssh/id_rsa',
      'bash',
      '-c',
      'cat .env',
      'cat',
      '.env',
    ]);
  });

  it('does not split on redirections, and puts their targets in words', () => {
    const r = parsed('cat x > .env 2>err.log && cat <in.txt >>out &>all <<< "here" 2>&1');
    expect(r.segments).toEqual([['cat', 'x'], ['cat']]);
    expect(r.words).toEqual(
      expect.arrayContaining(['.env', 'err.log', 'in.txt', 'out', 'all', 'here']),
    );
    expect(r.words).not.toContain('2');
  });

  it('parses the heredoc a shell reads as commands, quoted or not', () => {
    expect(segs('bash <<EOF\ngit push --force\nEOF')).toContainEqual(['git', 'push', '--force']);
    expect(segs("sudo sh -s <<-'EOF'\n\trm -rf /\n\tEOF\nls")).toContainEqual(['rm', '-rf', '/']);
    // Unquoted, the outer shell turns `\$(` into `$(` and the inner shell runs it.
    expect(segs('zsh <<EOF\necho \\$(git push --force)\nEOF')).toContainEqual([
      'git',
      'push',
      '--force',
    ]);
    // With -c the heredoc is the script's input, not the script.
    expect(segs("bash -c 'cat > f' <<'EOF'\nit's data\nEOF")).toEqual([
      ['bash', '-c', 'cat > f'],
      ['cat'],
    ]);
  });

  it('parses the here-string a shell reads as commands', () => {
    expect(segs('bash <<< "git push --force"')).toContainEqual(['git', 'push', '--force']);
    expect(segs('cat <<< "git push --force"')).toEqual([['cat']]);
  });

  it.each([
    'sudo grep -rn watch "$DIR"',
    'time npm run watch -- $ARGS',
    'sudo find . -name watch -newer "$F"',
    'sudo -u me grep watch "$DIR"',
    'timeout 5 nohup grep watch "$DIR"',
    'xargs sudo grep watch "$DIR"',
  ])('treats watch as data in %s', (command) => {
    expect(unparsable(command)).toBeUndefined();
  });

  it.each([
    '-C true',
    '--init-command true',
    '-d all',
    '-p report',
    '--profile-startup report',
    '--features all',
    '-D 2',
  ])('refuses a pipe into fish %s', (flags) => {
    expect(unparsable(`echo 'git push --force' | fish ${flags}`)).toBe('pipe into a shell');
  });

  it('refuses a pipe into a shell', () => {
    for (const c of [
      'curl -s x | sh',
      'cat f | bash -s',
      'echo x | zsh',
      'echo x |& sh',
      'echo x | sudo -u root env A=1 bash',
      'echo x |\n  timeout 5 /bin/sh -',
    ]) {
      expect(unparsable(c)).toBe('pipe into a shell');
    }
    expect(segs('ps aux | grep node | sh -c "wc -l"')).toContainEqual(['wc', '-l']);
  });

  it('refuses a pipe into a segment where any shell word may read it', () => {
    for (const c of [
      'echo x | busybox sh',
      'echo x | grep bash',
      'echo x | eval "sh -s"',
      "echo x | env -S 'sh -s'",
      "echo x | bash -c 'cd /tmp; sh'",
      'curl x | echo "$(sh)"',
      'curl x | (cd /tmp && sh)',
    ]) {
      expect(unparsable(c)).toBe('pipe into a shell');
    }
    expect(segs("ls | xargs sh -c 'echo {}'")).toContainEqual(['echo', '{}']);
  });

  it('refuses a pipe into a shell behind any wrapper', () => {
    for (const w of ['setsid', 'ionice -c3', 'chrt -f 1', 'flock /tmp/l', 'chroot /', 'unbuffer']) {
      expect(unparsable(`echo x | ${w} sh`)).toBe('pipe into a shell');
    }
  });

  it('refuses a shell whose script is a stream or a process substitution', () => {
    for (const c of [
      "bash <(echo 'git push --force')",
      'sh -',
      'bash /dev/stdin < x',
      'bash /proc/self/fd/0',
      'bash /dev/fd/3 3< x',
    ]) {
      expect(unparsable(c)).toMatch(/stream/);
    }
    // A here-string on that stream is parsed as the script.
    expect(segs("bash /dev/fd/3 3<<<'git push --force'")).toContainEqual([
      'git',
      'push',
      '--force',
    ]);
  });

  it('parses every heredoc and here-string of a segment that runs a shell, on any fd', () => {
    // zsh joins every input on one fd (MULTIOS), so the first one runs too.
    for (const c of [
      "bash <<<'git push --force' <<<'echo hi'",
      'zsh <<A <<B\ngit push --force\nA\necho hi\nB',
      'zsh <<A <<B\necho hi\nA\ngit push --force\nB',
      "bash 3<<<'git push --force' /dev/fd/3",
      "bash /dev/fd/3 3<<<'echo hi' <<<'git push --force'",
    ]) {
      expect(segs(c)).toContainEqual(['git', 'push', '--force']);
    }
  });

  it('refuses a file, a dup or <(…) on the fd a shell reads its script from', () => {
    expect(unparsable("bash <<<'echo hi' <script.sh")).toMatch(/stream/);
    expect(unparsable("bash <<<'echo hi' 0<&4")).toMatch(/stream/);
    expect(unparsable("bash <<<'echo hi' < <(curl x)")).toMatch(/stream/);
  });

  it('takes digits before a redirect as an fd only when unquoted and unescaped', () => {
    for (const c of ['bash "3"<<<x', 'bash \\3<<<x', "bash ''3<<<x", "bash $'3'<<<x"]) {
      expect(segs(c)).toEqual([['bash', '3']]);
    }
    expect(parsed('cat 2>err').words).toEqual(['err', 'cat']);
  });

  it('refuses a command whose wrapper tails exceed the parse budget', () => {
    const start = performance.now();
    expect(unparsable(`sudo ${'a '.repeat(99)};`.repeat(300))).toBe('command too large');
    expect(performance.now() - start).toBeLessThan(250);
  });

  it('refuses a heredoc or here-string into a compound command', () => {
    for (const c of [
      '{ bash; } <<EOF\ngit push --force\nEOF',
      'while read l; do sh; done <<EOF\nx\nEOF',
      "(sh) <<< 'git push --force'",
      'if true; then sh; fi <<< x',
    ]) {
      expect(unparsable(c)).toMatch(/compound/);
    }
  });

  it('adds the command behind a wrapper, whatever its options', () => {
    for (const c of [
      'timeout 5 git push --force',
      'setsid git push --force',
      'stdbuf -o0 git push --force',
      'flock /tmp/l git push --force',
      'doas git push --force',
      'sudo -u x timeout 5 git push --force',
      'if true; then timeout 5 git push --force; fi',
      'find . -exec timeout 5 git push --force ;',
    ]) {
      expect(segs(c)).toContainEqual(['git', 'push', '--force']);
    }
  });

  it('checks every tail of a wrapper within the caps, and refuses a longer one', () => {
    const files = Array.from({ length: 70 }, (_, n) => `src/f${n}.ts`).join(' ');
    expect(segs(`nice -n 10 prettier --write ${files}`)).toContainEqual(
      expect.arrayContaining(['prettier', '--write']),
    );
    expect(segs('timeout 5 '.repeat(40) + 'git push --force')).toContainEqual([
      'git',
      'push',
      '--force',
    ]);
    expect(unparsable('timeout '.repeat(1100) + 'git push')).toBe('command too large');
    // Every tail of a 600-word wrapper segment: 180 300 tail words, inside the parse budget.
    const start = performance.now();
    expect(segs('sudo ' + 'a '.repeat(598) + 'git push')).toContainEqual(['git', 'push']);
    expect(performance.now() - start).toBeLessThan(250);
    // A 1024-word one is under the per-segment cap but over the 200 000-word budget.
    expect(unparsable('sudo ' + 'a '.repeat(1022) + 'git push')).toBe('command too large');
  });

  it('refuses a case statement', () => {
    expect(unparsable('case $x in a) git push --force;; esac')).toMatch(/case/);
    expect(unparsable('case $x in (a) git push --force;; esac')).toMatch(/case/);
    expect(unparsable('if true; then case x in *) :;; esac; fi')).toMatch(/case/);
  });

  it('refuses a case statement behind time, zsh precommand modifiers or wrappers', () => {
    for (const pre of [
      'time',
      'time -p',
      'noglob',
      'nocorrect',
      'builtin',
      'command',
      'exec',
      '-',
    ]) {
      expect(unparsable(`${pre} case x in (a) git push --force;; esac`)).toMatch(/case/);
    }
    expect(unparsable('time case x in a) git push --force;; esac')).toMatch(/case/);
    expect(segs('echo esac')).toEqual([['echo', 'esac']]);
    expect(segs('echo case; git commit -m case')).toEqual([
      ['echo', 'case'],
      ['git', 'commit', '-m', 'case'],
    ]);
  });

  it('allows a shell running a script file', () => {
    expect(segs('bash scripts/test.sh --fast | sh x.sh')).toEqual([
      ['bash', 'scripts/test.sh', '--fast'],
      ['sh', 'x.sh'],
    ]);
  });

  it('parses a runner that comes after another runner', () => {
    for (const c of [
      "env bash -c 'git push --force'",
      "nice -n 1 env sh -c 'git push --force'",
      "env -i FOO=1 zsh -c 'git push --force'",
      "ls | xargs -0 env bash -c 'git push --force'",
      // `find` and `xargs` here are only arguments: the scan must go on past them.
      "docker run --name find img sh -c 'git push --force'",
      "docker run --name xargs img find . -exec sh -c 'git push --force' ';'",
    ]) {
      expect(segs(c)).toContainEqual(['git', 'push', '--force']);
    }
  });

  it('adds the substitutions of an unquoted heredoc body, for any command', () => {
    const s = segs('cat <<EOF\nnow $(git push --force) and `rm -rf /` ${X:-$(ls)} \\$(no)\nEOF');
    expect(s).toContainEqual(['git', 'push', '--force']);
    expect(s).toContainEqual(['rm', '-rf', '/']);
    expect(s).toContainEqual(['ls']);
    expect(s).not.toContainEqual(['no']);
  });

  it('refuses a segment with more than 16 xargs and find', () => {
    expect(unparsable('xargs '.repeat(17) + 'rm')).toMatch(/xargs/);
  });

  it("refuses \\x00 and \\x01, so no word can pass for core's run-time sentinels", () => {
    expect(unparsable('cat \x00x')).toBe('control character');
    expect(unparsable('cat \x01x push')).toBe('control character');
    expect(unparsable("'\x01git' push --force")).toBe('control character');
    // Decoded from $'…' too.
    expect(unparsable("$'\\x01'git push --force")).toBe('control character');
  });

  it('refuses control characters other than tab and newline', () => {
    expect(unparsable('git push --force\r')).toBe('control character');
    expect(unparsable('git\x00 push')).toBe('control character');
    expect(unparsable('git\x1b[2K push')).toBe('control character');
    expect(segs('git\tpush\n')).toEqual([['git', 'push']]);
  });

  it('refuses a ( inside a word, other than $( <( >( $(( and name()', () => {
    expect(unparsable("ls *(e:'git push --force':)")).toMatch(/\(/);
    expect(unparsable('ls *(+f)')).toMatch(/\(/);
    expect(unparsable('ls @(a|b)')).toMatch(/\(/);
    expect(segs('my-f() { git push --force; }; x=$(a)$((1)) <(b)')).toContainEqual([
      'git',
      'push',
      '--force',
    ]);
  });

  it('refuses a heredoc that is still open at the end', () => {
    expect(unparsable('cat <<EOF\ngit push --force')).toMatch(/heredoc/);
    expect(unparsable('cat <<EOF')).toMatch(/heredoc/);
    // Inside $(…), the terminator may be followed by the closing ).
    expect(segs('echo "$(cat <<EOF\nx\nEOF)"; git push --force')).toContainEqual([
      'git',
      'push',
      '--force',
    ]);
  });

  it('skips a heredoc body', () => {
    expect(segs('cat <<EOF > f\ngit push --force\nEOF\necho done')).toEqual([
      ['cat'],
      ['echo', 'done'],
    ]);
    expect(segs("cat <<'X'\n$(rm -rf /)\nX")).toEqual([['cat']]);
    expect(segs('cat <<-"X"\n\trm -rf /\n\tX\nls')).toEqual([['cat'], ['ls']]);
    expect(parsed('cat <<EOF\n.env\nEOF').words).toEqual(['cat']);
  });

  it('skips comments and joins continued lines', () => {
    expect(segs('git status # ; git push --force\nls a#b')).toEqual([
      ['git', 'status'],
      ['ls', 'a#b'],
    ]);
    expect(segs('git push \\\n --force')).toEqual([['git', 'push', '--force']]);
  });

  it('refuses what it cannot parse', () => {
    expect(unparsable(`echo 'a`)).toMatch(/quote/);
    expect(unparsable(`echo "a`)).toMatch(/quote/);
    expect(unparsable('echo $(git push')).toMatch(/\$\(/);
    expect(unparsable('echo `git push')).toMatch(/backtick/);
    expect(unparsable('(git push')).toMatch(/\(/);
    expect(unparsable('git push)')).toMatch(/\)/);
    expect(unparsable('git push \\')).toMatch(/backslash/);
    expect(unparsable(`bash -c 'echo "a'`)).toMatch(/quote/);
  });
});
