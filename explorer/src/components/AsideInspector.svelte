<script lang="ts">
  // The sticky inspector beside the charts: what happened at the selected
  // event, its cashflow, the contract state before and after, and why.
  import Corners from './Corners.svelte';
  import Mechanics from './Mechanics.svelte';
  import { app, step } from '../lib/app.svelte';
  import type { InsView } from '../lib/families/types';

  let { ins }: { ins: InsView } = $props();
  const bar = $derived(ins.iPct !== undefined);
</script>

<aside class="blueprint" style="position:sticky;top:16px" aria-label="Selected event">
  <Corners />
  <div style="padding:20px 22px;border-bottom:1px solid var(--color-divider)">
    <div style="display:flex;gap:10px;align-items:center"><span class="tag tag-accent">{ins.codesLabel}</span><span style="font-size:13px" class="muted">{ins.date}</span></div>
    <h3 style="font-size:28px;margin:12px 0 8px">{ins.title}</h3>
    <p style="font-size:16px;line-height:1.55;margin:0;text-wrap:pretty">{ins.lead}</p>
    {#if ins.noCash}<div style="margin-top:12px;display:inline-flex;font-size:13px;padding:5px 10px;border:1px dashed var(--color-text)">State change only · no money moves</div>{/if}
  </div>
  {#if ins.hasCash}
    <div style="padding:16px 22px;border-bottom:1px solid var(--color-divider)">
      <h6 style="margin:0 0 10px" class="muted">{ins.cashTitle}</h6>
      {#if bar}
        <div style="display:flex;height:12px;background:var(--color-neutral-200)"><div style="width:{ins.iPct}%;background:var(--color-neutral-500);transition:width .2s"></div><div style="width:{ins.pPct}%;background:var(--color-accent-600);transition:width .2s"></div><div style="width:{ins.oPct}%;background:var(--color-text)"></div></div>
      {/if}
      {#each ins.cashRows as r (r.label)}
        <div style="display:flex;justify-content:space-between;gap:12px;padding:8px 0;border-bottom:1px solid var(--color-divider);font-size:15px"><span style="display:flex;gap:8px;align-items:center"><span style="width:10px;height:10px;background:{r.sw};flex:none"></span>{r.label}</span><span style="white-space:nowrap">{r.value}</span></div>
      {/each}
      <div style="display:flex;justify-content:space-between;padding-top:9px;font-family:var(--font-heading);font-weight:600;font-size:19px"><span>{ins.totalLabel}</span><span>{ins.total}</span></div>
    </div>
  {/if}
  <div style="padding:16px 22px;border-bottom:1px solid var(--color-divider)">
    <h6 style="margin:0 0 6px" class="muted">Contract state</h6>
    <table style="width:100%;border-collapse:collapse;font-size:14px">
      <thead><tr style="font-size:11px;letter-spacing:0.06em;text-transform:uppercase" class="muted"><th scope="col" style="text-align:left;font-weight:400;padding-bottom:4px">Variable</th><th scope="col" style="text-align:right;font-weight:400">Before</th><th scope="col" style="text-align:right;font-weight:400">After</th></tr></thead>
      <tbody>
        {#each ins.state as v (v.label)}
          <tr style="border-top:1px solid var(--color-divider)"><th scope="row" style="text-align:left;font-weight:400;padding:7px 0">{v.label}</th><td style="text-align:right" class="muted">{v.before}</td><td style="text-align:right;font-weight:{v.fw ?? 400}">{v.after}</td></tr>
        {/each}
      </tbody>
    </table>
    {#if ins.showBal}
      <div style="margin-top:12px;display:grid;grid-template-columns:44px minmax(0,1fr);gap:6px 10px;align-items:center;font-size:12px" class="muted" aria-hidden="true">
        <span>Before</span><div style="height:10px;background:var(--color-neutral-200)"><div style="height:100%;width:{ins.bPct}%;background:var(--color-accent-400)"></div></div>
        <span>After</span><div style="height:10px;background:var(--color-neutral-200);display:flex"><div style="height:100%;width:{ins.aPct}%;background:var(--color-accent-600);transition:width .2s"></div><div style="height:100%;width:{ins.dPct}%;background:repeating-linear-gradient(135deg,var(--color-accent-600) 0 2px,transparent 2px 5px)"></div></div>
      </div>
    {/if}
  </div>
  <div style="padding:16px 22px;border-bottom:1px solid var(--color-divider)">
    <h6 style="margin:0 0 6px" class="muted">Why did this happen?</h6>
    <p style="font-size:14px;line-height:1.55;margin:0;text-wrap:pretty">{ins.cause}</p>
  </div>
  <button class="plain tint" aria-expanded={app.techOpen} aria-controls="aside-mech" onclick={() => (app.techOpen = !app.techOpen)} style="width:100%;display:flex;justify-content:space-between;padding:12px 22px;font-family:var(--font-heading);font-weight:600;font-size:16px"><span>ACTUS mechanics</span><span style="font-family:var(--font-body);font-weight:400;font-size:13px" class="muted">{app.techOpen ? 'Hide' : 'Events · state transitions · payoffs'}</span></button>
  {#if app.techOpen}<Mechanics id="aside-mech" mech={ins.mech} meta={ins.meta} />{/if}
  <div style="display:flex;padding:8px 10px;border-top:1px solid var(--color-divider)"><button onclick={() => step(-1)} class="btn btn-ghost">← Previous event</button><button onclick={() => step(1)} class="btn btn-ghost" style="margin-left:auto">Next event →</button></div>
</aside>
