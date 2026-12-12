<script lang="ts">
  // Advanced: every contract type the engine supports, with its full ACTUS
  // parameter form, validation, a risk-factor scenario editor, the event
  // timeline, calendar and cashflow chart, the raw JSON sent and received,
  // and the applicability matrix. The previous Explorer, in the new design.
  import Corners from '../components/Corners.svelte';
  import Seg from '../components/Seg.svelte';
  import { SPEC_URL, TI } from '../lib/catalog';
  import { engine, type ParamSpec } from '../lib/engine';
  import { app } from '../lib/app.svelte';
  import { TYPE_DESCRIPTIONS } from '../lib/advanced/types';
  import { buildMatrix, prettyJson, run, scenarioJson, type ObservedEventInput, type RateObservation } from '../lib/advanced/run';
  import {
    buildCalendar,
    buildChart,
    buildErrors,
    buildEventViews,
    buildParamViews,
    buildStats,
    buildTimeline,
    diffEventTypes,
    parseIsoPeriodDays,
  } from '../lib/advanced/view';

  const types = engine.contractTypes();
  const CATS = ['Basic', 'Combined', 'Credit Enhancement', 'Non-standard'];
  const matrix = buildMatrix(engine.applicabilityMatrix(), engine.attributeMeta());
  const OBSERVABLE = ['PP', 'PY', 'CE', 'IP', 'PR', 'FP', 'RR', 'XD', 'DV', 'MR', 'TD', 'STD', 'CNV', 'LIQ', 'DIS'];

  let search = $state('');
  let groups = $derived(
    CATS.map((name) => ({
      name,
      types: types.filter(
        (t) => (t.category ?? 'Basic') === name &&
          (!search || t.acronym.toLowerCase().includes(search.toLowerCase()) || label(t.acronym).toLowerCase().includes(search.toLowerCase())),
      ),
    })).filter((g) => g.types.length),
  );
  let shown = $derived(groups.reduce((a, g) => a + g.types.length, 0));

  let selected = $derived(types.some((t) => t.acronym === app.advancedType) ? app.advancedType : 'PAM');
  let info = $derived(types.find((t) => t.acronym === selected)!);
  let desc = $derived(TYPE_DESCRIPTIONS[selected]);
  const label = (code: string) => TYPE_DESCRIPTIONS[code]?.name ?? TI[code]?.name ?? code;

  // ---- form values, reseeded from the spec defaults on a new type ----
  // Event types that appeared or vanished with the last edit.
  let prevTypes: Set<string> | null = null;
  let chips = $state<{ text: string; tone: 'add' | 'del' }[]>([]);
  let specs = $state<ParamSpec[]>([]);
  let values = $state<Record<string, string>>({});
  let seededFor = '';
  $effect.pre(() => {
    if (selected !== seededFor) {
      seededFor = selected;
      const s = engine.paramSpecs(selected);
      specs = s;
      values = Object.fromEntries(s.map((x) => [x.key, x.value]));
      prevTypes = null;
      chips = [];
    }
  });

  // ---- scenario ----
  let rates = $state<RateObservation[]>([]);
  let observed = $state<ObservedEventInput[]>([]);
  let nextId = 0;
  let rateForm = $state({ code: '', time: '', value: '' });
  let obsForm = $state({ eventType: 'PP', time: '', payoff: '' });
  function addRate(e: SubmitEvent) {
    e.preventDefault();
    const { code, time, value } = rateForm;
    if (!code.trim() || !time || value === '') return;
    rates = [...rates, { id: nextId++, code: code.trim(), time, value }];
  }
  function addObserved(e: SubmitEvent) {
    e.preventDefault();
    const { eventType, time, payoff } = obsForm;
    if (!eventType || !time) return;
    observed = [...observed, { id: nextId++, eventType, time, payoff }];
  }

  // ---- evaluation ----
  let r = $derived(run(selected, values, scenarioJson(rates, observed)));
  let events = $derived(r.result?.events ?? []);
  let params = $derived(buildParamViews(specs.map((s) => ({ ...s, value: values[s.key] ?? s.value })), r.report));
  let errors = $derived(buildErrors(r.report));
  let timeline = $derived(buildTimeline(events));
  let calendar = $derived(buildCalendar(events, parseIsoPeriodDays(values['gracePeriod'])));
  let stats = $derived(buildStats(events));
  let chart = $derived(buildChart(events));
  let eventViews = $derived(buildEventViews(events));

  function setValue(key: string, v: string) {
    prevTypes = new Set(events.map((e) => e.eventType));
    values[key] = v;
    chips = diffEventTypes(prevTypes, run(selected, values, scenarioJson(rates, observed)).result?.events ?? []);
  }

  let mainView = $state<'timeline' | 'schedule' | 'cashflow' | 'table'>('timeline');
  let chartView = $state<'bar' | 'line' | 'cumulative'>('bar');

  let debug = $derived({
    terms: prettyJson(r.terms),
    valid: prettyJson(r.reportRaw),
    scenario: r.scenario === null ? '(no scenario: evaluate() without risk factors)' : prettyJson(r.scenario),
    response: r.result ? JSON.stringify(r.result, null, 2) : `(evaluation failed) ${r.error}`,
  });
  let copyLabel = $state('Copy all');
  function copyDebug() {
    const text = [`# contract: ${selected}`, `# terms\n${debug.terms}`, `# validation\n${debug.valid}`, `# scenario\n${debug.scenario}`, `# response\n${debug.response}`].join('\n\n');
    navigator.clipboard.writeText(text).then(
      () => {
        copyLabel = 'Copied';
        setTimeout(() => (copyLabel = 'Copy all'), 1500);
      },
      () => (copyLabel = 'Copy failed'),
    );
  }

  function pick(code: string) {
    app.advancedType = code;
  }

  const KIND_BG: Record<string, string> = {
    ied: 'var(--color-text)',
    ip: 'var(--color-neutral-500)',
    pr: 'var(--color-accent-600)',
    md: 'var(--color-accent-800)',
    other: 'var(--color-bg)',
  };
  const STATUS: Record<string, { c: string; t: string }> = {
    'required-set': { c: 'var(--color-accent-600)', t: 'Required, set' },
    'required-missing': { c: '#b42318', t: 'Required, missing' },
    'optional-set': { c: 'var(--color-neutral-600)', t: 'Optional, set' },
    'optional-unset': { c: 'transparent', t: 'Optional, not set' },
  };
  const LEVEL_BG: Record<string, string> = {
    base: 'var(--color-accent-800)',
    required: 'var(--color-accent-500)',
    applicable: 'var(--color-neutral-300)',
    none: 'transparent',
  };
</script>

<main style="max-width:1560px;margin:0 auto;padding:24px 40px 112px;display:grid;grid-template-columns:260px minmax(0,1fr);gap:36px;align-items:start">
  <nav aria-label="Contract types" style="position:sticky;top:16px;display:flex;flex-direction:column;gap:14px;max-height:calc(100vh - 32px);overflow:auto">
    <div>
      <div class="eyebrow">Advanced</div>
      <h1 style="font-size:30px;margin:6px 0 4px">Contract workbench</h1>
      <p style="font-size:13px;margin:0;line-height:1.5" class="muted">Every ACTUS type in the engine, with its full term sheet.</p>
    </div>
    <label style="display:flex;flex-direction:column;gap:4px;font-size:12px" class="muted">
      Search types
      <input type="search" bind:value={search} placeholder="PAM, swap…" class="input" style="font-size:14px;padding:6px 8px;border:1px solid var(--color-divider);background:var(--color-bg);color:var(--color-text)" />
    </label>
    <span style="font-size:12px" class="muted" aria-live="polite">{shown} of {types.length} types</span>
    {#each groups as g (g.name)}
      <div>
        <h2 style="font-size:13px;letter-spacing:0.08em;text-transform:uppercase;margin:0 0 6px" class="muted">{g.name}</h2>
        <ul style="list-style:none;margin:0;padding:0;display:flex;flex-direction:column">
          {#each g.types as t (t.acronym)}
            <li>
              <a href="#/advanced/{t.acronym}" aria-current={t.acronym === selected ? 'page' : undefined} class="tint" onclick={() => pick(t.acronym)}
                style="display:flex;gap:10px;align-items:baseline;padding:6px 8px;text-decoration:none;color:inherit;border-left:2px solid {t.acronym === selected ? 'var(--color-accent)' : 'transparent'};background:{t.acronym === selected ? 'var(--color-accent-100)' : 'transparent'}">
                <span class="mono" style="font-size:12px;min-width:46px;font-weight:600">{t.acronym}</span><span style="font-size:13px">{label(t.acronym)}</span>
              </a>
            </li>
          {/each}
        </ul>
      </div>
    {/each}
  </nav>

  <div style="min-width:0;display:flex;flex-direction:column;gap:28px">
    <section>
      <div style="display:flex;gap:10px;align-items:center"><span class="tag tag-accent">{selected}</span><span class="tag tag-outline">{info.category ?? 'Basic'}</span></div>
      <h2 style="font-size:48px;line-height:1;margin:12px 0 10px">{desc?.name ?? info.name}</h2>
      <p style="font-size:17px;line-height:1.5;margin:0;max-width:820px;text-wrap:pretty">{desc?.description ?? TI[selected]?.desc}</p>
      {#if desc}
        <p style="font-size:14px;line-height:1.55;margin:10px 0 0;max-width:820px;text-wrap:pretty" class="muted">{desc.spec}</p>
        <div style="display:flex;gap:6px;align-items:center;margin-top:12px;font-size:13px" class="muted">Key events{#each desc.keyEvents as k (k)}<span class="tag tag-outline mono">{k}</span>{/each}{#if info.category === 'Non-standard'}<span style="margin-left:10px">Not an ACTUS contract type: a crate extension (SI-058)</span>{:else}<a href={SPEC_URL} target="_blank" rel="noopener" style="margin-left:10px">ACTUS documentation ↗</a>{/if}</div>
      {/if}
    </section>

    <section class="blueprint" style="padding:18px 22px" aria-labelledby="terms-h">
      <Corners />
      <div style="display:flex;justify-content:space-between;align-items:center;gap:12px">
        <h3 id="terms-h" style="font-size:22px;margin:0">Contract terms</h3>
        <span style="font-size:13px" class="muted" role="status">{r.report.valid ? 'Valid against the applicability rules' : `${errors.length} validation ${errors.length === 1 ? 'error' : 'errors'}`}</span>
      </div>
      <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(220px,1fr));gap:12px 20px;margin-top:14px">
        {#each params as p (p.key)}
          {@const st = STATUS[p.status] ?? STATUS['optional-unset']}
          <label style="display:flex;flex-direction:column;gap:4px;font-size:12px">
            <span style="display:flex;gap:6px;align-items:center" class="muted">
              <span aria-hidden="true" title={st.t} style="width:8px;height:8px;border-radius:50%;border:1px solid {st.c === 'transparent' ? 'var(--color-neutral-500)' : st.c};background:{st.c};flex:none"></span>
              <span style="color:var(--color-text)">{p.label}</span>{#if p.code}<span class="mono">{p.code}</span>{/if}
              <span class="sr-only">({st.t})</span>
            </span>
            {#if p.kind === 'select'}
              <select value={p.value} onchange={(e) => setValue(p.key, e.currentTarget.value)} aria-invalid={p.invalid} style="font:inherit;font-size:14px;padding:5px 6px;border:1px solid {p.invalid ? '#b42318' : 'var(--color-divider)'};background:var(--color-bg);color:var(--color-text)">
                {#each p.options ?? [] as o (o.value)}<option value={o.value}>{o.label}</option>{/each}
              </select>
            {:else}
              <input type={p.kind === 'number' ? 'number' : p.kind === 'date' ? 'date' : 'text'} step={p.kind === 'number' ? (p.step ?? 'any') : undefined} value={p.value}
                onchange={(e) => setValue(p.key, e.currentTarget.value)} aria-invalid={p.invalid}
                style="font:inherit;font-size:14px;padding:5px 6px;border:1px solid {p.invalid ? '#b42318' : 'var(--color-divider)'};background:var(--color-bg);color:var(--color-text);min-width:0" />
            {/if}
            {#if p.invalid}<span style="color:#b42318">{p.errorCode}</span>{/if}
          </label>
        {/each}
      </div>
      {#if errors.length}
        <ul style="margin:14px 0 0;padding:10px 14px 10px 30px;border:1px solid #b42318;font-size:13px">
          {#each errors as er, k (k)}<li><span class="mono">{er.code}</span> · {er.message}</li>{/each}
        </ul>
      {/if}
    </section>

    {#if r.error}
      <div role="alert" style="padding:12px 16px;border:1px solid #b42318;font-size:14px"><strong>The engine rejected this contract.</strong> <span class="mono">{r.error}</span></div>
    {/if}
    {#if chips.length}
      <div aria-live="polite" style="display:flex;gap:6px;flex-wrap:wrap;font-size:13px">
        {#each chips as c (c.text)}<span class="tag {c.tone === 'add' ? 'tag-accent' : 'tag-outline'}">{c.text}</span>{/each}
      </div>
    {/if}

    {#if events.length}
      <section aria-label="Summary" style="display:grid;grid-template-columns:repeat(4,minmax(0,1fr));border:1px solid var(--color-divider)">
        {#each stats as s (s.label)}
          <div style="padding:12px 18px;border-right:1px solid var(--color-divider);display:flex;flex-direction:column;gap:2px"><span style="font-size:12px;letter-spacing:0.06em;text-transform:uppercase" class="muted">{s.label}</span><span style="font-family:var(--font-heading);font-weight:600;font-size:30px;line-height:1.1">{s.value}</span></div>
        {/each}
      </section>
    {/if}

    <section aria-labelledby="sched-h">
      <div style="display:flex;justify-content:space-between;align-items:center;gap:16px">
        <h3 id="sched-h" style="font-size:24px;margin:0">Event schedule <span style="font-size:15px;font-weight:400" class="muted">{events.length} events · {r.result?.contractStatus ?? '—'}</span></h3>
        <Seg label="Schedule view" opts={[['timeline', 'Timeline'], ['schedule', 'Calendar'], ['cashflow', 'Cashflow'], ['table', 'Table']] as [typeof mainView, string][]} value={mainView} onpick={(v) => (mainView = v)} />
      </div>
      {#if !events.length}
        <p class="muted" style="margin-top:14px">No events. {r.error ? 'See the engine message above.' : 'Adjust the terms to generate a schedule.'}</p>
      {:else if mainView === 'timeline'}
        <div style="overflow-x:auto;margin-top:14px;border:1px solid var(--color-divider)">
          <div style="min-width:{timeline.axisMinWidth};position:relative">
            {#each timeline.lanes.filter((l) => l.hasLane) as lane (lane.key)}
              <div style="display:grid;grid-template-columns:120px minmax(0,1fr);border-bottom:1px solid var(--color-divider)">
                <div style="padding:10px 12px;font-size:12px;position:sticky;left:0;background:var(--color-bg);z-index:1" class="muted">{lane.label}</div>
                <div style="position:relative;height:40px">
                  {#each lane.events as ev, k (k)}
                    <span title="{ev.dateText.slice(0, 10)} · {ev.eventType} {ev.eventLabel} · payoff {ev.payoffText} · notional {ev.notionalText}"
                      style="position:absolute;left:{ev.leftPct}%;top:50%;width:10px;height:10px;transform:translate(-50%,-50%){ev.kind === 'ied' || ev.kind === 'md' ? ' rotate(45deg)' : ''};box-sizing:border-box;border:1.5px solid var(--color-text);border-radius:{ev.kind === 'other' ? '50%' : '0'};background:{KIND_BG[ev.kind]}"></span>
                  {/each}
                </div>
              </div>
            {/each}
            <div style="display:grid;grid-template-columns:120px minmax(0,1fr)">
              <span></span>
              <div style="position:relative;height:22px">{#each timeline.yearTicks as y (y.label)}<span style="position:absolute;left:{y.leftPct}%;transform:translateX(-50%);font-size:11px;top:4px" class="muted">{y.label}</span>{/each}</div>
            </div>
          </div>
        </div>
        <p style="font-size:12px;margin:8px 0 0" class="muted">Hover a mark for its date, payoff and notional. Each lane groups related ACTUS event types.</p>
      {:else if mainView === 'schedule'}
        {#if calendar.notice}<p style="font-size:13px" class="muted">{calendar.notice}</p>{/if}
        <div style="display:flex;flex-direction:column;gap:18px;margin-top:14px">
          {#each calendar.years as y (y.year)}
            <div>
              <h4 style="font-size:20px;margin:0 0 8px">{y.label}</h4>
              <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(190px,1fr));gap:12px">
                {#each y.months as m (m.key)}
                  <div style="border:1px solid var(--color-divider);padding:8px;opacity:{m.hasEvents ? 1 : 0.55}">
                    <div style="font-size:12px;font-weight:600;margin-bottom:4px">{m.label}</div>
                    <div style="display:grid;grid-template-columns:repeat(7,1fr);gap:2px;font-size:10px;text-align:center">
                      {#each ['M', 'T', 'W', 'T', 'F', 'S', 'S'] as d, k (k)}<span class="muted">{d}</span>{/each}
                      {#each m.cells as c, k (k)}
                        {#if c.blank}<span></span>
                        {:else if c.hasEvent}
                          <span title={c.lines?.map((l) => `${l.eventType} ${l.payoffText}`).join('\n')} style="padding:2px 0;background:{c.kind === 'other' ? 'var(--color-neutral-300)' : KIND_BG[c.kind ?? 'other']};color:{c.kind === 'ip' || c.kind === 'other' ? 'var(--color-text)' : 'var(--color-bg)'};font-weight:600">{c.day}</span>
                        {:else}<span style="padding:2px 0;background:{c.grace ? 'var(--color-accent-100)' : 'transparent'}">{c.day}</span>{/if}
                      {/each}
                    </div>
                  </div>
                {/each}
              </div>
            </div>
          {/each}
        </div>
      {:else if mainView === 'cashflow'}
        <div style="display:flex;justify-content:flex-end;margin-top:12px"><Seg label="Chart" opts={[['bar', 'Bars'], ['line', 'Line'], ['cumulative', 'Cumulative']] as [typeof chartView, string][]} value={chartView} onpick={(v) => (chartView = v)} /></div>
        <div style="display:grid;grid-template-columns:70px minmax(0,1fr);margin-top:10px">
          <div style="position:relative;height:300px">{#each chart.yTicks as y (y.bottomPct)}<span style="position:absolute;right:8px;bottom:{y.bottomPct}%;transform:translateY(50%);font-size:11px" class="muted">{y.label}</span>{/each}</div>
          <div style="position:relative;height:300px;border-left:1px solid var(--color-text)">
            <div style="position:absolute;left:0;right:0;top:50%;border-top:1px solid var(--color-text)"></div>
            {#if chartView === 'bar'}
              <div style="position:absolute;inset:0;display:flex;gap:1px;align-items:stretch">
                {#each chart.bars as b, k (k)}
                  <div title={b.label} style="flex:1;position:relative">
                    <div style="position:absolute;left:10%;right:10%;{b.sign === 'out' ? 'top:50%' : 'bottom:50%'};height:{Number(b.heightPct) / 2}%;background:{b.sign === 'out' ? 'var(--color-neutral-500)' : 'var(--color-accent-600)'}"></div>
                  </div>
                {/each}
              </div>
            {:else}
              <svg viewBox="0 0 1000 300" preserveAspectRatio="none" style="position:absolute;inset:0;width:100%;height:100%" role="img" aria-label="{chartView === 'line' ? 'Payoff per event' : 'Cumulative payoff'}">
                <polyline points={chartView === 'line' ? chart.linePoints : chart.cumulativePoints} style="fill:none;stroke:var(--color-accent-700);stroke-width:2" vector-effect="non-scaling-stroke" />
              </svg>
            {/if}
          </div>
        </div>
        <p style="font-size:12px;margin:8px 0 0" class="muted">Payoff of each event, from the contract role's side: up is received, down is paid.</p>
      {:else}
        <div style="max-height:520px;overflow:auto;margin-top:10px">
          <table class="table">
            <thead><tr><th scope="col">Date</th><th scope="col">Event</th><th scope="col" style="text-align:right">Payoff</th><th scope="col" style="text-align:right">Notional</th><th scope="col" style="text-align:right">Rate</th><th scope="col" style="text-align:right">Accrued</th></tr></thead>
            <tbody>
              {#each events as ev, k (k)}
                <tr><td class="mono" style="font-size:13px">{ev.eventDate.slice(0, 10)}</td><td><span class="mono">{ev.eventType}</span> <span class="muted" style="font-size:13px">{eventViews[k].eventLabel}</span></td><td style="text-align:right">{ev.payoff}</td><td style="text-align:right">{ev.notionalPrincipal}</td><td style="text-align:right">{ev.nominalInterestRate}</td><td style="text-align:right">{ev.accruedInterest}</td></tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </section>

    <section class="blueprint" style="padding:18px 22px" aria-labelledby="scen-h">
      <Corners />
      <div style="display:flex;justify-content:space-between;align-items:center">
        <h3 id="scen-h" style="font-size:22px;margin:0">Risk-factor scenario</h3>
        {#if rates.length || observed.length}<button class="btn btn-ghost" onclick={() => { rates = []; observed = []; }}>Clear scenario</button>{/if}
      </div>
      <p style="font-size:13px;margin:6px 0 0;max-width:820px" class="muted">Market observations for rate resets (by market object code) and observed events such as prepayments. With any entry, the contract is evaluated with <span class="mono">evaluate_with_risk</span>.</p>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:28px;margin-top:14px">
        <div>
          <h4 style="font-size:16px;margin:0 0 8px">Rate observations</h4>
          <form onsubmit={addRate} style="display:flex;gap:6px;align-items:end;flex-wrap:wrap;font-size:12px">
            <label style="display:flex;flex-direction:column;gap:2px" class="muted">Market object code<input bind:value={rateForm.code} placeholder="e.g. REF-RATE" style="font:inherit;font-size:13px;padding:4px 6px;width:130px" /></label>
            <label style="display:flex;flex-direction:column;gap:2px" class="muted">Date<input type="date" aria-label="Observation date" bind:value={rateForm.time} style="font:inherit;font-size:13px;padding:3px 6px" /></label>
            <label style="display:flex;flex-direction:column;gap:2px" class="muted">Value<input type="number" step="any" bind:value={rateForm.value} placeholder="0.05" style="font:inherit;font-size:13px;padding:4px 6px;width:80px" /></label>
            <button class="btn btn-secondary" type="submit">Add rate</button>
          </form>
          {#if rates.length}
            <ul style="list-style:none;padding:0;margin:10px 0 0;font-size:13px">
              {#each rates as x (x.id)}<li style="display:flex;gap:10px;align-items:center;padding:4px 0;border-bottom:1px solid var(--color-divider)"><span class="mono">{x.code}</span><span>{x.time}</span><span>{x.value}</span><button class="btn btn-ghost" style="margin-left:auto" aria-label="Remove {x.code} on {x.time}" onclick={() => (rates = rates.filter((y) => y.id !== x.id))}>Remove</button></li>{/each}
            </ul>
          {/if}
        </div>
        <div>
          <h4 style="font-size:16px;margin:0 0 8px">Observed events</h4>
          <form onsubmit={addObserved} style="display:flex;gap:6px;align-items:end;flex-wrap:wrap;font-size:12px">
            <label style="display:flex;flex-direction:column;gap:2px" class="muted">Type<select aria-label="Observed event type" bind:value={obsForm.eventType} style="font:inherit;font-size:13px;padding:4px 6px">{#each OBSERVABLE as o (o)}<option>{o}</option>{/each}</select></label>
            <label style="display:flex;flex-direction:column;gap:2px" class="muted">Date<input type="date" aria-label="Observed event date" bind:value={obsForm.time} style="font:inherit;font-size:13px;padding:3px 6px" /></label>
            <label style="display:flex;flex-direction:column;gap:2px" class="muted">Payoff<input type="number" step="any" aria-label="Observed event payoff" bind:value={obsForm.payoff} style="font:inherit;font-size:13px;padding:4px 6px;width:100px" /></label>
            <button class="btn btn-secondary" type="submit">Add event</button>
          </form>
          {#if observed.length}
            <ul style="list-style:none;padding:0;margin:10px 0 0;font-size:13px">
              {#each observed as x (x.id)}<li style="display:flex;gap:10px;align-items:center;padding:4px 0;border-bottom:1px solid var(--color-divider)"><span class="mono">{x.eventType}</span><span>{x.time}</span><span>{x.payoff}</span><button class="btn btn-ghost" style="margin-left:auto" aria-label="Remove {x.eventType} on {x.time}" onclick={() => (observed = observed.filter((y) => y.id !== x.id))}>Remove</button></li>{/each}
            </ul>
          {/if}
        </div>
      </div>
    </section>

    <details style="border:1px solid var(--color-divider)">
      <summary style="padding:12px 18px;cursor:pointer;font-family:var(--font-heading);font-weight:600;font-size:18px">Engine JSON: terms, validation, scenario and response</summary>
      <div style="padding:0 18px 18px">
        <div style="display:flex;justify-content:flex-end"><button class="btn btn-secondary" onclick={copyDebug}>{copyLabel}</button></div>
        <div style="display:grid;grid-template-columns:1fr 1fr;gap:16px;margin-top:10px">
          {#each [['Terms', debug.terms], ['Validation', debug.valid], ['Scenario', debug.scenario], ['Response', debug.response]] as [h, body] (h)}
            <div><h4 style="font-size:14px;margin:0 0 4px">{h}</h4><pre class="mono" style="margin:0;font-size:11.5px;max-height:320px;overflow:auto;background:var(--color-accent-900);color:var(--color-accent-100);padding:10px 12px">{body}</pre></div>
          {/each}
        </div>
      </div>
    </details>

    <details style="border:1px solid var(--color-divider)">
      <summary style="padding:12px 18px;cursor:pointer;font-family:var(--font-heading);font-weight:600;font-size:18px">Applicability matrix: {matrix.attributes.length} attributes × {matrix.rows.length} contract types</summary>
      <div style="padding:0 18px 18px">
        <p style="font-size:13px" class="muted">Which ACTUS attributes each contract type requires or accepts. Hover a column for the attribute.</p>
        <div style="display:flex;gap:16px;font-size:12px;margin-bottom:10px" class="muted">
          {#each [['base', 'base required'], ['required', 'required'], ['applicable', 'applicable'], ['none', 'not applicable']] as [lv, txt] (lv)}<span style="display:flex;gap:6px;align-items:center"><span style="width:10px;height:10px;border:1px solid var(--color-divider);background:{LEVEL_BG[lv]}"></span>{txt}</span>{/each}
        </div>
        <div style="overflow:auto;max-height:560px">
          <table style="border-collapse:collapse;font-size:10px">
            <thead>
              <tr><th></th>{#each matrix.attributes as a (a.acronym)}<th scope="col" title="{a.name} ({a.acronym}, {a.dataType ?? '—'}): {a.description}" style="writing-mode:vertical-rl;transform:rotate(180deg);font-weight:400;padding:2px;position:sticky;top:0;background:var(--color-bg)" class="mono">{a.acronym}</th>{/each}</tr>
            </thead>
            <tbody>
              {#each matrix.rows as row (row.acronym)}
                <tr style="background:{row.acronym === selected ? 'var(--color-accent-100)' : 'transparent'}">
                  <th scope="row" style="text-align:left;padding:1px 8px 1px 0;position:sticky;left:0;background:var(--color-bg)">{#if types.some((t) => t.acronym === row.acronym)}<a href="#/advanced/{row.acronym}" class="mono" onclick={() => pick(row.acronym)}>{row.acronym}</a>{:else}<span class="mono muted" title="Not in the engine yet">{row.acronym}</span>{/if}</th>
                  {#each row.cells as c, k (k)}<td style="padding:1px"><span style="display:block;width:9px;height:9px;background:{LEVEL_BG[c]};border:1px solid {c === 'none' ? 'transparent' : 'var(--color-divider)'}"></span></td>{/each}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </div>
    </details>
  </div>
</main>
