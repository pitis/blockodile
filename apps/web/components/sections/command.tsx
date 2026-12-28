'use client';

import { Copy01Icon, Tick02Icon } from '@hugeicons/core-free-icons';
import { HugeiconsIcon } from '@hugeicons/react';
import { useEffect, useRef, useState } from 'react';
import styles from './install.module.css';

/** Commands to paste into a terminal, with a button that copies them all. */
export function Command({ label, children }: { label: string; children: string }) {
  const code = useRef<HTMLElement>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);

  async function copy() {
    try {
      await navigator.clipboard.writeText(children);
      setCopied(true);
    } catch {
      // The browser refused the clipboard: select the text, so ⌘C copies it.
      if (code.current) window.getSelection()?.selectAllChildren(code.current);
    }
  }

  return (
    <div className={styles.command}>
      <pre>
        <code ref={code}>{children}</code>
      </pre>
      <button type="button" onClick={copy} aria-label={`Copy: ${label}`}>
        <HugeiconsIcon
          icon={copied ? Tick02Icon : Copy01Icon}
          size={16}
          strokeWidth={1.8}
          aria-hidden
        />
        <span aria-live="polite">{copied ? 'Copied' : 'Copy'}</span>
      </button>
    </div>
  );
}
