// Interest rate cap (or floor): CAPFL over a floating-rate loan. The engine
// runs the loan twice, as it is and with the rate limited, and pays the
// difference in interest at each payment date.
import { evaluate, num, parseTs, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, f0, pc, pcs, sf2, yearsSince, yrs } from '../format';
import { header, mech, pamLeg } from './kit';
import { floatingRate } from './swaps';
import { PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const REF = 'SOFR-3M';

export function capfl(t: FamTerms, c: Narr): Family {
  const cap = t.kind !== 'F';
  const N = Number(t.notional);
  const K = Number(t.strike);
  const float0 = Number(t.float0);
  const years = Number(t.years);
  const q = years * 4;
  const fl: number[] = [];
  for (let i = 0; i <= q; i++) fl.push(floatingRate(float0, i + 1));
  const loan = pamLeg('explorer-floating-loan', { notional: N, rate: fl[0], months: q * 3, cycle: 3,
    extra: { cycleOfRateReset: 'P3ML0', cycleAnchorDateOfRateReset: ts(addM(3)), marketObjectCodeOfRateReset: REF, rateSpread: '0' } });
  const terms: Terms = {
    ...header('CAPFL', 'explorer-cap', 'RPA'),
    ...(cap ? { lifeCap: String(K / 100) } : { lifeFloor: String(K / 100) }),
    contractStructure: [{ object: loan, referenceRole: 'UDL', referenceType: 'CNT' }],
  };
  const series: Record<string, number> = {};
  for (let k = 1; k < q; k++) series[ts(addM(k * 3))] = fl[k];
  const scenario = { rates: { [REF]: series } };
  const events = evaluate(terms, scenario).events;
  const ev: FamEvent[] = [];
  let total = 0;
  let paid = 0;
  let first = true;
  ev.push({ t: 0, date: addM(0), codes: ['CDD'], comps: [], lineVal: fl[0] * 100, title: `${cap ? 'Cap' : 'Floor'} starts`,
    lead: `The ${cap ? 'cap' : 'floor'} covers ${f0(N)} of floating-rate borrowing for ${yrs(years)}. The floating rate starts at ${pc(fl[0])}; the ${cap ? 'cap' : 'floor'} is at ${pcs(K)}.`,
    cause: `A ${cap ? 'cap' : 'floor'} is a contract about another contract: its terms point at a floating-rate loan, and it pays whenever that loan’s rate is ${cap ? 'above' : 'below'} the strike.`,
    state: [{ label: 'Floating rate', before: '—', after: pc(fl[0]) }, { label: 'Strike', before: '—', after: pcs(K), fw: 600 }],
    mech: [mech('CDD', 'Contract deal date (a term, not an event)', '—', 'No payoff is evaluated', '—')], raw: [] });
  events.filter((e) => e.eventType === 'IP').forEach((e, i) => {
    const date = parseTs(e.eventDate);
    const rate = fl[i];
    const payoff = num(e.payoff);
    total += payoff;
    if (payoff > 0.005) paid += 1;
    const hit = payoff > 0.005;
    ev.push({ t: yearsSince(date), date, codes: ['IP'], comps: hit ? [{ label: `${cap ? 'Cap' : 'Floor'} payout`, v: payoff, tone: 'p' }] : [], lineVal: rate * 100,
      title: hit ? `Payout ${paid}` : 'No payout', jump: hit && first ? 'First payout' : null,
      lead: hit
        ? `The loan’s rate for the quarter was ${pc(rate)}, ${cap ? 'above' : 'below'} the ${pcs(K)} ${cap ? 'cap' : 'floor'}. The ${cap ? 'cap' : 'floor'} pays the difference in interest: ${sf2(payoff)}.`
        : (cap ? rate > K / 100 : rate < K / 100)
          ? `The loan’s first rate of ${pc(rate)} was set when it started. The ${cap ? 'cap' : 'floor'} applies from the first rate reset, so nothing is paid for this quarter.`
          : `The loan’s rate for the quarter was ${pc(rate)}, ${cap ? 'below' : 'above'} the ${pcs(K)} ${cap ? 'cap' : 'floor'}. Nothing is paid.`,
      cause: `At each of the loan’s interest dates (IP), ACTUS works out the interest twice: as the loan pays it, and with the rate ${cap ? 'capped' : 'floored'} at the strike. The ${cap ? 'cap' : 'floor'} pays the absolute difference.`,
      state: [{ label: 'Floating rate', before: pc(rate), after: pc(fl[i + 1] ?? rate) }, { label: 'Paid out so far', before: f0(total - payoff), after: f0(total), fw: 600 }],
      mech: [mech('IP', `Interest Payment (${cap ? 'cap' : 'floor'})`, 'R(CNTRL) · |IP(uncapped) − IP(capped)|', `= |${pc(rate)} − ${cap ? 'min' : 'max'}(${pc(rate)}, ${pcs(K)})| · ${f0(N)} · ¼ = ${sf2(payoff)}`, '—')], raw: [e] });
    if (hit) first = false;
  });
  return {
    ev, maxT: years, role: c.narr ? `${c.Poss} side (the buyer)` : 'your side (the buyer)', path: taxPath('CAPFL'), terms, scenario,
    story: cap
      ? `${c.W} ${c.vb('has', 'have')} a ${f0(N)} floating-rate loan and ${c.vb('buys', 'buy')} a cap at ${pcs(K)}: whenever the rate goes higher, the cap pays the extra interest.`
      : `${c.W} ${c.vb('has', 'have')} ${f0(N)} lent at a floating rate and ${c.vb('buys', 'buy')} a floor at ${pcs(K)}: whenever the rate falls lower, the floor makes up the lost interest.`,
    note: `An interest rate ${cap ? 'cap' : 'floor'} uses ACTUS type CAPFL. Its payouts are worked out from a second contract, the floating-rate loan it refers to; the premium paid for it is left out here.`,
    legend: [{ label: 'Payout', sw: PRI }],
    stats: [
      { label: 'Total payouts', raw: total, fmt: f0 },
      { label: 'Quarters that paid', raw: paid, fmt: (v) => `${v} of ${q}` },
      { label: cap ? 'Highest rate' : 'Lowest rate', raw: (cap ? Math.max(...fl.slice(0, q)) : Math.min(...fl.slice(0, q))) * 100, fmt: pcs },
      { label: 'Strike', raw: K, fmt: pcs },
    ],
    line: { label: 'Floating rate for the quarter', fmt: (v) => pcs(Math.round(v * 100) / 100), ref: K, refLabel: cap ? 'cap' : 'floor' },
    sliders: [
      { k: 'notional', label: 'Amount covered', min: 1000000, max: 50000000, step: 1000000, fmt: f0 },
      { k: 'strike', label: cap ? 'Cap rate' : 'Floor rate', min: 0.5, max: 8, step: 0.25, fmt: pcs },
      { k: 'float0', label: 'Floating rate level', min: 0.5, max: 8, step: 0.25, fmt: pcs },
      { k: 'years', label: 'Term', min: 1, max: 10, step: 1, fmt: yrs },
    ],
    segs: [{ k: 'kind', label: 'Type', opts: [['C', 'Cap: limits the rate'], ['F', 'Floor: guarantees a rate']] }],
  };
}
