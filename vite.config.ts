import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    proxy: {
      '/api': 'http://127.0.0.1:38420',
      '/hls': 'http://127.0.0.1:38420',
      '/ws': {
        target: 'ws://127.0.0.1:38420',
        ws: true,
      },
    },
  },
});
