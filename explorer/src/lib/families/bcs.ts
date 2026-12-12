// Barrier note: BCS with two note legs on the same notional. The first leg
// (a high coupon) is active from the start; the index is checked every
// quarter (BDM), and the first time it falls below the barrier (BDC) the
// contract switches to the second leg (a low coupon) for the rest of its
// life.
import { evaluate, num, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, f0, fd, pcs, sf0, sf2, yrs } from '../format';
import { byDate, header, marketPath, mech, pamLeg, pick } from './kit';
import { INT, PRI, type FamEvent, type FamTerms, type Family, type Mech, type Narr } from './types';

const INDEX = 'IDX-EU50';
const lvl = (v: number): string => v.toFixed(1);

export function bcs(t: FamTerms, c: Narr): Family {
  const A = Number(t.amount);
  const high = Number(t.high);
  const low = Number(t.low);
  const barrier = Number(t.barrier);
  const trend = Number(t.trend);
  const years = Number(t.years);
  const q = years * 4;
  const leg = (id: string, rate: number) => pamLeg(id, { notional: A, rate: rate / 100, months: years * 12, cycle: 6 });
  const terms: Terms = {
    ...header('BCS', 'explorer-barrier-note', 'BUY'),
    marketObjectCode: INDEX,
    maturityDate: ts(addM(years * 12)),
    boundaryValue: String(barrier),
    boundaryDirection: 'DECR',
    boundaryEffect: 'INSEL',
    boundaryLegInitiallyActive: 'FIL',
    boundaryMonitoringAnchorDate: ts(addM(3)),
    boundaryMonitoringCycle: 'P3ML0',
    boundaryMonitoringEndDate: ts(addM(years * 12)),
    contractStructure: [
      { object: leg('high-coupon', high), referenceRole: 'FIL', referenceType: 'CNT' },
      { object: leg('low-coupon', low), referenceRole: 'SEL', referenceType: 'CNT' },
    ],
  };
  const level = (k: number) => marketPath(100, trend, k / 4, 1.3);
  const series: Record<string, number> = {};
  for (let k = 1; k <= q; k++) series[ts(addM(k * 3))] = level(k);
  const scenario = { unitPrices: { [INDEX]: series } };
  const events = evaluate(terms, scenario).events;
  const ev: FamEvent[] = [];
  let coupons = 0;
  let cum = 0;
  let switched: Date | null = null;
  let idx = 100;
  for (const g of byDate(events)) {
    const codes = [...new Set(g.events.map((e) => e.eventType))];
    const ied = pick(g.events, 'IED');
    const ip = pick(g.events, 'IP');
    const bdm = pick(g.events, 'BDM');
    const bdc = pick(g.events, 'BDC');
    const md = g.events.find((e) => e.eventType === 'MD' && num(e.payoff) !== 0);
    const before = idx;
    if (bdm) idx = series[bdm.eventDate.slice(0, 19)] ?? idx;
    if (ied) {
      cum += num(ied.payoff);
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Note bought', v: num(ied.payoff), tone: 'p' }], lineVal: 100, title: 'Note bought',
        lead: `${c.W} ${c.vb('invests', 'invest')} ${f0(A)}. The note pays ${pcs(high)} a year while the index stays above ${lvl(barrier)}; the index starts at 100.`,
        cause: 'The note is two contracts in one. The first leg, a bond paying the high coupon, is active from the start; the second, paying the low coupon, waits to be switched on.',
        state: [{ label: 'Active leg', before: '—', after: `High coupon (${pcs(high)})`, fw: 600 }, { label: 'Index', before: '—', after: '100.0' }],
        mech: [mech('IED', 'Initial Exchange (first leg)', 'R(CNTRL) · (−1) · NT', `= −1 · ${f0(A)} = ${sf2(num(ied.payoff))}`, 'Nt ← NT · Ipnr ← IPNR(FIL)')], raw: g.events });
      continue;
    }
    const ipV = ip ? num(ip.payoff) : 0;
    const mdV = md ? num(md.payoff) : 0;
    coupons += ipV;
    cum += ipV + mdV;
    const mechs: Mech[] = [];
    if (ip) mechs.push(mech('IP', 'Interest Payment (active leg)', 'R(CNTRL) · Isc · (Ipac + Y(Sd, t) · Ipnr · Nt)', `= ${sf2(ipV)}`, 'Ipac ← 0 · Sd ← t'));
    if (bdm) mechs.push(mech('BDM', 'Boundary Monitoring', '0', `= 0 (no cashflow) · O(${INDEX}, t) = ${lvl(idx)}`, bdc ? 'Crossing found' : '—'));
    if (bdc) mechs.push(mech('BDC', 'Boundary Crossing', '0', `= 0 · ${lvl(idx)} < ${lvl(barrier)}`, 'Active leg ← SEL'));
    if (md) mechs.push(mech('MD', 'Maturity (active leg)', 'R(CNTRL) · Nsc · Nt', `= ${sf2(mdV)}`, 'Nt ← 0 · contract ends'));
    const comps: FamEvent['comps'] = [];
    if (ip) comps.push({ label: 'Coupon', v: ipV, tone: 'i' });
    if (md) comps.push({ label: 'Principal returned', v: mdV, tone: 'p' });
    if (bdc) switched = g.date;
    const parts: string[] = [];
    if (ip) parts.push(`The note pays a coupon of ${f0(ipV)} at ${pcs(switched && !bdc ? low : high)}.`);
    if (bdm && !bdc) parts.push(`The index is checked at ${lvl(idx)}: ${idx >= barrier ? `still above the ${lvl(barrier)} barrier` : 'below the barrier'}.`);
    if (bdc) parts.push(`The index is checked at ${lvl(idx)}, below the ${lvl(barrier)} barrier for the first time. The note switches to its second leg: from now on it pays only ${pcs(low)}.`);
    if (md) parts.push(`At maturity the ${f0(mdV)} is repaid. In all ${c.w} ${c.vb('receives', 'receive')} ${f0(coupons)} of coupons.`);
    if (!parts.length) continue;
    ev.push({ t: g.t, date: g.date, codes, comps, lineVal: idx, title: bdc ? 'Barrier crossed' : md ? 'Note matures' : ip ? 'Coupon' : 'Index checked', jump: bdc ? 'Barrier crossed' : md ? 'Maturity' : null,
      lead: parts.join(' '),
      cause: bdc
        ? 'Boundary monitoring (BDM) compares the observed index with the barrier on a schedule. The first crossing (BDC) switches the active leg and stops the monitoring.'
        : bdm ? 'Boundary monitoring (BDM) checks the observed index against the barrier every 3 months. It pays nothing; only a crossing changes anything.'
        : 'The active leg’s schedule generated this event; the note passes it through unchanged.',
      state: [{ label: 'Index', before: lvl(before), after: lvl(idx), fw: bdm ? 600 : undefined }, { label: 'Active leg', before: switched && !bdc ? `Low coupon (${pcs(low)})` : `High coupon (${pcs(high)})`, after: switched ? `Low coupon (${pcs(low)})` : `High coupon (${pcs(high)})`, fw: bdc ? 600 : undefined }],
      mech: mechs, raw: g.events });
  }
  return {
    ev, maxT: years, role: `${c.Poss} side (the investor)`, path: taxPath('BCS'), terms, scenario,
    story: `${c.W} ${c.vb('buys', 'buy')} a ${years}-year note paying ${pcs(high)}, well above a normal bond. The catch: if a stock index ever falls below ${barrier}% of its starting level, the coupon drops to ${pcs(low)} for good.`,
    note: 'A barrier note uses ACTUS type BCS (boundary-controlled switch): two legs, and a market boundary that decides which leg is active. The index path here is illustrative.',
    legend: [{ label: 'Principal', sw: PRI }, { label: 'Coupons', sw: INT }],
    stats: [
      { label: 'Coupons received', raw: coupons, fmt: f0 },
      { label: 'Barrier crossed', raw: switched ? switched.getTime() : 0, fmt: (v) => (v ? fd(new Date(v)) : 'Never'), fmtD: (v) => `${Math.round(v / 864e5)} days` },
      { label: 'Net result', raw: cum, fmt: sf0, fmtD: f0 },
      { label: 'Coupons if never crossed', raw: (A * high * years) / 100, fmt: f0 },
    ],
    line: { label: 'Index level', fmt: lvl, ref: barrier, refLabel: 'barrier' },
    sliders: [
      { k: 'amount', label: 'Amount invested', min: 10000, max: 5000000, step: 10000, fmt: f0 },
      { k: 'high', label: 'High coupon', min: 2, max: 15, step: 0.25, fmt: pcs },
      { k: 'low', label: 'Low coupon', min: 0, max: 5, step: 0.25, fmt: pcs },
      { k: 'barrier', label: 'Barrier', min: 50, max: 95, step: 1, fmt: (v) => `${v}% of start` },
      { k: 'trend', label: 'Index trend', min: -15, max: 15, step: 0.5, fmt: (v) => `${v > 0 ? '+' : ''}${v}% a year` },
      { k: 'years', label: 'Term', min: 1, max: 10, step: 1, fmt: yrs },
    ],
  };
}
