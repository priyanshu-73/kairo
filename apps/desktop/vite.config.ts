import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { resolve } from 'node:path';

// Tauri expects a fixed port and a multi-page build: one HTML file per window.
const host = process.env.TAURI_DEV_HOST;
const ui = resolve(__dirname, 'ui');

export default defineConfig({
  root: ui,
  plugins: [svelte()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: 'ws', host, port: 1421 } : undefined,
    watch: { ignored: ['**/src-tauri/**'] },
  },
  build: {
    outDir: resolve(__dirname, 'dist'),
    emptyOutDir: true,
    target: 'es2022',
    rollupOptions: {
      input: {
        badge: resolve(ui, 'index.html'),
        overlay: resolve(ui, 'overlay.html'),
        settings: resolve(ui, 'settings.html'),
        onboarding: resolve(ui, 'onboarding.html'),
      },
    },
  },
});
