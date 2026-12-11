<script lang="ts">
  // A drag-to-scrub region over the charts. Maps the pointer's x position
  // to a contract time and jumps to the nearest event.
  import type { Snippet } from 'svelte';
  import { go } from '../lib/app.svelte';
  import { nearest } from '../lib/loans';

  interface Props {
    events: { t: number }[];
    span: number;
    style?: string;
    children: Snippet;
  }
  let { events, span, style = '', children }: Props = $props();
  let drag = false;

  function to(e: PointerEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const fr = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
    go(nearest(events, fr * span));
  }
  function down(e: PointerEvent) {
    drag = true;
    try {
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    } catch {
      // Capture is best effort.
    }
    to(e);
  }
  const move = (e: PointerEvent) => drag && to(e);
  const up = () => (drag = false);
</script>

<div role="presentation" onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up}
  style="position:relative;touch-action:none;cursor:ew-resize;user-select:none;{style}">
  {@render children()}
</div>
