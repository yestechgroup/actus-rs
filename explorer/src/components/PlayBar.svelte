<script lang="ts">
  // Play/pause, previous/next and the current date.
  import Corners from './Corners.svelte';
  import { app, step, togglePlay } from '../lib/app.svelte';

  interface Props {
    atEnd: boolean;
    date: string;
    sub: string;
    small?: boolean;
  }
  let { atEnd, date, sub, small = false }: Props = $props();
  let label = $derived(app.playing ? 'Pause' : atEnd ? 'Replay' : 'Play');
</script>

<div style="display:flex;align-items:center;gap:{small ? 8 : 10}px">
  <button onclick={togglePlay} class="btn btn-primary blueprint" style={small ? 'min-width:84px;height:36px' : 'min-width:96px;height:40px;font-size:16px'}><Corners />{label}</button>
  <button onclick={() => step(-1)} aria-label="Previous event" class="btn btn-secondary btn-icon" style={small ? '' : 'height:40px;width:40px;font-size:18px'}>‹</button>
  <button onclick={() => step(1)} aria-label="Next event" class="btn btn-secondary btn-icon" style={small ? '' : 'height:40px;width:40px;font-size:18px'}>›</button>
  <div style="display:flex;flex-direction:column;margin-left:{small ? 6 : 8}px" aria-live="polite">
    <span style="font-family:var(--font-heading);font-weight:600;font-size:{small ? 21 : 24}px;line-height:1">{date}</span>
    <span style="font-size:12px" class="muted">{sub}</span>
  </div>
</div>
