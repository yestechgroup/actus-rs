<script lang="ts">
  // Shortcuts to the notable events.
  import { go } from '../lib/app.svelte';
  let { jumps, idx }: { jumps: { label: string; i: number }[]; idx: number } = $props();
</script>

<div role="group" aria-label="Jump to" style="display:flex;gap:6px;flex-wrap:wrap">
  {#each jumps as j (j.label)}
    <button class="plain hover-accent" aria-current={j.i === idx ? 'step' : undefined} onclick={() => go(j.i)}
      style="font-size:13px;padding:5px 10px;border:1px solid {j.i === idx ? 'var(--color-accent)' : 'var(--color-divider)'};background:{j.i === idx ? 'var(--color-accent-100)' : 'transparent'}">{j.label}</button>
  {/each}
</div>
