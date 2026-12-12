import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { fileURLToPath } from 'node:url';

// The engine is the wasm-pack `--target web` build of crates/actus-wasm.
// `npm run wasm` (re)builds it into ../crates/actus-wasm/pkg.
const wasmPkg = fileURLToPath(new URL('../crates/actus-wasm/pkg', import.meta.url));

export default defineConfig({
  plugins: [svelte()],
  resolve: { alias: { 'actus-wasm': `${wasmPkg}/actus_wasm.js` } },
  server: { fs: { allow: ['.', wasmPkg] } },
  build: { target: 'es2022', assetsInlineLimit: 0 },
  test: {
    include: ['test/**/*.test.ts'],
    environment: 'node',
  },
});
