<script lang="ts">
  import { onMount } from 'svelte';
  import { loadEngine } from './lib/engine';
  import { app, fromHash, goHome, goMap, step, togglePlay, toHash } from './lib/app.svelte';
  import Discover from './routes/Discover.svelte';
  import Intro from './routes/Intro.svelte';
  import LoanExplorer from './routes/LoanExplorer.svelte';
  import FamilyExplorer from './routes/FamilyExplorer.svelte';
  import Advanced from './routes/Advanced.svelte';

  let status = $state<'loading' | 'ready' | 'error'>('loading');
  let error = $state('');
  let lastHash = '';

  onMount(() => {
    loadEngine().then(
      () => {
        fromHash(location.hash);
        lastHash = toHash();
        status = 'ready';
      },
      (e: unknown) => {
        error = e instanceof Error ? e.message : String(e);
        status = 'error';
      },
    );
    const onHash = () => {
      if (location.hash !== lastHash) {
        fromHash(location.hash);
        lastHash = toHash();
      }
    };
    window.addEventListener('hashchange', onHash);
    return () => window.removeEventListener('hashchange', onHash);
  });

  // Keep the URL in step with the state (replace, so sliders do not flood
  // the history; a new screen pushes an entry).
  let lastPath = '';
  $effect(() => {
    if (status !== 'ready') return;
    const h = toHash();
    if (h === lastHash) return;
    const path = h.split('?')[0];
    if (path !== lastPath) history.pushState(null, '', h);
    else history.replaceState(null, '', h);
    lastHash = h;
    lastPath = path;
  });

  $effect(() => {
    const titles: Record<string, string> = { discover: 'ACTUS Explorer', advanced: 'Advanced · ACTUS Explorer' };
    document.title = titles[app.view] ?? 'ACTUS Explorer';
  });

  function onKey(e: KeyboardEvent) {
    if (app.view !== 'explore' && app.view !== 'fam') return;
    const tg = (e.target as HTMLElement | null)?.tagName;
    if (tg === 'INPUT' || tg === 'TEXTAREA' || tg === 'SELECT') return;
    if (e.key === 'ArrowRight') {
      e.preventDefault();
      step(1);
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      step(-1);
    } else if (e.key === ' ' && tg !== 'BUTTON') {
      e.preventDefault();
      togglePlay();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<a class="skip-link" href="#main" onclick={(e) => { e.preventDefault(); document.getElementById('main')?.focus(); }}>Skip to content</a>
<div class="page">
  <header style="display:flex;align-items:center;gap:32px;padding:14px 40px;border-bottom:1px solid var(--color-divider)">
    <button class="plain" onclick={goHome} style="display:flex;align-items:center;gap:10px" aria-label="ACTUS Explorer home">
      <span style="width:18px;height:18px;border:1px solid var(--color-text);display:flex;align-items:center;justify-content:center;box-sizing:border-box"><span style="width:8px;height:8px;background:var(--color-accent)"></span></span>
      <span style="font-family:var(--font-heading);font-weight:600;font-size:21px;letter-spacing:0.01em">ACTUS Explorer</span>
    </button>
    <nav aria-label="Main" style="display:flex;gap:2px;align-items:center;font-size:14px">
      <button class="plain" onclick={goHome} aria-current={app.view !== 'advanced' ? 'page' : undefined} style="padding:6px 12px;border-bottom:2px solid {app.view !== 'advanced' ? 'var(--color-accent)' : 'transparent'};color:{app.view !== 'advanced' ? 'var(--color-accent-800)' : 'inherit'}">Explore</button>
      <span title="Coming later" style="padding:6px 12px;color:var(--color-neutral-700)">Compare</span>
      <button class="plain hover-text-accent" onclick={() => goMap()} style="padding:6px 12px">ACTUS map</button>
      <button class="plain hover-text-accent" onclick={() => (app.view = 'advanced')} aria-current={app.view === 'advanced' ? 'page' : undefined} style="padding:6px 12px;border-bottom:2px solid {app.view === 'advanced' ? 'var(--color-accent)' : 'transparent'};color:{app.view === 'advanced' ? 'var(--color-accent-800)' : 'inherit'}">Advanced</button>
    </nav>
    <div style="margin-left:auto;display:flex;gap:8px;align-items:center;font-size:12px" class="muted">
      <span class="tag tag-outline">actus-wasm engine</span><span>Every figure is evaluated in your browser</span>
    </div>
  </header>

  <div id="main" tabindex="-1" style="outline:none">
    {#if status === 'loading'}
      <main style="max-width:1320px;margin:0 auto;padding:64px 40px" aria-busy="true">
        <p class="muted">Loading the ACTUS engine…</p>
      </main>
    {:else if status === 'error'}
      <main style="max-width:1320px;margin:0 auto;padding:64px 40px">
        <h1 style="font-size:42px">The engine did not load</h1>
        <p>{error}</p>
      </main>
    {:else if app.view === 'discover'}
      <Discover />
    {:else if app.view === 'intro'}
      <Intro />
    {:else if app.view === 'explore'}
      <LoanExplorer />
    {:else if app.view === 'fam'}
      <FamilyExplorer />
    {:else if app.view === 'advanced'}
      <Advanced />
    {:else}
      <main style="max-width:1320px;margin:0 auto;padding:64px 40px">
        <h1 style="font-size:42px">Nothing here</h1>
        <p>That link does not point to a product in the Explorer.</p>
        <button class="btn btn-secondary" onclick={goHome}>Back to all products</button>
      </main>
    {/if}
  </div>
</div>
