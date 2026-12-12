// Cash: CSH has no schedule of its own. Its events are analysis dates (AD)
// supplied from outside, here month-end statements, at which the engine
// reports the position: the balance, and nothing else.
import { evaluate, num, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addD, addM, f0, f2 } from '../format';
import { byDate, header, mech } from './kit';
import { TXT, type FamEvent, type FamTerms, type Family, type Narr } from './types';

export function csh(t: FamTerms, c: Narr): Family {
  const A = Number(t.amount);
  const months = Number(t.months);
  const terms: Terms = { ...header('CSH', 'explorer-cash', 'RPA'), notionalPrincipal: String(A) };
  delete terms.contractDealDate;
  const observedEvents = [];
  for (let k = 1; k <= months; k++) observedEvents.push({ eventType: 'AD', time: ts(addD(addM(k), -1)), payoff: '0' });
  const scenario = { observedEvents };
  const events = evaluate(terms, scenario).events;
  const ev: FamEvent[] = byDate(events).map((g, i) => {
    const e = g.events[0];
    const bal = num(e.notionalPrincipal);
    return {
      t: g.t, date: g.date, codes: ['AD'], comps: [], lineVal: bal, title: `Statement ${i + 1}`, jump: i === 0 ? 'First statement' : null,
      lead: i === 0
        ? `The first month-end statement shows ${f2(bal)}. Cash has no payments, no interest and no end date: nothing in the contract changes it.`
        : `Another month ends and the balance is still ${f2(bal)}. Holding cash earns nothing here; its value only changes if money is paid in or out.`,
      cause: 'An analysis date (AD) is a moment someone asks what the contract is worth. It comes from outside the terms, pays nothing and changes no state except the status date.',
      state: [{ label: 'Balance', before: f2(bal), after: f2(bal), fw: 600 }],
      mech: [mech('AD', 'Analysis Date', '0', '= 0 (no cashflow)', 'Sd ← t')], raw: g.events,
    };
  });
  return {
    ev, maxT: months / 12 + 0.02, role: `${c.Poss} side`, path: taxPath('CSH'), terms, scenario,
    story: `${c.W} ${c.vb('keeps', 'keep')} ${f0(A)} in cash. ${c.Poss} bank sends a statement at the end of every month for ${months} months.`,
    note: 'Cash uses ACTUS type CSH, the simplest contract type: a balance with no schedule. Its only events are analysis dates supplied from outside.',
    legend: [{ label: 'No cashflows', sw: TXT }],
    stats: [
      { label: 'Balance', raw: A, fmt: f0 },
      { label: 'Statements', raw: ev.length, fmt: (v) => String(v) },
      { label: 'Interest earned', raw: 0, fmt: f0 },
      { label: 'Payments in or out', raw: 0, fmt: (v) => String(v) },
    ],
    line: { label: 'Balance', fmt: f0 },
    sliders: [
      { k: 'amount', label: 'Cash held', min: 1000, max: 1000000, step: 1000, fmt: f0 },
      { k: 'months', label: 'Statements', min: 1, max: 36, step: 1, fmt: (v) => `${v} months` },
    ],
  };
}
