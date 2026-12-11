import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { loadEngine } from '../src/lib/engine';

/** Loads the wasm engine from the wasm-pack build for node tests. */
export function loadTestEngine(): void {
  const path = fileURLToPath(new URL('../../crates/actus-wasm/pkg/actus_wasm_bg.wasm', import.meta.url));
  void loadEngine(readFileSync(path));
}
