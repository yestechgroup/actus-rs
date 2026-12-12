<script lang="ts">
  import { tick } from 'svelte';
  import Corners from '../components/Corners.svelte';
  import { PRODUCTS, TAX, TI, glyph, taxPath } from '../lib/catalog';
  import { engine } from '../lib/engine';
  import { app, goMap, open } from '../lib/app.svelte';

  const IMPL = new Set(engine.contractTypes().map((t) => t.acronym));
  const live = PRODUCTS.filter((x) => x.live);
  const demoOf: Record<string, (typeof PRODUCTS)[number]> = {};
  for (const x of live) if (!demoOf[x.type]) demoOf[x.type] = x;
  const kinds = new Set(live.map((x) => x.cat)).size;
  const plate = [
    { n: String(Object.keys(TI).length), label: 'contract types in the ACTUS taxonomy' },
    { n: String(IMPL.size), label: 'implemented in the actus-rs engine' },
    { n: String(live.length), label: `explorable here, across ${kinds} kinds of product` },
  ];
  const cats: { name: string; items: (typeof PRODUCTS)[number][] }[] = [];
  for (const x of PRODUCTS) {
    let c = cats.find((c) => c.name === x.cat);
    if (!c) cats.push((c = { name: x.cat, items: [] }));
    c.items.push(x);
  }

  let sel = $derived(app.selType && TI[app.selType] ? app.selType : null);
  let selInfo = $derived(sel ? { ...TI[sel], code: sel, path: taxPath(sel).join(' › '), impl: IMPL.has(sel), demo: demoOf[sel] } : null);

  // Scroll to the map when asked to (header link, "see where it sits").
  $effect(() => {
    if (app.scrollMap === 0) return;
    void app.scrollMap;
    tick().then(() => {
      const el = document.getElementById('taxonomy');
      if (el) window.scrollTo({ top: el.getBoundingClientRect().top + window.scrollY - 16, behavior: 'smooth' });
    });
  });
</script>

{#snippet glyphBars(type: string)}
  {#each glyph(type) as g, i (i)}
    <div style="flex:1;display:flex;flex-direction:column;justify-content:flex-end;height:44px">
      <div style="height:{g.o}px;border:1px solid var(--color-text);border-bottom:0;box-sizing:border-box"></div>
      <div style="height:{g.p}px;background:var(--color-accent-600)"></div>
      <div style="height:{g.i}px;background:var(--color-neutral-500)"></div>
    </div>
  {/each}
{/snippet}

<main style="max-width:1320px;margin:0 auto;padding:64px 40px 112px">
  <section style="display:grid;grid-template-columns:minmax(0,7fr) minmax(0,5fr);gap:56px;align-items:end">
    <div>
      <div class="eyebrow">One standard for financial contracts</div>
      <h1 style="font-size:84px;line-height:0.95;letter-spacing:-0.02em;margin:18px 0 22px;text-wrap:balance">How do financial contracts actually work?</h1>
      <p style="font-size:20px;line-height:1.5;margin:0;max-width:620px;color:var(--color-neutral-800);text-wrap:pretty">Loans, savings, shares, swaps, options and guarantees look like different worlds. ACTUS describes all of them with about thirty contract types built from the same parts: terms, scheduled events, a changing state, and the payments those events produce.</p>
      <div style="display:flex;gap:12px;align-items:center;margin-top:32px">
        <button onclick={() => goMap()} class="btn btn-primary blueprint" style="font-size:17px;padding:13px 22px"><Corners />Explore the contract map ↓</button>
        <button onclick={() => open('mortgage')} class="btn btn-ghost" style="font-size:16px">Or start with a home mortgage</button>
      </div>
    </div>
    <div class="blueprint">
      <Corners />
      {#each plate as n (n.label)}
        <div style="display:grid;grid-template-columns:96px minmax(0,1fr);align-items:center;gap:16px;padding:16px 22px;border-bottom:1px solid var(--color-divider)">
          <span style="font-family:var(--font-heading);font-weight:600;font-size:52px;line-height:1;color:var(--color-accent-700)">{n.n}</span>
          <span style="font-size:15px;line-height:1.4">{n.label}</span>
        </div>
      {/each}
    </div>
  </section>

  <section id="taxonomy" style="margin-top:80px" aria-labelledby="map-title">
    <div style="display:flex;align-items:flex-end;justify-content:space-between;gap:24px;padding-bottom:14px;border-bottom:1px solid var(--color-divider)">
      <div>
        <h2 id="map-title" style="margin:0;font-size:36px">The ACTUS contract map</h2>
        <p style="margin:6px 0 0;font-size:15px;color:var(--color-neutral-800);max-width:640px">Every product on this site is an instance of one of these types. Select a type to see what it describes and which products use it.</p>
      </div>
      <div style="display:flex;gap:18px;font-size:13px;flex:none">
        <span style="display:flex;gap:7px;align-items:center"><span style="width:18px;height:12px;border:1px solid var(--color-text)"></span>In actus-rs</span>
        <span style="display:flex;gap:7px;align-items:center"><span style="width:18px;height:12px;border:1px dashed var(--color-neutral-600)"></span>Standard only</span>
        <span style="display:flex;gap:7px;align-items:center"><span style="width:7px;height:7px;background:var(--color-accent)"></span>Explorable here</span>
      </div>
    </div>
    <div style="display:flex;gap:20px;margin-top:22px">
      {#each TAX as f (f.name)}
        <div style="flex:{f.groups.length} 1 0;min-width:0">
          <div style="font-family:var(--font-heading);font-weight:600;font-size:19px;padding:6px 0 8px;border-top:2px solid var(--color-text)">{f.name}</div>
          <div style="display:flex;gap:8px">
            {#each f.groups as g, gi (gi)}
              <div style="flex:1 1 0;min-width:0;display:flex;flex-direction:column;gap:6px">
                <div style="font-size:11px;letter-spacing:0.06em;text-transform:uppercase;color:var(--color-neutral-700);line-height:1.35;padding:4px 0 6px;border-top:1px solid var(--color-divider)">{g.a || ' '}<br />{g.b || ' '}</div>
                {#each g.types as code (code)}
                  {@const on = code === sel}
                  {@const impl = IMPL.has(code)}
                  <button
                    class="plain hover-accent"
                    aria-pressed={on}
                    onclick={() => (app.selType = on ? null : code)}
                    title={TI[code].name}
                    style="padding:7px 9px 8px;border:1px {impl ? 'solid' : 'dashed'} {on ? 'var(--color-accent)' : impl ? 'var(--color-text)' : 'var(--color-neutral-500)'};background:{on ? 'var(--color-accent)' : 'transparent'};color:{on ? 'var(--color-bg)' : impl ? 'var(--color-text)' : 'var(--color-neutral-700)'};display:flex;flex-direction:column;gap:1px"
                  >
                    <span style="font-family:var(--font-heading);font-weight:600;font-size:18px;line-height:1.05;display:flex;justify-content:space-between;align-items:center">{code}{#if demoOf[code]}<span style="width:7px;height:7px;background:{on ? 'var(--color-bg)' : 'var(--color-accent)'}"></span>{/if}</span>
                    <span style="font-size:11px;line-height:1.25;color:{on ? 'var(--color-bg)' : 'var(--color-neutral-700)'}">{TI[code].name}</span>
                  </button>
                {/each}
              </div>
            {/each}
          </div>
        </div>
      {/each}
    </div>
    <div class="blueprint" style="margin-top:28px" aria-live="polite">
      <Corners />
      {#if selInfo}
        <div style="display:grid;grid-template-columns:minmax(0,5fr) minmax(0,4fr) minmax(0,3fr)">
          <div style="padding:22px 24px;border-right:1px solid var(--color-divider)">
            <div style="display:flex;gap:10px;align-items:center"><span class="tag tag-accent">{selInfo.code}</span><span style="font-size:13px" class="muted">{selInfo.path}</span></div>
            <h3 style="font-size:34px;margin:12px 0 8px">{selInfo.name}</h3>
            <p style="margin:0;font-size:17px;line-height:1.5;text-wrap:pretty">{selInfo.desc}</p>
          </div>
          <div style="padding:22px 24px;border-right:1px solid var(--color-divider)">
            <h4 class="muted" style="margin:0 0 8px;font-size:13px;letter-spacing:0.08em;text-transform:uppercase">Products that use it</h4>
            <p style="margin:0;font-size:16px;line-height:1.5">{selInfo.ex}</p>
            <h4 class="muted" style="margin:18px 0 8px;font-size:13px;letter-spacing:0.08em;text-transform:uppercase">Status</h4>
            <p style="margin:0;font-size:15px">{selInfo.impl ? 'Implemented in the actus-rs engine.' : 'In the ACTUS standard; not yet implemented in actus-rs.'}</p>
          </div>
          <div style="padding:22px 24px;display:flex;flex-direction:column;justify-content:center;gap:10px">
            {#if selInfo.demo}
              <button onclick={() => open(selInfo!.demo.id)} class="btn btn-primary blueprint" style="font-size:16px;padding:12px 18px"><Corners />Explore: {selInfo.demo.name} →</button>
            {:else}
              <p style="margin:0;font-size:14px" class="muted">{selInfo.impl ? 'The interactive demo is waiting for a validated preset from the test corpus.' : 'No interactive demo yet.'}</p>
            {/if}
            {#if selInfo.impl}
              <a href="#/advanced/{selInfo.code}" class="btn btn-ghost" style="justify-content:flex-start">Open {selInfo.code} in the Advanced view</a>
            {/if}
          </div>
        </div>
      {:else}
        <p style="margin:0;padding:22px 24px;font-size:17px;line-height:1.5;max-width:780px;text-wrap:pretty">A mortgage and a bond look nothing alike to a customer, yet both are fixed-income contracts with a principal, an interest rate and a schedule. A swap is two such contracts joined together, and a guarantee is a contract about another contract. Select any type above to see where it fits.</p>
      {/if}
    </div>
  </section>

  <section style="margin-top:80px;display:flex;justify-content:space-between;align-items:flex-end;gap:24px;padding-bottom:14px;border-bottom:1px solid var(--color-divider)">
    <div>
      <h2 style="margin:0;font-size:36px">Explore a product</h2>
      <p style="margin:6px 0 0;font-size:15px;color:var(--color-neutral-800)">Familiar products from each part of the map.{live.length < PRODUCTS.length ? ' Dashed cards are waiting for a validated preset.' : ' Each one opens its whole lifecycle, evaluated by the engine.'}</p>
    </div>
    <div style="display:flex;gap:18px;font-size:13px;flex:none">
      <span style="display:flex;gap:7px;align-items:center"><span style="width:12px;height:12px;background:var(--color-neutral-500)"></span>Interest and fees</span>
      <span style="display:flex;gap:7px;align-items:center"><span style="width:12px;height:12px;background:var(--color-accent-600)"></span>Principal and payouts</span>
      <span style="display:flex;gap:7px;align-items:center"><span style="width:12px;height:12px;border:1px solid var(--color-text);box-sizing:border-box"></span>Purchases and sales</span>
    </div>
  </section>
  {#each cats as cat (cat.name)}
    <section style="margin-top:40px" aria-label={cat.name}>
      <div style="display:flex;align-items:baseline;gap:14px;padding-bottom:10px">
        <h3 style="margin:0;font-size:26px">{cat.name}</h3>
        <span style="font-size:13px" class="muted">{cat.items.length} {cat.items.length === 1 ? 'product' : 'products'}</span>
      </div>
      <div style="display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:20px;margin-top:8px">
        {#each cat.items as p (p.id)}
          {#if p.live}
            <a href="#/p/{p.id}" class="blueprint tint" style="position:relative;box-sizing:border-box;color:inherit;text-decoration:none;display:flex;flex-direction:column;gap:14px;padding:20px;border:1px solid var(--color-divider);transition:background .15s">
              <Corners />
              <div style="display:flex;justify-content:space-between;gap:12px;align-items:flex-start"><span style="font-family:var(--font-heading);font-weight:600;font-size:23px;line-height:1.05">{p.name}</span><span class="tag tag-accent">{p.type}</span></div>
              <p style="margin:0;font-size:14px;line-height:1.5;color:var(--color-neutral-800);text-wrap:pretty;min-height:63px">{p.desc}</p>
              <div aria-hidden="true" style="display:flex;align-items:flex-end;gap:3px;height:44px;border-bottom:1px solid var(--color-text)">{@render glyphBars(p.type)}</div>
              <span style="font-family:var(--font-heading);font-weight:600;font-size:16px;color:var(--color-accent-700)">Explore lifecycle →</span>
            </a>
          {:else}
            <div style="position:relative;box-sizing:border-box;display:flex;flex-direction:column;gap:14px;padding:20px;border:1px dashed var(--color-divider)">
              <div style="display:flex;justify-content:space-between;gap:12px;align-items:flex-start"><span style="font-family:var(--font-heading);font-weight:600;font-size:23px;line-height:1.05;color:var(--color-neutral-700)">{p.name}</span><span class="tag tag-neutral">{p.type}</span></div>
              <p style="margin:0;font-size:14px;line-height:1.5;color:var(--color-neutral-700);text-wrap:pretty;min-height:63px">{p.desc}</p>
              <div aria-hidden="true" style="display:flex;align-items:flex-end;gap:3px;height:44px;border-bottom:1px solid var(--color-neutral-500);opacity:0.5">{@render glyphBars(p.type)}</div>
              <span style="font-size:13px" class="muted">Waiting for a validated preset</span>
            </div>
          {/if}
        {/each}
      </div>
    </section>
  {/each}
</main>
