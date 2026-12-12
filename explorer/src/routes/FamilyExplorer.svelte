<script lang="ts">
  // The explorer for every product except the three plain loans (ANN, LAM,
  // PAM), which have their own screen. Each family adapter evaluates its
  // contract with the engine and narrates the events; this screen draws them.
  import AsideInspector from '../components/AsideInspector.svelte';
  import Corners from '../components/Corners.svelte';
  import Jumps from '../components/Jumps.svelte';
  import PlayBar from '../components/PlayBar.svelte';
  import Scrub from '../components/Scrub.svelte';
  import Seg from '../components/Seg.svelte';
  import Stats from '../components/Stats.svelte';
  import { TI } from '../lib/catalog';
  import { addM, fd, MON, sf0, sf2, START_YEAR } from '../lib/format';
  import { ENGINE_LABEL, SW, type FamEvent, type InsView } from '../lib/families/types';
  import { app, famFor, go, goHome, goMap, isChanged, product, reset, setTerm } from '../lib/app.svelte';

  const N7 = 'var(--color-neutral-700)';

  let p = $derived(product());
  let t = $derived(app.terms);
  let g = $derived(famFor(p, app.terms, app.narr));
  let baseG = $derived(famFor(p, p.terms!, app.narr));
  let changed = $derived(isChanged());
  let ev = $derived(g.ev);
  let idx = $derived(Math.min(app.idx, ev.length - 1));
  let e = $derived(ev[idx]);
  let maxT = $derived(g.maxT);
  const X = (tt: number) => Math.min(1000, (tt / maxT) * 1000);
  let playPct = $derived(X(e.t) / 10);

  const netOf = (x: FamEvent) => x.comps.reduce((a, c) => a + c.v, 0);
  const mag = (x: FamEvent) => {
    let a = 0;
    let b = 0;
    for (const c of x.comps) {
      if (c.v > 0) a += c.v;
      else b -= c.v;
    }
    return Math.max(a, b);
  };

  // ---- cashflow bars, up for received and down for paid ----
  let bars = $derived.by(() => {
    const mags = ev.map(mag).filter((m) => m > 0).sort((a, b) => a - b);
    const med = mags[Math.floor(mags.length / 2)] || 1;
    const capV = (Math.max(0, ...mags.filter((m) => m <= med * 4)) || 1) * 1.1;
    const M = 100;
    const bw = Math.max(1, Math.min(18, (1000 / Math.max(ev.length, 1)) * 0.5));
    const B = { pP: '', pF: '', iP: '', iF: '', kP: '', kF: '' };
    const clips: string[] = [];
    for (const x of ev) {
      const m = mag(x);
      if (!m) continue;
      const cx = X(x.t);
      const x0 = Math.max(0, Math.min(1000 - bw, cx - bw / 2));
      const sc = m > capV ? capV / m : 1;
      let up = 0;
      let dn = 0;
      if (m > capV) clips.push(`${x.codes.join('+')} ${sf0(netOf(x))}`);
      for (const c of x.comps) {
        const h = (Math.abs(c.v) / capV) * (M - 6) * sc;
        if (h <= 0) continue;
        let y: number;
        if (c.v > 0) {
          y = M - up - h;
          up += h;
        } else {
          y = M + dn;
          dn += h;
        }
        B[(c.tone + (x.t <= e.t + 1e-9 ? 'P' : 'F')) as keyof typeof B] += `M${x0.toFixed(2)} ${y.toFixed(2)}h${bw.toFixed(2)}v${h.toFixed(2)}h-${bw.toFixed(2)}Z`;
      }
    }
    return { ...B, clipped: clips.length > 0, clipLabel: 'Off scale: ' + clips.slice(0, 3).join(' · ') };
  });
  let ticks = $derived(ev.filter((x) => mag(x) > 0).map((x) => `M${X(x.t).toFixed(2)} 11v12`).join(''));
  let stMarks = $derived(ev.filter((x) => !mag(x)).map((x) => ({ pct: X(x.t) / 10, title: `${x.codes.join(' + ')} · ${x.title}` })));

  // ---- the value line (balance, share value, mark-to-market…) ----
  let line = $derived.by(() => {
    if (!g.line) return null;
    const L = g.line;
    const pts = ev.filter((x) => x.lineVal != null);
    if (!pts.length) return null;
    const vals = pts.map((x) => x.lineVal!);
    if (L.ref != null) vals.push(L.ref);
    let lo = Math.min(0, ...vals);
    let hi = Math.max(...vals);
    if (hi <= lo) hi = lo + 1;
    const pad = (hi - lo) * 0.08;
    hi += pad;
    if (lo < 0) lo -= pad;
    const Hl = 160;
    const Y = (v: number) => Hl - ((v - lo) / (hi - lo)) * Hl;
    const pth = (l: FamEvent[]) => l.map((x, i) => `${i ? 'L' : 'M'}${X(x.t).toFixed(2)} ${Y(x.lineVal!).toFixed(2)}`).join('');
    const past = pts.filter((x) => x.t <= e.t + 1e-9);
    const cur = past.length ? past[past.length - 1].lineVal! : pts[0].lineVal!;
    const z = Y(0).toFixed(2);
    const area = (l: FamEvent[]) => (l.length > 1 ? `${pth(l)}L${X(l[l.length - 1].t).toFixed(2)} ${z}L${X(l[0].t).toFixed(2)} ${z}Z` : '');
    return {
      label: L.label,
      path: pth(pts),
      area: area(pts),
      pastArea: area(past),
      ref: L.ref != null ? `M0 ${Y(L.ref).toFixed(2)}H1000` : '',
      zero: lo < 0 ? `M0 ${z}H1000` : '',
      legend: `Now ${L.fmt(cur)}` + (L.refLabel ? ` · dashed: ${L.refLabel}` : ''),
      dotTop: (Y(cur) / Hl) * 100,
    };
  });

  // ---- payoff diagram, from engine samples ----
  let pay = $derived.by(() => {
    if (!g.payoff) return null;
    const P = g.payoff;
    let ylo = Math.min(0, ...P.ys);
    let yhi = Math.max(0, ...P.ys);
    const pd = (yhi - ylo) * 0.1 || 1;
    ylo -= pd;
    yhi += pd;
    const Hp = 200;
    const Xp = (x: number) => ((x - P.lo) / (P.hi - P.lo)) * 1000;
    const Yp = (y: number) => Hp - ((y - ylo) / (yhi - ylo)) * Hp;
    const atY = P.f(P.at);
    return {
      P,
      path: P.xs.map((x, i) => `${i ? 'L' : 'M'}${Xp(x).toFixed(2)} ${Yp(P.ys[i]).toFixed(2)}`).join(''),
      zero: `M0 ${Yp(0).toFixed(2)}H1000`,
      beLine: `M${Xp(P.be).toFixed(2)} 0V${Hp}`,
      atPct: Xp(P.at) / 10,
      atTop: (Yp(atY) / Hp) * 100,
      bePct: Math.max(0, Math.min(82, Xp(P.be) / 10)),
      beLabel: `Break-even ${P.xfmt(P.be)}`,
      atLabel: `At ${P.xfmt(P.at)}: ${P.yfmt(atY)}`,
      yHi: P.yfmt(yhi),
      yLo: P.yfmt(ylo),
      xTicks: [0, 0.25, 0.5, 0.75, 1].map((fr) => ({ pct: fr * 100, label: P.xfmt(P.lo + (P.hi - P.lo) * fr) })),
    };
  });

  let yearTicks = $derived.by(() => {
    const yt: { pct: number; label: string }[] = [];
    if (maxT >= 2) {
      const st = maxT <= 10 ? 1 : maxT <= 20 ? 2 : 5;
      for (let y = 0; y < maxT; y += st) yt.push({ pct: (y / maxT) * 100, label: String(START_YEAR + y) });
    } else {
      const mo = Math.max(1, Math.round(maxT * 12));
      const st = mo <= 6 ? 1 : mo <= 12 ? 2 : 3;
      for (let m = 0; m <= mo; m += st) {
        const d = addM(m);
        if (m / 12 / maxT <= 0.95) yt.push({ pct: (m / 12 / maxT) * 100, label: `${MON[d.getUTCMonth()]} ${d.getUTCFullYear()}` });
      }
    }
    return yt;
  });

  let jumps = $derived.by(() => {
    const j = [{ label: 'Start', i: 0 }];
    ev.forEach((x, i) => {
      if (x.jump && i > 0) j.push({ label: x.jump, i });
    });
    if (ev.length > 1 && !ev[ev.length - 1].jump) j.push({ label: 'End', i: ev.length - 1 });
    return j;
  });

  let stats = $derived(
    g.stats.map((st, k) => {
      const b = baseG.stats[k];
      let delta = '';
      if (changed && b) {
        const x = st.raw - b.raw;
        const fm = st.fmtD ?? st.fmt;
        delta = Math.abs(x) < 1e-6 ? 'No change' : `${x > 0 ? '▲ +' : '▼ −'}${fm(Math.abs(x))} vs original`;
      }
      return { label: st.label, value: st.fmt(st.raw), delta, dColor: N7 };
    }),
  );

  let rowStart = $derived(Math.max(0, Math.min(idx - 3, ev.length - 7)));

  let ins = $derived.by((): InsView => {
    const hasCash = mag(e) > 0;
    return {
      codesLabel: e.codes.join(' + '),
      date: fd(e.date),
      title: e.title,
      lead: e.lead,
      cause: e.cause,
      hasCash,
      noCash: !hasCash,
      cashTitle: 'Cashflow',
      cashRows: e.comps.filter((c) => c.v).map((c) => ({ label: c.label, value: sf2(c.v), sw: SW[c.tone] })),
      totalLabel: 'Net cashflow',
      total: sf2(netOf(e)),
      state: e.state,
      mech: e.mech,
      meta: [
        { k: 'Contract type', v: `${p.type} · ${TI[p.type].name}` },
        { k: 'Family', v: g.path.join(' › ') },
        { k: 'Shown from', v: g.role },
        { k: 'Engine', v: ENGINE_LABEL },
      ],
    };
  });

  const num = (x: Event) => +(x.currentTarget as HTMLInputElement).value;
</script>

<main style="max-width:1440px;margin:0 auto;padding:24px 40px 112px">
  <div style="display:flex;gap:20px;align-items:center">
    <nav aria-label="Breadcrumb" style="display:flex;gap:8px;align-items:center;font-size:14px" class="muted">
      <button class="plain link" onclick={goHome}>All products</button><span>/</span>
      <button class="plain link" onclick={() => goMap(p.type)}>{g.path.join(' › ')}</button><span>/</span><span style="color:var(--color-text)">{p.name}</span>
    </nav>
    <div style="margin-left:auto;display:flex;gap:8px;align-items:center;font-size:13px" class="muted">Tell it as<Seg label="Tell it as" opts={[[true, p.who ?? 'Character'], [false, 'You']]} value={app.narr} onpick={(v) => (app.narr = v)} /></div>
  </div>

  <section style="display:grid;grid-template-columns:minmax(0,5fr) minmax(0,7fr);gap:48px;margin-top:26px;align-items:start">
    <div>
      <div style="display:flex;gap:10px;align-items:center"><span class="tag tag-accent">{p.type} · {TI[p.type].name}</span>{#if changed}<span class="tag tag-outline">Terms changed</span>{/if}</div>
      <h1 style="font-size:52px;line-height:1;margin:12px 0 12px">{p.name}</h1>
      <p style="font-size:18px;line-height:1.5;margin:0;text-wrap:pretty">{g.story}</p>
      <p style="font-size:15px;line-height:1.5;margin:8px 0 0;text-wrap:pretty" class="muted">{g.note}</p>
      <div style="display:flex;gap:4px;margin-top:10px">
        <button onclick={() => goMap(p.type)} class="btn btn-ghost" style="padding-left:0">See where it sits on the ACTUS map →</button>
        <a href="#/advanced/{p.type}" class="btn btn-ghost">Open in Advanced</a>
      </div>
    </div>
    <div class="blueprint" style="padding:18px 22px">
      <Corners />
      <div style="display:flex;justify-content:space-between;align-items:center;gap:12px;min-height:30px">
        <h2 style="font-size:20px;margin:0">Change the terms</h2>
        {#if changed}<button onclick={reset} class="btn btn-ghost">Reset</button>{/if}
      </div>
      <div style="display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:16px 24px;margin-top:14px">
        {#each g.sliders as sl (sl.k)}
          <label style="display:flex;flex-direction:column;gap:6px">
            <span style="display:flex;justify-content:space-between;gap:8px;font-size:12px" class="muted"><span>{sl.label}</span><span style="font-size:15px;font-weight:500;color:var(--color-text);white-space:nowrap">{sl.fmt(t[sl.k] as number)}</span></span>
            <input type="range" min={sl.min} max={sl.max} step={sl.step} value={t[sl.k]} oninput={(x) => setTerm(sl.k, num(x))} />
          </label>
        {/each}
        {#each g.segs ?? [] as sg (sg.k)}
          <div style="display:flex;flex-direction:column;gap:6px"><span style="font-size:12px" class="muted">{sg.label}</span><Seg fill label={sg.label} opts={sg.opts} value={t[sg.k] as string} onpick={(v) => setTerm(sg.k, v)} /></div>
        {/each}
      </div>
    </div>
  </section>

  <Stats {stats} />

  <section style="display:grid;grid-template-columns:minmax(0,1fr) 420px;gap:32px;margin-top:28px;align-items:start">
    <div style="display:flex;flex-direction:column;gap:24px;min-width:0">
      <div class="blueprint" style="padding:20px 24px 18px">
        <Corners />
        <div style="display:flex;align-items:center;gap:10px">
          <PlayBar atEnd={idx >= ev.length - 1} date={fd(e.date)} sub="Event {idx + 1} of {ev.length}" />
          <div style="margin-left:auto"><Seg label="Playback speed" opts={[[1, '1×'], [3, '3×'], [8, '8×']]} value={app.speed} onpick={(v) => (app.speed = v)} /></div>
        </div>
        <div style="margin-top:14px"><Jumps {jumps} {idx} /></div>
        <Scrub events={ev} span={maxT} style="margin-top:22px">
          <div style="display:flex;justify-content:space-between;gap:12px;font-size:13px;margin-bottom:8px" class="muted"><span>Cashflow at each event, from {g.role}</span><span style="display:flex;gap:14px;align-items:center">{#each g.legend as l (l.label)}<span style="display:flex;gap:6px;align-items:center"><span style="width:10px;height:10px;background:{l.sw}"></span>{l.label}</span>{/each}</span></div>
          <div style="position:relative;height:220px">
            <svg viewBox="0 0 1000 200" preserveAspectRatio="none" style="width:100%;height:100%;display:block;overflow:visible" aria-hidden="true">
              <path d={bars.iF} style="fill:var(--color-neutral-500);opacity:0.3"></path>
              <path d={bars.pF} style="fill:var(--color-accent-600);opacity:0.3"></path>
              <path d={bars.kF} style="fill:var(--color-text);opacity:0.25"></path>
              <path d={bars.iP} style="fill:var(--color-neutral-500)"></path>
              <path d={bars.pP} style="fill:var(--color-accent-600)"></path>
              <path d={bars.kP} style="fill:var(--color-text)"></path>
              <line x1="0" y1="100" x2="1000" y2="100" style="stroke:var(--color-text)" vector-effect="non-scaling-stroke"></line>
            </svg>
            <span style="position:absolute;left:0;top:0;font-size:11px" class="muted">Received ↑</span>
            <span style="position:absolute;left:0;bottom:0;font-size:11px" class="muted">Paid ↓</span>
            {#if bars.clipped}<div style="position:absolute;right:0;top:-4px;font-size:12px;padding:2px 8px;border:1px solid var(--color-divider);background:var(--color-bg)">{bars.clipLabel}</div>{/if}
          </div>
          <div style="position:relative;height:34px;margin-top:6px">
            <svg viewBox="0 0 1000 34" preserveAspectRatio="none" style="position:absolute;inset:0;width:100%;height:100%;display:block" aria-hidden="true">
              <line x1="0" y1="17" x2="1000" y2="17" style="stroke:var(--color-neutral-400)" vector-effect="non-scaling-stroke"></line>
              <path d={ticks} style="stroke:var(--color-neutral-600)" vector-effect="non-scaling-stroke"></path>
            </svg>
            {#each stMarks as m, k (k)}<div title={m.title} style="position:absolute;left:{m.pct}%;top:50%;width:10px;height:10px;box-sizing:border-box;border-radius:50%;border:1.5px solid var(--color-text);background:var(--color-bg);transform:translate(-50%,-50%)"></div>{/each}
          </div>
          <div style="position:relative;height:16px" aria-hidden="true">{#each yearTicks as y (y.label)}<span style="position:absolute;left:{y.pct}%;transform:translateX(-50%);font-size:11px;white-space:nowrap" class="muted">{y.label}</span>{/each}</div>
          <div style="display:flex;gap:18px;font-size:12px;margin-top:8px" class="muted"><span style="display:flex;gap:6px;align-items:center"><span style="width:1px;height:12px;background:var(--color-neutral-600)"></span>Event with a cashflow</span><span style="display:flex;gap:6px;align-items:center"><span style="width:9px;height:9px;box-sizing:border-box;border-radius:50%;border:1.5px solid var(--color-text)"></span>State change only</span></div>
          {#if line}
            <div style="display:flex;justify-content:space-between;font-size:13px;margin:18px 0 8px" class="muted"><span>{line.label}</span><span>{line.legend}</span></div>
            <div style="position:relative;height:150px">
              <svg viewBox="0 0 1000 160" preserveAspectRatio="none" style="width:100%;height:100%;display:block;overflow:visible" aria-hidden="true">
                <path d={line.area} style="fill:var(--color-accent-200);opacity:0.6"></path>
                <path d={line.pastArea} style="fill:var(--color-accent-300);opacity:0.8"></path>
                <path d={line.zero} style="stroke:var(--color-text)" vector-effect="non-scaling-stroke"></path>
                <path d={line.ref} style="fill:none;stroke:var(--color-text);stroke-width:1.25;stroke-dasharray:5 4" vector-effect="non-scaling-stroke"></path>
                <path d={line.path} style="fill:none;stroke:var(--color-accent-700);stroke-width:2" vector-effect="non-scaling-stroke"></path>
                <line x1="0" y1="160" x2="1000" y2="160" style="stroke:var(--color-neutral-400)" vector-effect="non-scaling-stroke"></line>
              </svg>
              <div style="position:absolute;left:{playPct}%;top:{line.dotTop}%;width:12px;height:12px;box-sizing:border-box;background:var(--color-bg);border:2.5px solid var(--color-accent-800);transform:translate(-50%,-50%);pointer-events:none"></div>
            </div>
          {/if}
          <div style="position:absolute;top:26px;bottom:0;left:{playPct}%;border-left:1px solid var(--color-text);pointer-events:none"></div>
        </Scrub>
        <p style="margin:12px 0 0;font-size:12px" class="muted">Drag across the charts to scrub. ← → step between events; Space plays and pauses.</p>
      </div>

      {#if pay}
        <div class="blueprint" style="padding:20px 24px 18px">
          <Corners />
          <div style="display:flex;justify-content:space-between;align-items:baseline;gap:16px"><h3 style="font-size:24px;margin:0">{pay.P.label}</h3><span style="font-family:var(--font-heading);font-weight:600;font-size:22px">{pay.atLabel}</span></div>
          <p style="margin:4px 0 0;font-size:14px;text-wrap:pretty" class="muted">{pay.P.hint}</p>
          <div style="position:relative;height:230px;margin-top:14px">
            <svg viewBox="0 0 1000 200" preserveAspectRatio="none" style="width:100%;height:100%;display:block;overflow:visible" role="img" aria-label="{pay.P.label}. {pay.beLabel}. {pay.atLabel}.">
              <path d={pay.zero} style="stroke:var(--color-text)" vector-effect="non-scaling-stroke"></path>
              <path d={pay.beLine} style="stroke:var(--color-neutral-500);stroke-dasharray:4 4" vector-effect="non-scaling-stroke"></path>
              <path d={pay.path} style="fill:none;stroke:var(--color-accent-700);stroke-width:2.5" vector-effect="non-scaling-stroke"></path>
            </svg>
            <span style="position:absolute;left:4px;top:0;font-size:11px" class="muted">{pay.yHi}</span>
            <span style="position:absolute;left:4px;bottom:0;font-size:11px" class="muted">{pay.yLo}</span>
            <span style="position:absolute;left:{pay.bePct}%;top:2px;transform:translateX(6px);font-size:12px;color:var(--color-neutral-800);white-space:nowrap">{pay.beLabel}</span>
            <div style="position:absolute;left:{pay.atPct}%;top:0;bottom:0;border-left:1px solid var(--color-accent-800);pointer-events:none"></div>
            <div style="position:absolute;left:{pay.atPct}%;top:{pay.atTop}%;width:14px;height:14px;box-sizing:border-box;background:var(--color-bg);border:3px solid var(--color-accent-800);transform:translate(-50%,-50%);pointer-events:none"></div>
          </div>
          <div style="position:relative;height:16px;margin-top:4px" aria-hidden="true">{#each pay.xTicks as x (x.pct)}<span style="position:absolute;left:{x.pct}%;transform:translateX(-50%);font-size:11px;white-space:nowrap" class="muted">{x.label}</span>{/each}</div>
          <label style="display:flex;flex-direction:column;gap:6px;margin-top:16px">
            <span style="font-size:12px" class="muted">{pay.P.sliderLabel}</span>
            <input type="range" min={pay.P.lo} max={pay.P.hi} step={pay.P.step} value={pay.P.at} oninput={(x) => setTerm(pay.P.k, num(x))} />
          </label>
        </div>
      {/if}

      <div>
        <div style="display:flex;justify-content:space-between;align-items:baseline"><h2 style="font-size:24px;margin:0">Event schedule</h2><span style="font-size:13px" class="muted">{ev.length} events · showing {rowStart + 1}–{Math.min(ev.length, rowStart + 7)}</span></div>
        <table class="table" style="margin-top:6px">
          <thead><tr><th scope="col">Date</th><th scope="col">Events</th><th scope="col">What happened</th><th scope="col" style="text-align:right">Cashflow</th><th scope="col" style="text-align:right">{g.line ? g.line.label : '—'}</th></tr></thead>
          <tbody>
            {#each ev.slice(rowStart, rowStart + 7) as x, k (rowStart + k)}
              {@const i = rowStart + k}
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
              <tr onclick={() => go(i)} style="cursor:pointer;background:{i === idx ? 'var(--color-accent-100)' : 'transparent'}" aria-current={i === idx ? 'step' : undefined}>
                <td><button class="plain" onclick={(m) => { m.stopPropagation(); go(i); }}>{fd(x.date)}</button></td><td>{x.codes.join(' + ')}</td><td>{x.title}</td>
                <td style="text-align:right">{mag(x) ? sf2(netOf(x)) : 'no cashflow'}</td><td style="text-align:right">{x.lineVal != null && g.line ? g.line.fmt(x.lineVal) : '—'}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        <p style="margin:14px 0 0;font-size:14px;line-height:1.55;max-width:720px;text-wrap:pretty" class="muted">Every contract here, from a mortgage to an option, is evaluated the same way: generate the event schedule from the terms, then apply each event’s payoff and state transition in order.</p>
      </div>
    </div>

    <AsideInspector {ins} />
  </section>
</main>
