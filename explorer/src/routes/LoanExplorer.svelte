<script lang="ts">
  // The loan lifecycle: change the terms, then follow every ACTUS event the
  // engine generates, as a timeline (A), charts (B) or a story (C).
  import AsideInspector from '../components/AsideInspector.svelte';
  import Corners from '../components/Corners.svelte';
  import Jumps from '../components/Jumps.svelte';
  import Mechanics from '../components/Mechanics.svelte';
  import PlayBar from '../components/PlayBar.svelte';
  import Scrub from '../components/Scrub.svelte';
  import Seg from '../components/Seg.svelte';
  import Stats from '../components/Stats.svelte';
  import { LOAN_TYPES, PLAIN, TYPES, type Freq, type LoanTerms, type LoanType } from '../lib/catalog';
  import { cap, f0, f2, fd, fds, pc, START_YEAR } from '../lib/format';
  import { FW, nearest } from '../lib/loans';
  import { buildIns, paths, type Ins } from '../lib/loanView';
  import { app, change, go, goHome, isChanged, loanSim, product, reset, scrollTop, setTerm, stop, type Dir } from '../lib/app.svelte';

  const A7 = 'var(--color-accent-700)';
  const N7 = 'var(--color-neutral-700)';

  let p = $derived(product());
  let base = $derived(p.terms as unknown as LoanTerms);
  let t = $derived(app.terms as unknown as LoanTerms);
  let type = $derived(app.type as LoanType);
  let sim = $derived(loanSim(app.terms, app.type));
  let bs = $derived(loanSim(p.terms!, p.type));
  let changed = $derived(isChanged());
  let ghost = $derived(changed);
  let ev = $derived(sim.ev);
  let idx = $derived(Math.min(app.idx, ev.length - 1));
  let e = $derived(ev[idx]);
  let fw = $derived(FW[t.freq]);
  let R = $derived(pc(t.rate / 100));
  let P = $derived(f0(t.principal));
  let ctx = $derived({ t, type, p, narr: app.narr, sim });
  let ins = $derived(buildIns(e, ctx));

  let story = $derived.by(() => {
    const rt = t.variable ? ` a variable rate starting at ${R}` : ` ${R} a year`;
    return app.narr
      ? `${p.who} borrows ${P} to ${p.p3}. ${p.pron} agrees to repay it over ${t.years} years at${rt}, with ${fw} repayments.`
      : `You borrow ${P} to ${p.p2}. You agree to repay it over ${t.years} years at${rt}, with ${fw} repayments.`;
  });
  const TYPE_NOTE: Record<LoanType, string> = {
    ANN: 'Equal repayments (ACTUS type ANN). Every repayment is the same size. Early on most of it is interest; later most of it is principal.',
    LAM: 'Equal principal (ACTUS type LAM). The debt falls by the same amount each time, so interest and repayments shrink.',
    PAM: 'Interest only (ACTUS type PAM). Only interest is paid along the way; the full principal is repaid in one payment at maturity.',
  };

  // ---- chart geometry ----
  let maxYears = $derived(Math.max(t.years, ghost ? base.years : 0));
  const X = (tt: number) => (tt / maxYears) * 1000;
  let maxY = $derived(Math.max(sim.maxPay, bs.maxPay) * 1.15);
  let maxBal = $derived(Math.max(t.principal, ghost ? base.principal : 0) * 1.06);
  let ch = $derived(paths(sim, e.t, maxYears, maxY, maxBal));
  let dotTop = $derived((ch.Yb(e.balAfter) / 160) * 100);
  let ghostLine = $derived(ghost ? ch.pathOf(bs.ev) : '');
  let playPct = $derived(X(e.t) / 10);
  let yearTicks = $derived.by(() => {
    const st = maxYears <= 10 ? 1 : maxYears <= 20 ? 2 : 5;
    const out: { pct: number; label: string }[] = [];
    for (let y = 0; y < maxYears; y += st) out.push({ pct: (y / maxYears) * 100, label: String(START_YEAR + y) });
    return out;
  });
  let rrMarks = $derived(ev.filter((x) => x.kind === 'RR').map((x) => X(x.t) / 10));
  let balLegend = $derived(`Now ${f0(e.balAfter)}` + (ghost ? ' · dashed: original' : ''));

  // ---- stats ----
  let stats = $derived.by(() => {
    const d = (v: number, b: number) => {
      if (!changed) return { delta: '', dColor: N7 };
      const x = v - b;
      if (Math.abs(x) < 0.5) return { delta: 'No change', dColor: N7 };
      return { delta: `${x > 0 ? '▲ +' : '▼ −'}${f0(Math.abs(x))} vs original`, dColor: x > 0 ? 'var(--color-text)' : A7 };
    };
    const reg = { ANN: t.variable ? 'Starting repayment' : `${cap(fw)} repayment`, LAM: 'First repayment', PAM: `${cap(fw)} interest` }[type];
    return [
      { label: reg, value: f0(sim.firstPay), ...d(sim.firstPay, bs.firstPay) },
      { label: type === 'PAM' ? 'Balloon at maturity' : 'Final repayment', value: f0(sim.lastPay), ...d(sim.lastPay, bs.lastPay) },
      { label: 'Total interest', value: f0(sim.totI), ...d(sim.totI, bs.totI) },
      { label: 'Total repaid', value: f0(sim.totPaid), ...d(sim.totPaid, bs.totPaid) },
    ];
  });

  // ---- notable events ----
  let pays = $derived(ev.filter((x) => x.kind === 'PAY'));
  let lastIdx = $derived(ev.indexOf(pays[pays.length - 1]));
  let firstPayIdx = $derived(ev.indexOf(pays[0]));
  let overtake = $derived(type !== 'PAM' ? ev.findIndex((x) => x.kind === 'PAY' && x.principal > x.interest) : -1);
  let rr1 = $derived(ev.findIndex((x) => x.kind === 'RR'));
  let half = $derived(nearest(ev, t.years / 2));
  let jumps = $derived.by(() => {
    const j = [{ label: 'Loan begins', i: 0 }, { label: 'First repayment', i: firstPayIdx }];
    if (overtake > firstPayIdx) j.push({ label: 'Principal overtakes interest', i: overtake });
    if (rr1 > 0) j.push({ label: 'First rate reset', i: rr1 });
    j.push({ label: 'Halfway', i: half }, { label: 'Final repayment', i: lastIdx });
    return j;
  });
  let curPos = $derived(
    e.kind === 'IED'
      ? `Contract start · event 1 of ${ev.length}`
      : `Year ${Math.min(t.years, Math.ceil(e.t - 1e-9) || 1)} · event ${idx + 1} of ${ev.length}`,
  );

  // ---- terms ----
  let pStep = $derived(base.principal >= 100000 ? 10000 : 1000);
  let pRange = $derived({ min: Math.max(pStep, Math.round((base.principal * 0.2) / pStep) * pStep), max: base.principal * 3, step: pStep });
  const num = (ev: Event) => +(ev.currentTarget as HTMLInputElement).value;

  // ---- A: timeline ----
  let years = $derived.by(() => {
    const Y = t.years;
    const yr = [...Array(Y)].map(() => ({ i: 0, p: 0, end: 0, evs: [] as number[] }));
    const yOf = (k: number) => (ev[k].kind === 'IED' ? 0 : Math.min(Y - 1, Math.max(0, Math.ceil(ev[k].t - 1e-9) - 1)));
    ev.forEach((x, k) => {
      const c = yr[yOf(k)];
      c.evs.push(k);
      if (x.kind === 'PAY') {
        c.i += x.interest;
        c.p += x.principal;
      }
      c.end = x.balAfter;
    });
    const totals = yr.map((c) => c.i + c.p).sort((a, b) => a - b);
    const med = totals[Math.floor(totals.length / 2)] || 1;
    const maxA = Math.max(...yr.map((c) => c.i + c.p).filter((v) => v <= med * 3)) * 1.08 || 1;
    return { yr, maxA, cy: yOf(idx) };
  });
  function selectYear(y: number) {
    const c = years.yr[y];
    if (!c) return;
    go(c.evs.find((k) => ev[k].kind === 'PAY') ?? c.evs[0]);
  }

  // ---- B: schedule ----
  let rowStart = $derived(Math.max(0, Math.min(idx - 3, ev.length - 7)));

  // ---- C: story ----
  let chapters = $derived.by(() => {
    const cl = [{ i: 0, title: 'Day one: the money changes hands' }, { i: firstPayIdx, title: 'The first repayment' }];
    if (overtake > firstPayIdx) cl.push({ i: overtake, title: 'Principal overtakes interest' });
    if (type === 'PAM') cl.push({ i: Math.max(firstPayIdx + 1, ev.indexOf(pays[Math.round(pays.length / 3)])), title: 'Year after year, the same payment' });
    if (rr1 > 0) cl.push({ i: rr1, title: 'Rates move' });
    cl.push({ i: half, title: 'Halfway there' }, { i: lastIdx, title: 'The last payment' });
    cl.sort((a, b) => a.i - b.i);
    return cl.filter((c, k) => k === 0 || c.i !== cl[k - 1].i).map((c) => ({ ...c, ins: buildIns(ev[c.i], ctx) }));
  });
  let activeCh = $derived(chapters.reduce((a, c, k) => (c.i <= idx ? k : a), 0));
  let epilogue = $derived.by(() => {
    const who = app.narr ? p.who : 'you';
    return `Over ${t.years} years ${who} ${app.narr ? 'repays' : 'repay'} ${f0(sim.totPaid)}: the ${P} borrowed plus ${f0(sim.totI)} of interest. That is ${f0(sim.totI / t.years)} of interest a year on average.`;
  });
  let alts = $derived(LOAN_TYPES.filter((k) => k !== type).map((k) => ({ k, label: `${PLAIN[k]}: ${f0(loanSim(app.terms, k).totI)} interest` })));
  let lastCh = -1;
  function onScroll() {
    if (app.dir !== 'C' || app.playing) return;
    const els = document.querySelectorAll<HTMLElement>('[data-chapter]');
    const target = window.innerHeight * 0.4;
    let best: HTMLElement | null = null;
    let bd = 1e9;
    els.forEach((el) => {
      const r = el.getBoundingClientRect();
      if (r.top < target + 60 && r.bottom > target - 60) {
        const d = Math.abs(r.top - target);
        if (d < bd) {
          bd = d;
          best = el;
        }
      }
    });
    if (best) {
      const i = +(best as HTMLElement).dataset.chapter!;
      if (i >= 0 && i !== app.idx && i !== lastCh) {
        lastCh = i;
        app.idx = i;
      }
    }
  }

  function pickDir(d: Dir) {
    stop();
    app.dir = d;
  }
  function toIntro() {
    stop();
    app.view = 'intro';
    scrollTop();
  }
</script>

<svelte:window onscroll={onScroll} />

{#snippet bars(h: number, small = false)}
  <div style="position:relative;height:{h}px">
    <svg viewBox="0 0 1000 200" preserveAspectRatio="none" style="width:100%;height:100%;display:block;overflow:visible" aria-hidden="true">
      <path d={ch.iF} style="fill:var(--color-neutral-500);opacity:0.3"></path>
      <path d={ch.pF} style="fill:var(--color-accent-600);opacity:0.3"></path>
      <path d={ch.iP} style="fill:var(--color-neutral-500)"></path>
      <path d={ch.pP} style="fill:var(--color-accent-600)"></path>
      <line x1="0" y1="200" x2="1000" y2="200" style="stroke:var(--color-text)" vector-effect="non-scaling-stroke"></line>
    </svg>
    {#if ch.clipped}<div style="position:absolute;right:0;top:-4px;font-size:{small ? 11 : 12}px;padding:{small ? '1px 6px' : '2px 8px'};border:1px solid var(--color-divider);background:var(--color-bg)">{ch.clipLabel}</div>{/if}
  </div>
{/snippet}

{#snippet balance(h: number, marks = false)}
  <div style="position:relative;height:{h}px">
    <svg viewBox="0 0 1000 160" preserveAspectRatio="none" style="width:100%;height:100%;display:block;overflow:visible" aria-hidden="true">
      <path d={ch.bal.area} style="fill:var(--color-accent-200);opacity:0.6"></path>
      <path d={ch.bal.pastArea} style="fill:var(--color-accent-300);opacity:0.8"></path>
      <path d={ch.bal.line} style="fill:none;stroke:var(--color-accent-700);stroke-width:2" vector-effect="non-scaling-stroke"></path>
      <path d={ghostLine} style="fill:none;stroke:var(--color-text);stroke-width:1.25;stroke-dasharray:5 4" vector-effect="non-scaling-stroke"></path>
      <line x1="0" y1="160" x2="1000" y2="160" style="stroke:var(--color-text)" vector-effect="non-scaling-stroke"></line>
    </svg>
    {#if marks}
      {#each chapters as c, k (c.i)}
        <div title={c.title} style="position:absolute;left:{X(ev[c.i].t) / 10}%;bottom:-5px;width:9px;height:9px;background:{k === activeCh ? 'var(--color-accent-800)' : 'var(--color-bg)'};border:1px solid var(--color-accent-800);transform:translateX(-50%) rotate(45deg)"></div>
      {/each}
    {/if}
    <div style="position:absolute;left:{playPct}%;top:{dotTop}%;width:12px;height:12px;box-sizing:border-box;background:var(--color-bg);border:2.5px solid var(--color-accent-800);transform:translate(-50%,-50%);pointer-events:none"></div>
  </div>
{/snippet}

{#snippet ticks()}
  <div style="position:relative;height:16px" aria-hidden="true">
    {#each yearTicks as y (y.label)}<span style="position:absolute;left:{y.pct}%;transform:translateX(-50%);font-size:11px" class="muted">{y.label}</span>{/each}
  </div>
{/snippet}

{#snippet legend()}
  <span style="display:flex;gap:14px;align-items:center"><span style="display:flex;gap:6px;align-items:center"><span style="width:10px;height:10px;background:var(--color-neutral-500)"></span>Interest</span><span style="display:flex;gap:6px;align-items:center"><span style="width:10px;height:10px;background:var(--color-accent-600)"></span>Principal</span><span>scale {f0(maxY)}</span></span>
{/snippet}

{#snippet speed()}
  <Seg label="Playback speed" opts={[[1, '1×'], [3, '3×'], [8, '8×']]} value={app.speed} onpick={(v) => (app.speed = v)} />
{/snippet}

{#snippet slider(label: string, value: string, min: number, max: number, stepv: number, cur: number, key: string)}
  <label style="display:flex;flex-direction:column;gap:6px">
    <span style="display:flex;justify-content:space-between;font-size:12px" class="muted"><span>{label}</span><span style="font-size:15px;font-weight:500;color:var(--color-text)">{value}</span></span>
    <input type="range" {min} {max} step={stepv} value={cur} oninput={(x) => setTerm(key, num(x))} />
  </label>
{/snippet}

<main style="max-width:1440px;margin:0 auto;padding:24px 40px 112px">
  <div style="display:flex;gap:20px;align-items:center;flex-wrap:wrap">
    <nav aria-label="Breadcrumb" style="display:flex;gap:8px;align-items:center;font-size:14px" class="muted">
      <button class="plain link" onclick={goHome}>All products</button><span>/</span><button class="plain link" onclick={toIntro}>{p.name}</button><span>/</span><span style="color:var(--color-text)">Lifecycle</span>
    </nav>
    <div style="margin-left:auto;display:flex;gap:18px;align-items:center;font-size:13px" class="muted">
      <span style="display:flex;gap:8px;align-items:center">Tell it as<Seg label="Tell it as" opts={[[true, p.who ?? 'Character'], [false, 'You']]} value={app.narr} onpick={(v) => (app.narr = v)} /></span>
      <span style="display:flex;gap:8px;align-items:center">View<Seg label="View" opts={[['A', 'A · Timeline'], ['B', 'B · Chart'], ['C', 'C · Story']]} value={app.dir} onpick={pickDir} /></span>
    </div>
  </div>

  <section style="display:grid;grid-template-columns:minmax(0,5fr) minmax(0,7fr);gap:48px;margin-top:26px;align-items:start">
    <div>
      <div style="display:flex;gap:10px;align-items:center"><span class="tag tag-accent">{type} · {TYPES[type]}</span>{#if changed}<span class="tag tag-outline">Terms changed</span>{/if}</div>
      <h1 style="font-size:52px;line-height:1;margin:12px 0 12px">{p.name}</h1>
      <p style="font-size:18px;line-height:1.5;margin:0;text-wrap:pretty">{story}</p>
      <p style="font-size:15px;line-height:1.5;margin:8px 0 0;text-wrap:pretty" class="muted">{TYPE_NOTE[type]}</p>
    </div>
    <div class="blueprint" style="padding:18px 22px">
      <Corners />
      <div style="display:flex;justify-content:space-between;align-items:center;gap:12px">
        <h2 style="font-size:20px;margin:0">Change the terms</h2>
        <div style="display:flex;gap:8px">
          <button onclick={() => setTerm('rate', Math.min(12, Math.round((base.rate + 2) * 100) / 100))} class="btn btn-secondary">What if rates rise 2%?</button>
          {#if changed}<button onclick={reset} class="btn btn-ghost">Reset</button>{/if}
        </div>
      </div>
      <div style="display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:16px 24px;margin-top:14px">
        {@render slider('Amount borrowed', P, pRange.min, pRange.max, pRange.step, t.principal, 'principal')}
        {@render slider(t.variable ? 'Starting rate' : 'Interest rate', R, 0.5, 12, 0.05, t.rate, 'rate')}
        {@render slider('Term', `${t.years} years`, 1, 40, 1, t.years, 'years')}
        <div style="display:flex;flex-direction:column;gap:6px"><span style="font-size:12px" class="muted">Repayments</span><Seg fill label="Repayments" opts={[['M', 'Monthly'], ['F', 'Fortnightly'], ['Q', 'Quarterly']] as [Freq, string][]} value={t.freq} onpick={(v) => setTerm('freq', v)} /></div>
        <div style="display:flex;flex-direction:column;gap:6px"><span style="font-size:12px" class="muted">Rate type</span><Seg fill label="Rate type" opts={[[false, 'Fixed'], [true, 'Variable']]} value={t.variable} onpick={(v) => setTerm('variable', v)} /></div>
        <div style="display:flex;flex-direction:column;gap:6px"><span style="font-size:12px" class="muted">Structure</span><Seg fill label="Structure" opts={LOAN_TYPES.map((k) => [k, k] as [LoanType, string])} titles={LOAN_TYPES.map((k) => `${PLAIN[k]} · ${TYPES[k]}`)} value={type} onpick={(k) => change(app.terms, k)} /></div>
      </div>
      <div style="font-size:12px;margin-top:10px" class="muted">{PLAIN[type]}. {type !== 'PAM' && p.type !== 'PAM' ? 'Try PAM to see this as a bullet loan.' : ''}{ghost ? ' Dashed line: original terms.' : ''}</div>
    </div>
  </section>

  <Stats {stats} />

  {#if app.dir === 'A'}
    {@const { yr, maxA, cy } = years}
    {@const c = yr[cy]}
    <section style="margin-top:28px" aria-label="Timeline">
      <div style="display:flex;align-items:center;gap:10px">
        <PlayBar atEnd={idx >= ev.length - 1} date={fd(e.date)} sub={curPos} />
        <div style="margin-left:24px"><Jumps {jumps} {idx} /></div>
        <div style="margin-left:auto">{@render speed()}</div>
      </div>
      <div style="display:flex;justify-content:space-between;margin-top:26px;font-size:13px" class="muted"><span>The whole life of the contract, one column per year. Bars: interest and principal paid that year. Line: balance at year end. Click a year.</span><span>bar scale {f0(maxA)} a year</span></div>
      <div style="display:grid;grid-template-columns:repeat({yr.length},minmax(0,1fr));border-top:1px solid var(--color-divider);border-bottom:1px solid var(--color-text);margin-top:10px">
        {#each yr as y, k (k)}
          {@const tot = y.i + y.p}
          {@const sc = tot > maxA ? maxA / tot : 1}
          <button class="plain tint" onclick={() => selectYear(k)} aria-label="{START_YEAR + k}: interest {f0(y.i)}, principal {f0(y.p)}, balance {f0(y.end)}" aria-current={k === cy ? 'date' : undefined} title="{START_YEAR + k}: interest {f0(y.i)}, principal {f0(y.p)}, balance {f0(y.end)}"
            style="position:relative;height:200px;display:flex;flex-direction:column;justify-content:flex-end;align-items:center;border-left:1px solid var(--color-divider);background:{k === cy ? 'var(--color-accent-100)' : 'transparent'};opacity:{k <= cy ? 1 : 0.45}">
            <div style="position:absolute;left:0;right:0;bottom:{(y.end / maxBal) * 85}%;border-top:2px solid var(--color-accent-800)"></div>
            <div style="width:58%;display:flex;flex-direction:column;justify-content:flex-end;height:170px">
              <div style="height:{(y.p / maxA) * 100 * sc}%;background:var(--color-accent-600)"></div>
              <div style="height:{(y.i / maxA) * 100 * sc}%;background:var(--color-neutral-500)"></div>
            </div>
            {#if tot > maxA}<span style="position:absolute;top:4px;font-size:11px;color:var(--color-accent-800)">↑</span>{/if}
          </button>
        {/each}
      </div>
      <div style="display:grid;grid-template-columns:repeat({yr.length},minmax(0,1fr))" aria-hidden="true">
        {#each yr as _, k (k)}<span style="font-size:11px;text-align:center;padding-top:5px" class="muted">{yr.length <= 15 || k % 5 === 0 || k === cy ? START_YEAR + k : ''}</span>{/each}
      </div>

      <div style="display:flex;align-items:baseline;gap:16px;margin-top:30px">
        <h2 style="font-size:30px;margin:0">{START_YEAR + cy}</h2>
        <span style="font-size:14px" class="muted">Year {cy + 1} of {yr.length} · interest {f0(c.i)} · principal {f0(c.p)} · balance at year end {f0(c.end)}</span>
        <div style="margin-left:auto;display:flex;gap:6px"><button onclick={() => cy > 0 && go(yr[cy - 1].evs[0])} disabled={cy === 0} class="btn btn-secondary">← Previous year</button><button onclick={() => cy < yr.length - 1 && go(yr[cy + 1].evs[0])} disabled={cy >= yr.length - 1} class="btn btn-secondary">Next year →</button></div>
      </div>
      <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(104px,1fr));gap:10px;margin-top:14px">
        {#each c.evs as k (k)}
          {@const x = ev[k]}
          <button class="plain hover-accent" onclick={() => go(k)} aria-current={k === idx ? 'step' : undefined}
            style="padding:10px 10px 12px;border:1px solid {k === idx ? 'var(--color-accent)' : 'var(--color-divider)'};background:{k === idx ? 'var(--color-accent-100)' : 'transparent'};display:flex;flex-direction:column;gap:6px">
            <span style="display:flex;justify-content:space-between;font-size:11px" class="muted"><span>{fds(x.date)}</span><span>{x.codes.join('+')}</span></span>
            <span style="font-family:var(--font-heading);font-weight:600;font-size:19px;line-height:1">{x.kind === 'IED' ? '+' + f0(x.cash) : x.kind === 'RR' ? pc(x.rateAfter) : x.kind === 'PRF' ? f0(x.payAfter) : f0(x.cash)}</span>
            <span style="display:flex;height:6px;background:var(--color-neutral-200)"><span style="width:{x.kind === 'PAY' ? (x.interest / x.cash) * 100 : 0}%;background:var(--color-neutral-500)"></span><span style="width:{x.kind === 'PAY' ? (x.principal / x.cash) * 100 : x.kind === 'IED' ? 100 : 0}%;background:var(--color-accent-600)"></span></span>
          </button>
        {/each}
      </div>

      {@render wideIns(ins)}
    </section>
  {:else if app.dir === 'B'}
    <section style="display:grid;grid-template-columns:minmax(0,1fr) 420px;gap:32px;margin-top:28px;align-items:start" aria-label="Charts">
      <div style="display:flex;flex-direction:column;gap:24px;min-width:0">
        <div class="blueprint" style="padding:20px 24px 18px">
          <Corners />
          <div style="display:flex;align-items:center;gap:10px">
            <PlayBar atEnd={idx >= ev.length - 1} date={fd(e.date)} sub={curPos} />
            <div style="margin-left:auto">{@render speed()}</div>
          </div>
          <div style="margin-top:14px"><Jumps {jumps} {idx} /></div>
          <Scrub events={ev} span={maxYears} style="margin-top:22px">
            <div style="display:flex;justify-content:space-between;font-size:13px;margin-bottom:8px" class="muted"><span>Cashflow at each payment</span>{@render legend()}</div>
            {@render bars(200)}
            <div style="position:relative;height:34px;margin-top:6px">
              <svg viewBox="0 0 1000 34" preserveAspectRatio="none" style="position:absolute;inset:0;width:100%;height:100%;display:block" aria-hidden="true">
                <line x1="0" y1="17" x2="1000" y2="17" style="stroke:var(--color-neutral-400)" vector-effect="non-scaling-stroke"></line>
                <path d={ch.ticks} style="stroke:var(--color-neutral-600)" vector-effect="non-scaling-stroke"></path>
              </svg>
              <div title="Initial exchange (IED)" style="position:absolute;left:0;top:50%;width:10px;height:10px;background:var(--color-text);transform:translate(-50%,-50%) rotate(45deg)"></div>
              {#each rrMarks as m, k (k)}<div title="Rate reset (RR)" style="position:absolute;left:{m}%;top:50%;width:10px;height:10px;box-sizing:border-box;border-radius:50%;border:1.5px solid var(--color-text);background:var(--color-bg);transform:translate(-50%,-50%)"></div>{/each}
              <div title="Maturity (MD)" style="position:absolute;left:{X(t.years) / 10}%;top:50%;width:11px;height:11px;background:var(--color-text);transform:translate(-50%,-50%)"></div>
            </div>
            {@render ticks()}
            <div style="display:flex;justify-content:space-between;font-size:13px;margin:18px 0 8px" class="muted"><span>Outstanding principal</span><span>{balLegend}</span></div>
            {@render balance(150)}
            <div style="position:absolute;top:26px;bottom:0;left:{playPct}%;border-left:1px solid var(--color-text);pointer-events:none"></div>
          </Scrub>
          <p style="margin:12px 0 0;font-size:12px" class="muted">Drag across the charts to scrub. ← → step between events; Space plays and pauses.</p>
        </div>
        <div>
          <div style="display:flex;justify-content:space-between;align-items:baseline"><h2 style="font-size:24px;margin:0">Event schedule</h2><span style="font-size:13px" class="muted">{ev.length} events · showing {rowStart + 1}–{Math.min(ev.length, rowStart + 7)}</span></div>
          <table class="table" style="margin-top:6px">
            <thead><tr><th scope="col">Date</th><th scope="col">Events</th><th scope="col" style="text-align:right">Interest</th><th scope="col" style="text-align:right">Principal</th><th scope="col" style="text-align:right">Cashflow</th><th scope="col" style="text-align:right">Balance after</th></tr></thead>
            <tbody>
              {#each ev.slice(rowStart, rowStart + 7) as x, k (rowStart + k)}
                {@const i = rowStart + k}
                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
                <tr onclick={() => go(i)} style="cursor:pointer;background:{i === idx ? 'var(--color-accent-100)' : 'transparent'}" aria-current={i === idx ? 'step' : undefined}>
                  <td><button class="plain" onclick={(ev) => { ev.stopPropagation(); go(i); }}>{fd(x.date)}</button></td><td>{x.codes.join('+')}</td>
                  <td style="text-align:right">{x.interest ? f2(x.interest) : '—'}</td><td style="text-align:right">{x.principal ? f2(x.principal) : '—'}</td>
                  <td style="text-align:right">{x.kind === 'IED' ? '+' + f2(x.cash) : x.cash ? '−' + f2(x.cash) : '0.00'}</td><td style="text-align:right">{f2(x.balAfter)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </div>
      <AsideInspector {ins} />
    </section>
  {:else}
    <section style="display:grid;grid-template-columns:minmax(0,6fr) minmax(0,5fr);gap:56px;margin-top:20px;align-items:start" aria-label="Story">
      <div>
        {#each chapters as c, k (c.i)}
          <article data-chapter={c.i} style="padding:44px 0 36px;border-top:1px solid var(--color-divider);min-height:440px;box-sizing:border-box">
            <div style="display:flex;gap:10px;align-items:center;font-size:12px;letter-spacing:0.1em;text-transform:uppercase;color:var(--color-accent-700)"><span style="width:9px;height:9px;background:{k === activeCh ? 'var(--color-accent)' : 'transparent'};border:1px solid var(--color-accent-700)"></span>Chapter {k + 1} · {c.ins.date}</div>
            <h2 style="font-size:44px;line-height:1;margin:12px 0 14px">{c.title}</h2>
            <p style="font-size:19px;line-height:1.55;margin:0;max-width:600px;text-wrap:pretty">{c.ins.lead}</p>
            <p style="font-size:15px;line-height:1.55;margin:12px 0 0;max-width:600px;text-wrap:pretty" class="muted">{c.ins.cause}</p>
            <div class="blueprint" style="margin-top:24px;max-width:460px;padding:16px 20px 14px">
              <Corners />
              <div style="display:flex;justify-content:space-between;font-size:11px;letter-spacing:0.1em;text-transform:uppercase" class="muted"><span>Ledger entry</span><span>{c.ins.codesLabel}</span></div>
              {#if c.ins.hasCash}
                {#each c.ins.cashRows as r (r.label)}<div style="display:flex;gap:8px;align-items:baseline;padding-top:9px;font-size:15px"><span style="width:9px;height:9px;background:{r.sw};flex:none"></span><span>{r.label}</span><span style="flex:1;border-bottom:1px dotted var(--color-neutral-500);transform:translateY(-4px)"></span><span>{r.value}</span></div>{/each}
                <div style="display:flex;justify-content:space-between;margin-top:10px;padding-top:8px;border-top:1px solid var(--color-text);font-family:var(--font-heading);font-weight:600;font-size:19px"><span>{c.ins.totalLabel}</span><span>{c.ins.total}</span></div>
              {:else}
                <div style="padding-top:10px;font-size:14px">No money moves. Only the contract's state changes.</div>
              {/if}
              <div style="margin-top:12px;display:flex;flex-direction:column;gap:4px">
                {#each c.ins.state as v (v.label)}<div style="display:flex;justify-content:space-between;gap:12px;font-size:13px;color:var(--color-neutral-800)"><span>{v.label}</span><span>{v.before} → <span style="font-weight:{v.fw ?? 400};color:var(--color-text)">{v.after}</span></span></div>{/each}
              </div>
            </div>
            <div style="display:flex;gap:8px;margin-top:16px">
              <button onclick={() => go(c.i)} class="btn btn-secondary">Show on the chart</button>
              <button onclick={() => (app.techOpen = !app.techOpen)} aria-expanded={app.techOpen} class="btn btn-ghost">{app.techOpen ? 'Hide ACTUS mechanics' : 'Show ACTUS mechanics'}</button>
            </div>
            {#if app.techOpen}<div style="margin-top:12px;max-width:600px"><Mechanics mech={c.ins.mech} /></div>{/if}
          </article>
        {/each}
        <article style="padding:44px 0;border-top:1px solid var(--color-divider)">
          <div style="font-size:12px;letter-spacing:0.1em;text-transform:uppercase;color:var(--color-accent-700)">Epilogue</div>
          <h2 style="font-size:44px;line-height:1;margin:12px 0 14px">What it cost</h2>
          <p style="font-size:19px;line-height:1.55;margin:0;max-width:600px;text-wrap:pretty">{epilogue}</p>
          <p style="font-size:15px;margin:22px 0 10px" class="muted">Same amount, same rate, a different structure:</p>
          <div style="display:flex;gap:8px;flex-wrap:wrap">
            {#each alts as o (o.k)}<button onclick={() => { change(app.terms, o.k); scrollTop(); }} class="btn btn-secondary" style="font-size:15px">{o.label} ({o.k})</button>{/each}
          </div>
          <p style="font-size:15px;line-height:1.55;margin:22px 0 0;max-width:600px;text-wrap:pretty" class="muted">All three use the same ACTUS events (IED, IP, PR, MD) and state variables. Only the principal redemption rule differs.</p>
        </article>
      </div>
      <aside class="blueprint" style="position:sticky;top:16px;padding:18px 22px 16px;margin-top:44px" aria-label="Charts">
        <Corners />
        <PlayBar small atEnd={idx >= ev.length - 1} date={fd(e.date)} sub={ins.title} />
        <Scrub events={ev} span={maxYears} style="margin-top:18px">
          <div style="display:flex;justify-content:space-between;font-size:12px;margin-bottom:6px" class="muted"><span>Outstanding principal</span><span>{balLegend}</span></div>
          {@render balance(170, true)}
          <div style="display:flex;justify-content:space-between;font-size:12px;margin:16px 0 6px" class="muted"><span>Each payment: interest and principal</span><span>scale {f0(maxY)}</span></div>
          {@render bars(120, true)}
          <div style="margin-top:4px">{@render ticks()}</div>
          <div style="position:absolute;top:22px;bottom:16px;left:{playPct}%;border-left:1px solid var(--color-text);pointer-events:none"></div>
        </Scrub>
        <p style="margin:10px 0 0;font-size:12px" class="muted">Scroll the story or drag the charts. Diamonds mark each chapter.</p>
      </aside>
    </section>
  {/if}
</main>

{#snippet wideIns(ins: Ins)}
  <div class="blueprint" style="margin-top:30px" aria-label="Selected event" role="region">
    <Corners />
    <div style="display:grid;grid-template-columns:minmax(0,1.25fr) minmax(0,1fr) minmax(0,1.15fr)">
      <div style="padding:22px 24px;border-right:1px solid var(--color-divider)">
        <div style="display:flex;gap:10px;align-items:center"><span class="tag tag-accent">{ins.codesLabel}</span><span style="font-size:13px" class="muted">{ins.date}</span></div>
        <h3 style="font-size:30px;margin:12px 0 8px">{ins.title}</h3>
        <p style="font-size:16px;line-height:1.55;margin:0;text-wrap:pretty">{ins.lead}</p>
        {#if ins.noCash}<div style="margin-top:12px;display:inline-flex;font-size:13px;padding:5px 10px;border:1px dashed var(--color-text)">State change only · no money moves</div>{/if}
        <h4 style="font-size:15px;margin:18px 0 4px;color:var(--color-accent-700)">Why did this happen?</h4>
        <p style="font-size:14px;line-height:1.55;margin:0;color:var(--color-neutral-800);text-wrap:pretty">{ins.cause}</p>
      </div>
      <div style="padding:22px 24px;border-right:1px solid var(--color-divider)">
        <h6 style="margin:0 0 12px" class="muted">{ins.cashTitle}</h6>
        {#if ins.hasCash}
          <div style="display:flex;height:14px;background:var(--color-neutral-200)"><div style="width:{ins.iPct}%;background:var(--color-neutral-500);transition:width .2s"></div><div style="width:{ins.pPct}%;background:var(--color-accent-600);transition:width .2s"></div><div style="width:{ins.oPct}%;background:var(--color-text)"></div></div>
          {#each ins.cashRows as r (r.label)}<div style="display:flex;justify-content:space-between;padding:9px 0;border-bottom:1px solid var(--color-divider);font-size:15px"><span style="display:flex;gap:8px;align-items:center"><span style="width:10px;height:10px;background:{r.sw}"></span>{r.label}</span><span>{r.value}</span></div>{/each}
          <div style="display:flex;justify-content:space-between;padding-top:10px;font-family:var(--font-heading);font-weight:600;font-size:20px"><span>{ins.totalLabel}</span><span>{ins.total}</span></div>
        {:else}
          <p style="font-size:14px;margin:0" class="muted">Nothing is paid or received at this event.</p>
        {/if}
      </div>
      <div style="padding:22px 24px">
        <h6 style="margin:0 0 8px" class="muted">Contract state</h6>
        {#each ins.state as v (v.label)}
          <div style="display:grid;grid-template-columns:minmax(0,1.2fr) auto 14px auto;gap:8px;align-items:baseline;padding:8px 0;border-bottom:1px solid var(--color-divider);font-size:14px"><span>{v.label}</span><span style="text-align:right" class="muted">{v.before}</span><span style="color:var(--color-neutral-600)" aria-label="to">→</span><span style="text-align:right;font-weight:{v.fw ?? 400}">{v.after}</span></div>
        {/each}
        {#if ins.showBal}
          <div style="margin-top:14px;display:grid;grid-template-columns:44px minmax(0,1fr);gap:6px 10px;align-items:center;font-size:12px" class="muted" aria-hidden="true">
            <span>Before</span><div style="height:12px;background:var(--color-neutral-200)"><div style="height:100%;width:{ins.bPct}%;background:var(--color-accent-400)"></div></div>
            <span>After</span><div style="height:12px;background:var(--color-neutral-200);display:flex"><div style="height:100%;width:{ins.aPct}%;background:var(--color-accent-600);transition:width .2s"></div><div style="height:100%;width:{ins.dPct}%;background:repeating-linear-gradient(135deg,var(--color-accent-600) 0 2px,transparent 2px 5px)"></div></div>
          </div>
          <div style="font-size:12px;margin-top:6px" class="muted">{ins.balNote}</div>
        {/if}
      </div>
    </div>
    <button class="plain tint" aria-expanded={app.techOpen} aria-controls="wide-mech" onclick={() => (app.techOpen = !app.techOpen)} style="width:100%;display:flex;justify-content:space-between;padding:12px 24px;border-top:1px solid var(--color-divider);font-family:var(--font-heading);font-weight:600;font-size:16px"><span>ACTUS mechanics</span><span style="font-family:var(--font-body);font-weight:400;font-size:13px" class="muted">{app.techOpen ? 'Hide' : 'Events · state transitions · payoffs'}</span></button>
    {#if app.techOpen}<Mechanics id="wide-mech" layout="grid" mech={ins.mech} meta={ins.meta} />{/if}
  </div>
{/snippet}
