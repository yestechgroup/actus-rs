// Total return swap: TRSWP from the side that receives the total return of
// an equity index and pays a funding rate on the same notional. Every
// quarter the index return and the funding interest are netted into one
// payment; the gross run (DS = D) gives each side for the breakdown.
import { evaluate, num, ts, type EventDto, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, f0, pcs, sf0, sf2, yrs } from '../format';
import { byDate, header, marketPath, mech, pamLeg } from './kit';
import { INT, PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const INDEX = 'IDX-TR';
const lvl = (v: number): string => v.toFixed(2);

export function trswp(t: FamTerms, c: Narr): Family {
  const N = Number(t.notional);
  const funding = Number(t.funding);
  const growth = Number(t.growth);
  const years = Number(t.years);
  const q = years * 4;
  const terms: Terms = {
    ...header('TRSWP', 'explorer-trs', 'RPA'),
    notionalPrincipal: String(N),
    deliverySettlement: 'S',
    contractStructure: [
      { object: pamLeg('funding-leg', { notional: N, rate: funding / 100, months: q * 3, cycle: 3 }), referenceRole: 'FIL', referenceType: 'CNT' },
      { object: { marketObjectCode: INDEX }, referenceRole: 'UDL', referenceType: 'MOC' },
    ],
  };
  const level = (k: number) => marketPath(100, growth, k / 4, 0.4);
  const series: Record<string, number> = {};
  for (let k = 0; k <= q; k++) series[ts(addM(k * 3))] = level(k);
  const scenario = { unitPrices: { [INDEX]: series } };
  const net = evaluate(terms, scenario).events;
  const gross = evaluate({ ...terms, deliverySettlement: 'D' }, scenario).events;
  const legs = new Map<string, { ret: number; fund: number }>();
  for (const e of gross) {
    if (e.eventType !== 'IP') continue;
    const x = legs.get(e.eventDate) ?? { ret: 0, fund: 0 };
    if (num(e.notionalPrincipal) < 0) x.fund += num(e.payoff);
    else x.ret += num(e.payoff);
    legs.set(e.eventDate, x);
  }
  const ev: FamEvent[] = [{ t: 0, date: addM(0), codes: ['CDD'], comps: [], lineVal: 0, title: 'Swap starts',
    lead: `The swap starts on ${f0(N)} with the index at ${lvl(level(0))}. No money changes hands: ${c.w} ${c.vb('gets', 'get')} the index’s return without buying the shares.`,
    cause: 'A total return swap has two sides: a funding leg, a loan whose interest is paid but whose principal never moves, and a return leg that follows a market index.',
    state: [{ label: 'Index', before: '—', after: lvl(level(0)), fw: 600 }, { label: 'Funding rate', before: '—', after: pcs(funding) }],
    mech: [mech('CDD', 'Contract deal date (a term, not an event)', '—', 'No payoff is evaluated', '—')], raw: [] }];
  let cum = 0;
  let retT = 0;
  let fundT = 0;
  let k = 0;
  let prevLvl = level(0);
  for (const g of byDate(net)) {
    const ip = g.events.find((e) => e.eventType === 'IP');
    const md = g.events.find((e) => e.eventType === 'MD');
    if (!ip && !md) continue;
    const raw: EventDto[] = g.events;
    const pay = ip ? num(ip.payoff) : 0;
    const x = legs.get(g.events[0].eventDate) ?? { ret: 0, fund: 0 };
    const now = series[g.events[0].eventDate.slice(0, 19)] ?? prevLvl;
    k += ip ? 1 : 0;
    cum += pay;
    retT += x.ret;
    fundT += x.fund;
    ev.push({ t: g.t, date: g.date, codes: g.events.map((e) => e.eventType), comps: ip ? [{ label: 'Index return', v: x.ret, tone: 'p' }, { label: 'Funding paid', v: x.fund, tone: 'i' }] : [], lineVal: cum,
      title: md ? 'Final settlement' : `Settlement ${k} of ${q}`, jump: k === 1 ? 'First settlement' : md ? 'Swap ends' : null,
      lead: `The index moved from ${lvl(prevLvl)} to ${lvl(now)}, a return of ${sf2(x.ret)} on the notional. Funding interest for the quarter is ${f0(-x.fund)}, so ${c.w} ${pay >= 0 ? c.vb('receives', 'receive') : c.vb('pays', 'pay')} ${f0(Math.abs(pay))} net.${md ? ' The swap then ends.' : ''}`,
      cause: 'On each reset date (the funding leg’s interest dates) the return leg pays the index’s change since the last reset, and the funding leg its interest. With net settlement only the difference moves.',
      state: [{ label: 'Index', before: lvl(prevLvl), after: lvl(now), fw: 600 }, { label: 'Net received so far', before: sf0(cum - pay), after: sf0(cum) }],
      mech: [mech('IP', 'Interest Payment (net)', 'R(CNTRL) · (Nt · (I(t) / I(t−1) − 1) − Isc · Ipnr · Y · Nt)', `= ${sf2(x.ret)} ${x.fund < 0 ? '−' : '+'} ${f0(Math.abs(x.fund))} = ${sf2(pay)}`, 'Sd ← t')], raw });
    prevLvl = now;
  }
  return {
    ev, maxT: years, role: c.narr ? `${c.Poss} side (receives the return)` : 'your side (receives the return)', path: taxPath('TRSWP'), terms, scenario,
    story: `${c.W} ${c.vb('wants', 'want')} the return of a ${f0(N)} equity portfolio without buying it. In a ${years}-year swap ${c.w} ${c.vb('receives', 'receive')} the index’s total return every quarter and ${c.vb('pays', 'pay')} ${pcs(funding)} a year on the notional.`,
    note: 'A total return swap uses ACTUS type TRSWP: a funding leg (here a bullet loan with no principal exchanged) against a return leg read from a market index. The index path is illustrative.',
    legend: [{ label: 'Index return', sw: PRI }, { label: 'Funding', sw: INT }],
    stats: [
      { label: 'Index return received', raw: retT, fmt: sf0, fmtD: f0 },
      { label: 'Funding paid', raw: -fundT, fmt: f0 },
      { label: 'Net result', raw: cum, fmt: sf0, fmtD: f0 },
      { label: 'Index at the end', raw: prevLvl, fmt: lvl },
    ],
    line: { label: 'Net received so far', fmt: sf0 },
    sliders: [
      { k: 'notional', label: 'Notional', min: 1000000, max: 50000000, step: 1000000, fmt: f0 },
      { k: 'funding', label: 'Funding rate', min: 0.5, max: 10, step: 0.25, fmt: pcs },
      { k: 'growth', label: 'Index trend', min: -15, max: 20, step: 0.5, fmt: (v) => `${v > 0 ? '+' : ''}${v}% a year` },
      { k: 'years', label: 'Term', min: 1, max: 10, step: 1, fmt: yrs },
    ],
  };
}
