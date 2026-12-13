import { defineConfig } from 'vite';

// Vite root is web/receiver/ (the directory containing index.html + src/).
// Build output: dist/ (default; covered by the repo-root .gitignore).
export default defineConfig({
  build: {
    outDir: 'dist',
  },
});
