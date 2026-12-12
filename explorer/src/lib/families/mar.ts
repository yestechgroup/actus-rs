// Margining: MAR over a derivatives position. The position's value is
// observed every month; whenever it has moved by at least the minimum
// transfer amount since the last call, collateral moves (MR) to cover the
// change, and at the end the balance is returned (MD).
import { evaluate, num, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addD, addM, f0, sf0, sf2 } from '../format';
import { byDate, header, marketPath, mech } from './kit';
import { PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const POSITION = 'NW-SB-SWAPS';

export function mar(t: FamTerms, c: Narr): Family {
  const im = Number(t.im);
  const V0 = Number(t.exposure);
  const vol = Number(t.vol);
  const mta = Number(t.mta);
  const months = Number(t.months);
  const start = addM(0);
  const end = addD(addM(months), -1);
  const terms: Terms = {
    ...header('MAR', 'explorer-margin', 'RPA'),
    notionalPrincipal: String(im),
    initialExchangeDate: ts(start),
    coverageOfCreditEnhancement: '1',
    boundaryValue: String(mta),
    boundaryMonitoringAnchorDate: ts(addM(1)),
    boundaryMonitoringCycle: 'P1ML0',
    maturityDate: ts(end),
    contractStructure: [{ object: { ...header('COM', 'covered-position', 'RPA'), marketObjectCode: POSITION, quantity: '1' }, referenceRole: 'COVE', referenceType: 'CNT' }],
  };
  // The value of the position to the secured party, month by month.
  const value = (k: number) => V0 * (1 + (vol / 100) * 3 * (marketPath(1, 0, k / 12, 0.8) - 1) / 0.06);
  const series: Record<string, number> = { [ts(start)]: V0 };
  for (let k = 1; k < months; k++) series[ts(addM(k))] = value(k);
  const scenario = { unitPrices: { [POSITION]: series } };
  const events = evaluate(terms, scenario).events;
  const ev: FamEvent[] = [];
  let held = 0;
  let calls = 0;
  let largest = 0;
  let peak = 0;
  // The engine's reference value is the first monthly observation.
  let ref = series[ts(addM(1))] ?? V0;
  for (const g of byDate(events)) {
    const e = g.events[0];
    const payoff = num(e.payoff);
    const before = held;
    held = num(e.notionalPrincipal);
    peak = Math.max(peak, held);
    const v = series[e.eventDate.slice(0, 19)] ?? ref;
    if (e.eventType === 'MR' && g.t === 0) {
      ev.push({ t: g.t, date: g.date, codes: ['MR'], comps: [{ label: 'Initial margin received', v: payoff, tone: 'p' }], lineVal: held, title: 'Initial margin',
        lead: `Southbank posts ${f0(payoff)} of initial margin. The position is worth ${f0(V0)} to ${c.w}; from now on its value is checked every month.`,
        cause: 'The margin agreement starts with an initial margin (MR at the initial exchange date): a buffer against moves before the next check.',
        state: [{ label: 'Collateral held', before: '$0', after: f0(held), fw: 600 }, { label: 'Position value', before: '—', after: f0(V0) }],
        mech: [mech('MR', 'Margin (initial)', 'R(CNTRL) · NT', `= ${sf2(payoff)}`, 'Collateral ← IM')], raw: g.events });
    } else if (e.eventType === 'MR') {
      calls += 1;
      largest = Math.max(largest, Math.abs(payoff));
      ev.push({ t: g.t, date: g.date, codes: ['MR'], comps: [{ label: payoff >= 0 ? 'Margin received' : 'Margin returned', v: payoff, tone: 'p' }], lineVal: held, title: `Margin call ${calls}`, jump: calls === 1 ? 'First call' : null,
        lead: `The position is now worth ${f0(v)} to ${c.w}, ${v >= ref ? 'up' : 'down'} ${f0(Math.abs(v - ref))} since the reference valuation. ${payoff >= 0 ? `Southbank pays ${f0(payoff)} of margin to ${c.w}.` : `${c.W} ${c.vb('pays', 'pay')} ${f0(-payoff)} of margin back to Southbank.`} ${held >= 0 ? `${c.W} now ${c.vb('holds', 'hold')} ${f0(held)} of collateral.` : `The balance has turned: Southbank now holds ${f0(-held)} posted by ${c.w}.`}`,
        cause: `The monthly valuation found the position had moved by at least the ${f0(mta)} minimum transfer amount since the reference valuation, so a variation margin payment (MR) covers the move and the reference resets.`,
        state: [{ label: 'Position value (observed)', before: f0(ref), after: f0(v), fw: 600 }, { label: 'Collateral held', before: f0(before), after: f0(held), fw: 600 }],
        mech: [mech('MR', 'Margin (variation)', 'R(CNTRL) · CECV · (V(t) − Vref)', `= 1 · (${f0(v)} − ${f0(ref)}) = ${sf2(payoff)}`, 'Vref ← V(t) · collateral updated')], raw: g.events });
      ref = v;
    } else if (e.eventType === 'MD') {
      ev.push({ t: g.t, date: g.date, codes: ['MD'], comps: [{ label: 'Collateral returned', v: payoff, tone: 'p' }], lineVal: 0, title: 'Agreement ends', jump: 'Agreement ends',
        lead: `The position closes and the collateral goes back: ${payoff <= 0 ? `${c.w} ${c.vb('returns', 'return')} the ${f0(-payoff)} still held` : `Southbank returns the ${f0(payoff)} ${c.w} had posted`}. Over ${months} months there were ${calls} margin calls.`,
        cause: 'At maturity (MD) the margin agreement ends and the collateral balance goes back to the party that posted it.',
        state: [{ label: 'Collateral held', before: f0(before), after: '$0', fw: 600 }],
        mech: [mech('MD', 'Maturity', 'R(CNTRL) · (−collateral)', `= ${sf2(payoff)}`, 'Contract ends')], raw: g.events });
    }
  }
  return {
    ev, maxT: months / 12 + 0.02, role: c.narr ? `${c.Poss} side (the secured party)` : 'your side (the secured party)', path: taxPath('MAR'), terms, scenario,
    story: `${c.W} ${c.vb('has', 'have')} derivatives with Southbank worth ${f0(V0)} to ${c.w}. To guard against Southbank failing, Southbank posts collateral, topped up or returned every month as the value moves.`,
    note: 'Margining uses ACTUS type MAR. Its payments follow the observed value of the contracts it covers, so the position value here is an illustrative path.',
    legend: [{ label: 'Collateral', sw: PRI }],
    stats: [
      { label: 'Initial margin', raw: im, fmt: f0 },
      { label: 'Variation margin calls', raw: calls, fmt: (v) => String(v) },
      { label: 'Largest call', raw: largest, fmt: f0 },
      { label: 'Most collateral held', raw: peak, fmt: f0 },
    ],
    line: { label: 'Collateral held', fmt: sf0 },
    sliders: [
      { k: 'im', label: 'Initial margin', min: 0, max: 2000000, step: 50000, fmt: f0 },
      { k: 'exposure', label: 'Position value', min: 1000000, max: 100000000, step: 1000000, fmt: f0 },
      { k: 'vol', label: 'Monthly swings', min: 0.5, max: 10, step: 0.5, fmt: (v) => `about ${v}%` },
      { k: 'mta', label: 'Minimum transfer', min: 10000, max: 1000000, step: 10000, fmt: f0 },
      { k: 'months', label: 'Length', min: 3, max: 36, step: 1, fmt: (v) => `${v} months` },
    ],
  };
}
