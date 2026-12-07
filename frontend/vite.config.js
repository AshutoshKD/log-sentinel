import { defineConfig } from 'vite';

const SENTINEL = process.env.SENTINEL_URL || 'http://localhost:8080';
const ANALYST = process.env.ANALYST_URL || 'http://localhost:8000';

export default defineConfig({
  server: {
    port: 5173,
    proxy: {
      '/api': SENTINEL,
      '/ws': { target: SENTINEL.replace(/^http/, 'ws'), ws: true },
      '/analyst': { target: ANALYST, rewrite: (p) => p.replace(/^\/analyst/, '') },
    },
  },
  test: { environment: 'jsdom', include: ['src/**/*.test.js'] },
});
