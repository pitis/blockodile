import { EXTENSION_KEY } from '@blockodile/core';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'wxt';

export default defineConfig({
  modules: ['@wxt-dev/module-vue'],
  vite: () => ({ plugins: [tailwindcss()] }),
  manifest: {
    name: 'Blockodile',
    description:
      'Your Autopilot queue in the toolbar, and a guard against pasting secrets into AI sites.',
    // Pins the extension's ID, which the native-messaging host manifest allows by name.
    key: EXTENSION_KEY,
    // Never change permissions casually: an increase disables the installed extension until
    // each user approves it again.
    permissions: ['nativeMessaging', 'storage', 'alarms'],
    // Declared so chrome.action exists before the popup does.
    action: { default_title: 'Blockodile' },
  },
});
