<script lang="ts">
  // The row of headline figures, with the change against the original terms.
  let { stats }: { stats: { label: string; value: string; delta: string; dColor: string }[] } = $props();
</script>

<section aria-label="Key figures" style="display:grid;grid-template-columns:repeat({stats.length},minmax(0,1fr));border:1px solid var(--color-divider);margin-top:28px">
  {#each stats as s (s.label)}
    <div style="padding:14px 20px;border-right:1px solid var(--color-divider);display:flex;flex-direction:column;gap:2px">
      <span style="font-size:12px;letter-spacing:0.06em;text-transform:uppercase" class="muted">{s.label}</span>
      <span style="font-family:var(--font-heading);font-weight:600;font-size:34px;line-height:1.1">{s.value}</span>
      <span style="font-size:13px;min-height:19px;color:{s.dColor}">{s.delta}</span>
    </div>
  {/each}
</section>
