// Plain vanilla swap: SWPPV, a fixed-for-floating interest rate swap in one
// compact contract, from the side that pays fixed (PFL). The floating rate
// resets every quarter against an observed rate path, and each quarter one
// net amount changes hands.
import { evaluate, num, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, f0, pc, pcs, sf0, sf2, yf30E360, yrs } from '../format';
import { byDate, header, mech, pick, START } from './kit';
import { floatingRate } from './swaps';
import { PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const REF = 'SOFR-3M';

export function swppv(t: FamTerms, c: Narr): Family {
  const N = Number(t.notional);
  const fixed = Number(t.fixed);
  const float0 = Number(t.float0);
  const years = Number(t.years);
  const q = years * 4;
  const fl: number[] = [];
  for (let i = 0; i <= q; i++) fl.push(floatingRate(float0, i));
  const terms: Terms = {
    ...header('SWPPV', 'explorer-plain-swap', 'PFL'),
    dayCountConvention: '30E360',
    initialExchangeDate: ts(START()),
    maturityDate: ts(addM(q * 3)),
    notionalPrincipal: String(N),
    nominalInterestRate: String(fixed / 100),
    nominalInterestRate2: String(fl[0]),
    cycleOfInterestPayment: 'P3ML0',
    cycleAnchorDateOfInterestPayment: ts(addM(3)),
    cycleOfRateReset: 'P3ML0',
    cycleAnchorDateOfRateReset: ts(addM(3)),
    marketObjectCodeOfRateReset: REF,
    rateSpread: '0',
  };
  const series: Record<string, number> = {};
  for (let k = 1; k < q; k++) series[ts(addM(k * 3))] = fl[k];
  const scenario = { rates: { [REF]: series } };
  const events = evaluate(terms, scenario).events;
  const ev: FamEvent[] = [];
  let cum = 0;
  let fixT = 0;
  let flT = 0;
  let wins = 0;
  let k = 0;
  let cur = fl[0];
  let prev = addM(0);
  for (const g of byDate(events)) {
    const codes = g.events.map((e) => e.eventType);
    const ip = pick(g.events, 'IP');
    const rr = pick(g.events, 'RR');
    if (pick(g.events, 'IED')) {
      ev.push({ t: g.t, date: g.date, codes, comps: [], lineVal: 0, title: 'Swap starts',
        lead: `The swap starts on ${f0(N)}. No money changes hands today: the notional is only the amount the interest is worked out on. The first floating rate is ${pc(cur)}.`,
        cause: 'The initial exchange date (IED) starts the swap. In a plain vanilla swap the notional is never exchanged, so the event pays nothing.',
        state: [{ label: 'Fixed rate (paid)', before: '—', after: pcs(fixed) }, { label: 'Floating rate (received)', before: '—', after: pc(cur), fw: 600 }],
        mech: [mech('IED', 'Initial Exchange', '0', '= 0 (the notional is not exchanged)', 'Ipnr ← IPNR · Ipnr2 ← IPNR2 · Sd ← t')], raw: g.events });
      continue;
    }
    if (!ip && !rr && !pick(g.events, 'MD')) continue;
    const pay = ip ? num(ip.payoff) : 0;
    const yf = yf30E360(prev, g.date);
    const legFix = N * (fixed / 100) * yf;
    const legFl = N * cur * yf;
    const before = cur;
    if (ip) {
      k += 1;
      fixT += legFix;
      flT += legFl;
      cum += pay;
      if (pay > 0) wins += 1;
    }
    if (rr) cur = num(rr.nominalInterestRate);
    prev = g.date;
    const last = !!pick(g.events, 'MD');
    ev.push({ t: g.t, date: g.date, codes, comps: ip ? [{ label: pay >= 0 ? 'Net received' : 'Net paid', v: pay, tone: 'p' }] : [], lineVal: cum,
      title: last ? 'Final settlement' : `Settlement ${k} of ${q}`, jump: k === 1 ? 'First settlement' : last ? 'Swap ends' : null,
      lead: `For the quarter the floating side owes ${f0(legFl)} (${pc(before)}) and the fixed side ${f0(legFix)} (${pcs(fixed)}), so ${c.w} ${pay >= 0 ? c.vb('receives', 'receive') : c.vb('pays', 'pay')} the difference of ${f0(Math.abs(pay))}.${rr ? ` The floating rate resets to ${pc(cur)} for the next quarter.` : ' The swap then ends.'}`,
      cause: `The interest schedule (every 3 months) generated a net interest payment (IP): only the difference between the two rates moves.${rr ? ' A rate reset (RR) on the same day fixes the next floating rate from the observed market rate.' : ''}`,
      state: [{ label: 'Floating rate', before: pc(before), after: pc(cur), fw: rr ? 600 : undefined }, { label: 'Net received so far', before: sf0(cum - pay), after: sf0(cum), fw: 600 }],
      mech: [
        ...(ip ? [mech('IP', 'Interest Payment (net)', 'R(CNTRL) · NT · (Ipnr − Ipnr2) · Y(Sd, t)', `= −1 · ${f0(N)} · (${pcs(fixed)} − ${pc(before)}) · ${yf.toFixed(4)} = ${sf2(pay)}`, 'Sd ← t')] : []),
        ...(rr ? [mech('RR', 'Rate Reset (floating leg)', '0', `= 0 (no cashflow) · O(${REF}, t) = ${pc(cur)}`, `Ipnr2 ← ${pc(cur)}`)] : []),
      ], raw: g.events });
  }
  return {
    ev, maxT: years, role: c.narr ? `${c.Poss} side (pays fixed)` : 'your side (pays fixed)', path: taxPath('SWPPV'), terms, scenario,
    story: `${c.W} ${c.vb('has', 'have')} a ${f0(N)} floating-rate loan and ${c.vb('wants', 'want')} certainty. With a ${years}-year swap ${c.w} ${c.vb('pays', 'pay')} a fixed ${pcs(fixed)} and ${c.vb('receives', 'receive')} the floating rate, which covers the loan’s interest.`,
    note: 'A plain vanilla swap uses ACTUS type SWPPV: one contract with a fixed rate and a floating rate on the same notional, instead of two separate legs (SWAPS).',
    legend: [{ label: 'Net settlement', sw: PRI }],
    stats: [
      { label: 'Fixed paid', raw: fixT, fmt: f0 },
      { label: 'Floating received', raw: flT, fmt: f0 },
      { label: 'Net result', raw: cum, fmt: sf0, fmtD: f0 },
      { label: 'Quarters in favour', raw: wins, fmt: (v) => `${v} of ${q}` },
    ],
    line: { label: 'Net received so far', fmt: sf0 },
    sliders: [
      { k: 'notional', label: 'Notional', min: 1000000, max: 100000000, step: 1000000, fmt: f0 },
      { k: 'fixed', label: 'Fixed rate paid', min: 0.5, max: 8, step: 0.05, fmt: pcs },
      { k: 'float0', label: 'Floating rate level', min: 0.5, max: 8, step: 0.25, fmt: pcs },
      { k: 'years', label: 'Term', min: 1, max: 10, step: 1, fmt: yrs },
    ],
  };
}
