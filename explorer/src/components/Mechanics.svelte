<script lang="ts">
  // The dark "ACTUS mechanics" panel: payoff (POF) and state transition
  // (STF) functions with the engine's numbers, plus contract metadata.
  import { SPEC_URL } from '../lib/catalog';
  import type { Mech } from '../lib/families/types';

  interface Props {
    mech: Mech[];
    meta?: { k: string; v: string }[];
    layout?: 'grid' | 'column';
    id?: string;
  }
  let { mech, meta = [], layout = 'column', id }: Props = $props();
</script>

<div {id} class="mech" class:grid={layout === 'grid'}>
  {#each mech as m, i (i)}
    <div class="fn">
      <div class="head"><span class="code">{m.code}</span><span>{m.name}</span></div>
      <div><span class="k">POF </span>{m.pof}</div>
      <div class="calc">{m.calc}</div>
      <div><span class="k">STF </span>{m.stf}</div>
    </div>
  {/each}
  {#if meta.length}
    <dl class="meta" class:rule={layout === 'column'}>
      {#each meta as k (k.k)}<dt>{k.k}</dt><dd>{k.v}</dd>{/each}
      {#if layout === 'grid'}<a href={SPEC_URL} target="_blank" rel="noopener" class="doc span">ACTUS technical documentation ↗</a>{/if}
    </dl>
  {/if}
  {#if layout === 'column'}<a href={SPEC_URL} target="_blank" rel="noopener" class="doc">ACTUS technical documentation ↗</a>{/if}
</div>

<style>
  .mech { background: var(--color-accent-900); color: var(--color-accent-100); padding: 18px 22px; display: flex; flex-direction: column; gap: 16px; }
  .mech.grid { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 24px; padding: 20px 24px; }
  .fn { display: flex; flex-direction: column; gap: 3px; font-family: ui-monospace, Menlo, monospace; font-size: 12px; line-height: 1.6; overflow-wrap: anywhere; }
  .head { display: flex; gap: 10px; align-items: center; font-family: var(--font-body); }
  .code { padding: 0 7px; border: 1px solid var(--color-accent-400); }
  .k { color: var(--color-accent-400); }
  .calc { color: var(--color-accent-300); }
  .meta { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 3px 14px; font-size: 12.5px; margin: 0; align-content: start; }
  .meta.rule { border-top: 1px solid var(--color-accent-800); padding-top: 12px; }
  dt { color: var(--color-accent-400); }
  dd { margin: 0; }
  .doc { color: var(--color-accent-100); font-size: 13px; }
  .span { grid-column: 1 / -1; margin-top: 8px; }
</style>
