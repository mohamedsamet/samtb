import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import path from 'path';

export default defineConfig({
  plugins: [svelte()],
  resolve: {
    alias: {
      '@': path.resolve(__dirname, './src'),
    },
  },
  build: {
    target: 'es2022',
  },
  server: {
    port: 1420,
    // Tauri always connects to 1420. If an old dev server is still running,
    // Vite would silently pick 1421 and Tauri would load stale assets.
    strictPort: true,
  },
});