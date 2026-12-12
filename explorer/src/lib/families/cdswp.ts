// Credit default swap: CDSWP, from the protection buyer's side. A fixed
// quarterly premium (FP) is paid while a named borrower keeps paying; a
// default on its bond is an observed credit event, after which the swap
// fixes the payout (XD) and settles it a month later (STD), net of the
// premium accrued since the last payment.
import { evaluate, num, parseTs, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addD, addM, f0, f2, sf0, sf2, yearsSince, yrs } from '../format';
import { header, mech, pamLeg, termMech } from './kit';
import { INT, PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const REF_ID = 'borealis-bond';

export function cdswp(t: FamTerms, c: Narr): Family {
  const N = Number(t.notional);
  const bps = Number(t.spread);
  const years = Number(t.years);
  const rec = Number(t.rec);
  const d = Math.min(Number(t.def), years);
  const q = years * 4;
  const premium = (N * bps) / 10000 / 4;
  const terms: Terms = {
    ...header('CDSWP', 'explorer-cds', 'BUY'),
    maturityDate: ts(addM(q * 3)),
    notionalPrincipal: String(N),
    coverageOfCreditEnhancement: String(1 - rec / 100),
    creditEventTypeCovered: 'DF',
    feeBasis: 'A',
    feeRate: String(premium),
    cycleOfFee: 'P3ML0',
    cycleAnchorDateOfFee: ts(addM(3)),
    settlementPeriod: 'P1ML0',
    contractStructure: [{ object: pamLeg(REF_ID, { notional: 100000000, rate: 0.055, months: q * 3 + 12, cycle: 6 }), referenceRole: 'COVE', referenceType: 'CNT' }],
  };
  const defaultDate = d > 0 ? addD(addM((d * 4 - 1) * 3), 20) : null;
  const scenario = defaultDate ? { creditEvents: [{ time: ts(defaultDate), performance: 'DF', contractId: REF_ID }] } : undefined;
  const events = evaluate(terms, scenario).events;
  const protection = N * (1 - rec / 100);
  const ev: FamEvent[] = [{ t: 0, date: addM(0), codes: ['CDD'], comps: [], lineVal: 0, title: 'Protection bought',
    lead: `${c.W} ${c.vb('buys', 'buy')} ${yrs(years)} of protection on ${f0(N)} of Borealis Steel’s bonds, at ${bps} basis points a year: ${f0(premium)} a quarter.`,
    cause: 'A credit default swap points at a reference borrower, here a Borealis Steel bond. Its payout depends on that borrower’s performance, not on anything the two parties do.',
    state: [{ label: 'Borealis Steel', before: '—', after: 'Performing', fw: 600 }, { label: 'Protection', before: '—', after: f0(protection) }],
    mech: [termMech('CDD', 'Contract deal date')], raw: [] }];
  let fees = 0;
  let cum = 0;
  let payout = 0;
  let k = 0;
  for (const e of events) {
    const date = parseTs(e.eventDate);
    const tt = yearsSince(date);
    const payoff = num(e.payoff);
    if (e.eventType === 'FP') {
      k += 1;
      fees -= payoff;
      cum += payoff;
      ev.push({ t: tt, date, codes: ['FP'], comps: [{ label: 'Premium paid', v: payoff, tone: 'i' }], lineVal: cum, title: `Premium ${k}`, jump: k === 1 ? 'First premium' : null,
        lead: `${c.W} ${c.vb('pays', 'pay')} the quarterly premium of ${f0(-payoff)}. Premiums so far: ${f0(fees)}. Borealis Steel is still paying its bonds.`,
        cause: 'The premium schedule (every 3 months) generated a fee payment (FP): the price of the protection, paid while nothing has gone wrong.',
        state: [{ label: 'Borealis Steel', before: 'Performing', after: 'Performing' }, { label: 'Premiums paid', before: f0(fees + payoff), after: f0(fees), fw: 600 }],
        mech: [mech('FP', 'Fee Payment (premium)', '−R(CNTRL) · FER', `= −1 · ${f2(premium)} = ${sf2(payoff)}`, 'Feac ← 0 · Sd ← t')], raw: [e] });
    } else if (e.eventType === 'XD') {
      ev.push({ t: tt, date, codes: ['XD'], comps: [], lineVal: cum, title: 'Borealis Steel defaults', jump: 'Default',
        lead: `Borealis Steel misses a payment on its bonds. The swap is triggered: the protection seller now owes ${c.w} ${f0(protection)}, the ${100 - rec}% of the notional not expected to be recovered.`,
        cause: 'A credit event on the reference bond moves its performance to default (DF). The swap observes it and fixes the payout at the exercise date (XD).',
        state: [{ label: 'Borealis Steel', before: 'Performing', after: 'Default', fw: 600 }, { label: 'Payout owed', before: '$0', after: f0(protection), fw: 600 }],
        mech: [mech('XD', 'Exercise (credit event observed)', '0', '= 0 (no cashflow)', `Xa ← CECV · NT = ${(1 - rec / 100).toFixed(2)} · ${f0(N)}`)], raw: [e] });
    } else if (e.eventType === 'STD') {
      payout = payoff;
      cum += payoff;
      ev.push({ t: tt, date, codes: ['STD'], comps: [{ label: 'Protection payout', v: payoff, tone: 'p' }], lineVal: cum, title: 'Payout', jump: 'Payout',
        lead: `${c.W} ${c.vb('receives', 'receive')} ${f0(payoff)}: the ${f0(protection)} owed, less ${f2(protection - payoff)} of premium accrued since the last payment. Against ${f0(fees)} of premiums, the net result is ${sf0(cum)}.`,
        cause: 'Settlement (STD), a month after the default, pays the protection less the premium accrued to the default. The swap then ends.',
        state: [{ label: 'Payout owed', before: f0(protection), after: '$0', fw: 600 }],
        mech: [mech('STD', 'Settlement', 'R(CNTRL) · (Xa − Feac)', `= ${f0(protection)} − ${f2(protection - payoff)} = ${sf2(payoff)}`, 'Xa ← 0 · contract ends')], raw: [e] });
    } else if (e.eventType === 'MD') {
      ev.push({ t: tt + 0.001, date, codes: ['MD'], comps: [], lineVal: cum, title: 'Protection expires', jump: 'Expiry',
        lead: `Borealis Steel paid every coupon. The swap expires having paid nothing: the ${f0(fees)} of premiums bought ${yrs(years)} of certainty.`,
        cause: 'At maturity (MD) the protection ends. No credit event occurred, so nothing was paid out.',
        state: [{ label: 'Borealis Steel', before: 'Performing', after: 'Performing' }],
        mech: [mech('MD', 'Maturity', '0', '= 0 (no cashflow)', 'Contract ends')], raw: [e] });
    }
  }
  ev.sort((a, b) => a.t - b.t);
  return {
    ev, maxT: Math.max(years, ...ev.map((x) => x.t)), role: c.narr ? `${c.Poss} side (protection buyer)` : 'your side (protection buyer)', path: taxPath('CDSWP'), terms, scenario,
    story: `${c.W} ${c.vb('holds', 'hold')} ${f0(N)} of bonds issued by Borealis Steel and ${c.vb('buys', 'buy')} protection against a default from Meridian Insurance, paying ${bps} basis points a year.`,
    note: 'A credit default swap uses ACTUS type CDSWP. It reuses the guarantee machinery: a premium schedule, and a payout triggered by the performance of a reference contract.',
    legend: [{ label: 'Payout', sw: PRI }, { label: 'Premiums', sw: INT }],
    stats: [
      { label: 'Premiums paid', raw: fees, fmt: f0 },
      { label: 'Protection payout', raw: payout, fmt: f0 },
      { label: 'Net result', raw: cum, fmt: sf0, fmtD: f0 },
      { label: 'Premium a year', raw: premium * 4, fmt: f0 },
    ],
    line: { label: 'Cumulative net cashflow from the swap', fmt: sf0 },
    sliders: [
      { k: 'notional', label: 'Bonds protected', min: 1000000, max: 100000000, step: 1000000, fmt: f0 },
      { k: 'spread', label: 'Premium', min: 10, max: 1000, step: 5, fmt: (v) => `${v} bp a year` },
      { k: 'years', label: 'Term', min: 1, max: 10, step: 1, fmt: yrs },
      { k: 'def', label: 'Borrower defaults', min: 0, max: years, step: 1, fmt: (v) => (v ? `In year ${Math.min(v, years)}` : 'Never') },
      { k: 'rec', label: 'Expected recovery', min: 0, max: 90, step: 5, fmt: (v) => `${v}%` },
    ],
  };
}
