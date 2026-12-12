<script lang="ts" generics="T">
  // A segmented control: one pressed button per option.
  interface Props {
    opts: [T, string][];
    value: T;
    onpick: (v: T) => void;
    label: string;
    fill?: boolean;
    titles?: string[];
  }
  let { opts, value, onpick, label, fill = false, titles }: Props = $props();
</script>

<div class="segs" class:fill role="group" aria-label={label}>
  {#each opts as [v, l], i (String(v))}
    <button type="button" aria-pressed={v === value} title={titles?.[i]} onclick={() => onpick(v)}>{l}</button>
  {/each}
</div>
