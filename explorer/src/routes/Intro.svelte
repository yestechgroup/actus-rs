<script lang="ts">
  import Corners from '../components/Corners.svelte';
  import Seg from '../components/Seg.svelte';
  import { PLAIN, TYPES, type LoanTerms, type LoanType } from '../lib/catalog';
  import { cap, f0, fd, pc } from '../lib/format';
  import { FW } from '../lib/loans';
  import { paths } from '../lib/loanView';
  import { app, goHome, loanSim, product, scrollTop } from '../lib/app.svelte';

  let p = $derived(product());
  let t = $derived(app.terms as unknown as LoanTerms);
  let type = $derived(app.type as LoanType);
  let sim = $derived(loanSim(app.terms, app.type));
  let fw = $derived(FW[t.freq]);
  let R = $derived(pc(t.rate / 100));
  let P = $derived(f0(t.principal));
  let story = $derived.by(() => {
    const rt = t.variable ? ` a variable rate starting at ${R}` : ` ${R} a year`;
    return app.narr
      ? `${p.who} borrows ${P} to ${p.p3}. ${p.pron} agrees to repay it over ${t.years} years at${rt}, with ${fw} repayments.`
      : `You borrow ${P} to ${p.p2}. You agree to repay it over ${t.years} years at${rt}, with ${fw} repayments.`;
  });
  let pays = $derived(sim.ev.filter((x) => x.kind === 'PAY'));
  let lastPay = $derived(pays[pays.length - 1]);
  let pv = $derived(paths(sim, Infinity, t.years, sim.maxPay * 1.15, t.principal * 1.06));
  let steps = $derived([
    { n: '01', title: 'Borrow', body: `${P} is advanced on ${fd(sim.ev[0].date)}. Interest starts to accrue at ${R} a year.` },
    type === 'PAM'
      ? { n: '02', title: 'Pay interest', body: `${sim.n - 1} ${fw} payments of ${f0(sim.firstPay)} cover interest only. The debt does not fall.` }
      : type === 'LAM'
        ? { n: '02', title: 'Repay', body: `${sim.n} ${fw} repayments. Each reduces the debt by ${f0(t.principal / sim.n)} plus interest on what is left, so they start at ${f0(sim.firstPay)} and shrink.` }
        : { n: '02', title: 'Repay', body: `${sim.n} ${fw} repayments of ${f0(sim.firstPay)}. Each pays the interest due first; the rest reduces the debt.` },
    type === 'PAM'
      ? { n: '03', title: 'Repay in one go', body: `On ${fd(lastPay.date)}, ${f0(sim.lastPay)} repays the full principal plus the last interest.` }
      : { n: '03', title: 'Finish', body: `On ${fd(lastPay.date)} the last repayment brings the balance to zero.` },
  ]);
  let termRows = $derived([
    { k: 'Amount borrowed', v: P },
    { k: 'Interest rate', v: `${R} ${t.variable ? 'variable' : 'fixed'}` },
    { k: 'Term', v: `${t.years} years` },
    { k: 'Repayments', v: `${cap(fw)}, ${sim.n} in total` },
    { k: 'Structure', v: `${PLAIN[type]} (${type})` },
    { k: 'Total interest', v: f0(sim.totI) },
  ]);

  function explore(asType?: LoanType) {
    if (asType) app.type = asType;
    app.view = 'explore';
    scrollTop();
  }
</script>

<main style="max-width:1320px;margin:0 auto;padding:28px 40px 112px">
  <nav aria-label="Breadcrumb" style="display:flex;gap:8px;align-items:center;font-size:14px" class="muted">
    <button class="plain link" onclick={goHome}>All products</button><span>/</span><span>{p.cat}</span><span>/</span><span style="color:var(--color-text)">{p.name}</span>
  </nav>
  <section style="display:grid;grid-template-columns:minmax(0,6fr) minmax(0,6fr);gap:56px;margin-top:36px;align-items:start">
    <div>
      <div style="display:flex;gap:10px;align-items:center"><span class="tag tag-accent">{type} · {TYPES[type]}</span><span style="font-size:13px" class="muted">{p.cat}</span></div>
      <h1 style="font-size:72px;line-height:0.95;margin:16px 0 20px">{p.name}</h1>
      <p style="font-size:22px;line-height:1.45;margin:0;text-wrap:pretty">{story}</p>
      <div style="display:flex;gap:10px;align-items:center;margin-top:18px;font-size:13px" class="muted">
        <span>Tell it as</span>
        <Seg label="Tell it as" opts={[[true, p.who ?? 'Character'], [false, 'You']]} value={app.narr} onpick={(v) => (app.narr = v)} />
      </div>
      <h2 style="font-size:26px;margin:44px 0 14px">How it works</h2>
      <ol style="list-style:none;margin:0;padding:0;display:grid;grid-template-columns:repeat(3,minmax(0,1fr));border:1px solid var(--color-divider)">
        {#each steps as s (s.n)}
          <li style="padding:18px 18px 20px;border-right:1px solid var(--color-divider);display:flex;flex-direction:column;gap:8px">
            <span style="font-family:var(--font-heading);font-weight:600;font-size:15px;color:var(--color-accent-700)">{s.n}</span>
            <span style="font-family:var(--font-heading);font-weight:600;font-size:22px">{s.title}</span>
            <span style="font-size:15px;line-height:1.5;text-wrap:pretty">{s.body}</span>
          </li>
        {/each}
      </ol>
      <div style="display:flex;gap:14px;align-items:center;margin-top:36px;flex-wrap:wrap">
        <button onclick={() => explore()} class="btn btn-primary blueprint" style="font-size:17px;padding:13px 22px"><Corners />Explore the lifecycle →</button>
        {#if type !== 'PAM'}
          <button onclick={() => explore('PAM')} class="btn btn-ghost" style="font-size:16px">How would this work as a bullet loan?</button>
        {/if}
      </div>
    </div>
    <div style="display:flex;flex-direction:column;gap:28px">
      <figure class="blueprint" style="padding:20px 22px 16px;margin:0">
        <Corners />
        <div style="display:flex;justify-content:space-between;font-size:13px" class="muted"><span>Outstanding principal</span><span>{P} → $0 over {t.years} years</span></div>
        <div style="height:170px;margin-top:10px">
          <svg viewBox="0 0 1000 160" preserveAspectRatio="none" style="width:100%;height:100%;display:block;overflow:visible" role="img" aria-label="Outstanding principal over the life of the loan">
            <path d={pv.bal.area} style="fill:var(--color-accent-300);opacity:0.55"></path>
            <path d={pv.bal.line} style="fill:none;stroke:var(--color-accent-700);stroke-width:2" vector-effect="non-scaling-stroke"></path>
            <line x1="0" y1="160" x2="1000" y2="160" style="stroke:var(--color-text)" vector-effect="non-scaling-stroke"></line>
          </svg>
        </div>
        <div style="display:flex;justify-content:space-between;font-size:13px;margin-top:18px" class="muted">
          <span>Each payment, split</span>
          <span style="display:flex;gap:14px"><span style="display:flex;gap:6px;align-items:center"><span style="width:10px;height:10px;background:var(--color-neutral-500)"></span>Interest</span><span style="display:flex;gap:6px;align-items:center"><span style="width:10px;height:10px;background:var(--color-accent-600)"></span>Principal</span></span>
        </div>
        <div style="height:110px;margin-top:10px">
          <svg viewBox="0 0 1000 200" preserveAspectRatio="none" style="width:100%;height:100%;display:block;overflow:visible" role="img" aria-label="Interest and principal in each payment">
            <path d={pv.iP} style="fill:var(--color-neutral-500)"></path>
            <path d={pv.pP} style="fill:var(--color-accent-600)"></path>
            <line x1="0" y1="200" x2="1000" y2="200" style="stroke:var(--color-text)" vector-effect="non-scaling-stroke"></line>
          </svg>
        </div>
        <figcaption style="font-size:12px;margin-top:10px">Figure 1 · {p.name}, {P} at {R}, {t.years} years, {fw}. Total interest {f0(sim.totI)}, evaluated by the actus-rs engine.</figcaption>
      </figure>
      <div>
        <h3 style="font-size:20px;margin:0 0 6px">The terms</h3>
        <table class="table">
          <tbody>
            {#each termRows as r (r.k)}
              <tr><th scope="row" style="color:var(--color-neutral-700);font-weight:400;text-transform:none;letter-spacing:0;font-size:14px;border-bottom-color:color-mix(in srgb, var(--color-text) 8%, transparent)">{r.k}</th><td style="text-align:right">{r.v}</td></tr>
            {/each}
          </tbody>
        </table>
      </div>
    </div>
  </section>
</main>
