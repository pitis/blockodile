import qa from './options.js';
import { checking, exec, focused, panes, run, spaces } from 'herdr';
import Panel from './panel.js';

function ownedTab(name) {
  const all = panes();
  const matches = all.filter(p => p.mod === name);
  if (matches.length !== 1) return null;
  const id = matches[0].tab;
  if (!Number.isSafeInteger(id) || id <= 0 || all.some(p => p.tab === id && p.mod !== name))
    return null;
  const tabs = spaces().flatMap(s => s.tabs).filter(t => t.id === id);
  return tabs.length === 1 ? id : null;
}

export default class ScreenQA extends Panel {
  init(args, cx) {
    if (checking()) return super.init(args, cx);
    let elapsed = 0, busy = false;
    cx.timer.every(1000, cx => {
      if (busy) return;
      elapsed++;
      const id = ownedTab(qa.name);
      if (!id || elapsed < 5 || (elapsed < 16 && (this.busy || this.boardLoading))) return;
      busy = true;
      cx.spawn(async () => {
        let captured = false;
        try {
          if (focused()?.tab !== id || ownedTab(qa.name) !== id) return;
          const result = await exec(qa.app, ['shot', qa.image], {timeout: 8000});
          captured = result.code === 0 && focused()?.tab === id;
        } finally {
          if (ownedTab(qa.name) === id) {
            run('tab.close', {id});
            if (captured) await exec('/usr/bin/touch', [qa.done]);
          }
        }
      });
    });
    super.init(args, cx);
  }
}
