// The window's look: PANEL, LINE2, BRIGHT, radius 7px, and LIME with INK text on the button.
const STYLE = `
  .box { position: fixed; z-index: 2147483647; right: 16px; bottom: 16px; max-width: 360px;
    padding: 12px 14px; border-radius: 7px; background: #0e0e0e; color: #f2f2f2;
    border: 1px solid #303030;
    font: 14px/1.4 system-ui, sans-serif; box-shadow: 0 8px 24px rgb(0 0 0 / 0.25); }
  p { margin: 0 0 8px; }
  .actions { display: flex; justify-content: flex-end; }
  button { font: inherit; padding: 4px 10px; border-radius: 7px; cursor: pointer;
    border: 1px solid #b4ee35; background: #b4ee35; color: #0a0a0a; }
`;

/**
 * A notice in the page's corner, in a closed shadow root so the page's styles and scripts can't
 * reach inside it (the page can still remove it). One at a time; it closes itself after 8 s.
 */
export function showNotice(message: string): void {
  document.querySelector('blockodile-notice')?.remove();
  const host = document.createElement('blockodile-notice');
  const root = host.attachShadow({ mode: 'closed' });
  const style = document.createElement('style');
  style.textContent = STYLE;
  const box = document.createElement('div');
  box.className = 'box';
  box.setAttribute('role', 'alert');
  const text = document.createElement('p');
  text.textContent = message;
  const actions = document.createElement('div');
  actions.className = 'actions';
  const close = document.createElement('button');
  close.type = 'button';
  close.textContent = 'Close';
  // The focus, and the caret, stay in the field the paste was for.
  close.addEventListener('mousedown', (e) => e.preventDefault());
  close.addEventListener('click', () => host.remove());
  actions.append(close);
  box.append(text, actions);
  root.append(style, box);
  document.documentElement.append(host);
  setTimeout(() => host.remove(), 8000);
}
