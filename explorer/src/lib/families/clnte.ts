// Credit-linked note: CLNTE. The investor buys a note that pays a high
// coupon because the investor carries the credit risk of a named borrower.
// A default on that borrower ends the note (XD); a month later it repays
// only the recovered share of the principal (STD), and the accrued coupon
// is lost.
import { evaluate, num, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addD, addM, f0, f2, pcs, sf0, sf2, yrs } from '../format';
import { byDate, header, mech, pamLeg, pick } from './kit';
import { INT, PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const REF_ID = 'borealis-steel';

export function clnte(t: FamTerms, c: Narr): Family {
  const A = Number(t.amount);
  const coupon = Number(t.coupon);
  const years = Number(t.years);
  const rec = Number(t.rec);
  const d = Math.min(Number(t.def), years);
  const terms: Terms = {
    ...header('CLNTE', 'explorer-cln', 'RPA'),
    coverageOfCreditEnhancement: String(1 - rec / 100),
    creditEventTypeCovered: 'DF',
    settlementPeriod: 'P1ML0',
    contractStructure: [
      { object: pamLeg('linked-note', { notional: A, rate: coupon / 100, months: years * 12, cycle: 6 }), referenceRole: 'UDL', referenceType: 'CNT' },
      { object: { contractIdentifier: REF_ID }, referenceRole: 'COVE', referenceType: 'CID' },
    ],
  };
  const defaultDate = d > 0 ? addD(addM((d * 4 - 1) * 3), 20) : null;
  const scenario = defaultDate ? { creditEvents: [{ time: ts(defaultDate), performance: 'DF', contractId: REF_ID }] } : undefined;
  const events = evaluate(terms, scenario).events;
  const ev: FamEvent[] = [];
  let coupons = 0;
  let cum = 0;
  let back = 0;
  let k = 0;
  for (const g of byDate(events)) {
    const e = g.events[0];
    const codes = g.events.map((x) => x.eventType);
    const payoff = g.events.reduce((a, x) => a + num(x.payoff), 0);
    cum += payoff;
    if (pick(g.events, 'IED')) {
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Note bought', v: payoff, tone: 'p' }], lineVal: cum, title: 'Note bought',
        lead: `${c.W} ${c.vb('invests', 'invest')} ${f0(A)} in a note paying ${pcs(coupon)} a year. The extra yield is payment for taking on the risk that Borealis Steel defaults.`,
        cause: 'A credit-linked note is a bond with protection sold inside it: the holder is paid like a bondholder, and loses like the seller of a credit default swap if the reference borrower defaults.',
        state: [{ label: 'Principal at risk', before: '$0', after: f0(A), fw: 600 }, { label: 'Borealis Steel', before: '—', after: 'Performing' }],
        mech: [mech('IED', 'Initial Exchange (note)', 'R(CNTRL) · (−1) · NT', `= −1 · ${f0(A)} = ${sf2(payoff)}`, 'Nt ← NT · Sd ← t')], raw: g.events });
    } else if (pick(g.events, 'XD')) {
      ev.push({ t: g.t, date: g.date, codes, comps: [], lineVal: cum, title: 'Borealis Steel defaults', jump: 'Default',
        lead: `Borealis Steel defaults. The note stops: no more coupons, and the ${f2(num(e.accruedInterest))} of coupon accrued since the last payment is lost. Only the recovered ${rec}% of the principal will come back.`,
        cause: 'A credit event on the reference borrower (default, DF) is observed. The note’s remaining schedule is dropped at the exercise date (XD).',
        state: [{ label: 'Borealis Steel', before: 'Performing', after: 'Default', fw: 600 }, { label: 'Coupon accrued', before: f2(num(e.accruedInterest)), after: 'forfeited' }],
        mech: [mech('XD', 'Exercise (credit event observed)', '0', '= 0 (no cashflow)', 'Note schedule ends · Ipac forfeited')], raw: g.events });
    } else if (pick(g.events, 'STD') || pick(g.events, 'MD')) {
      const ip = pick(g.events, 'IP');
      const ipV = ip ? num(ip.payoff) : 0;
      const pV = payoff - ipV;
      coupons += ipV;
      back = pV;
      const std = !!pick(g.events, 'STD');
      ev.push({ t: g.t, date: g.date, codes, comps: [...(ip ? [{ label: 'Coupon', v: ipV, tone: 'i' as const }] : []), { label: 'Principal repaid', v: pV, tone: 'p' }], lineVal: cum, title: std ? 'Recovery paid' : 'Note repaid', jump: std ? 'Recovery' : 'Maturity',
        lead: std
          ? `${c.W} ${c.vb('gets', 'get')} back ${f0(pV)} of the ${f0(A)}: the ${rec}% recovered. With ${f0(coupons)} of coupons, the net result is ${sf0(cum)}.`
          : `Borealis Steel never defaulted, so the note repays the full ${f0(pV)}${ip ? ` with the last coupon of ${f2(ipV)}` : ''}. The extra yield was earned: ${f0(coupons)} of coupons in all.`,
        cause: std
          ? 'Settlement (STD), a month after the default, repays the share of the principal that was not lost. The note then ends.'
          : 'At maturity (MD) the note repays its principal, as an ordinary bond would.',
        state: [{ label: 'Principal at risk', before: f0(A), after: '$0', fw: 600 }],
        mech: [...(ip ? [mech('IP', 'Interest Payment', 'Isc · (Ipac + Y(Sd, t) · Ipnr · Nt)', `= ${sf2(ipV)}`, 'Ipac ← 0')] : []),
          std ? mech('STD', 'Settlement', 'R(CNTRL) · (1 − CECV) · Nt', `= (1 − ${(1 - rec / 100).toFixed(2)}) · ${f0(A)} = ${sf2(pV)}`, 'Nt ← 0 · contract ends') : mech('MD', 'Maturity', 'R(CNTRL) · Nsc · Nt', `= ${sf2(pV)}`, 'Nt ← 0 · contract ends')], raw: g.events });
    } else if (pick(g.events, 'IP')) {
      k += 1;
      coupons += payoff;
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Coupon', v: payoff, tone: 'i' }], lineVal: cum, title: `Coupon ${k}`, jump: k === 1 ? 'First coupon' : null,
        lead: `The note pays its half-yearly coupon of ${f2(payoff)}. Coupons so far: ${f0(coupons)}. Borealis Steel is still paying its debts.`,
        cause: 'The note’s coupon schedule (every 6 months) generated an interest payment (IP). While the reference borrower performs, the note behaves like an ordinary bond.',
        state: [{ label: 'Coupons received', before: f0(coupons - payoff), after: f0(coupons), fw: 600 }, { label: 'Borealis Steel', before: 'Performing', after: 'Performing' }],
        mech: [mech('IP', 'Interest Payment', 'Isc · (Ipac + Y(Sd, t) · Ipnr · Nt)', `= ${sf2(payoff)}`, 'Ipac ← 0 · Sd ← t')], raw: g.events });
    }
  }
  return {
    ev, maxT: Math.max(years, ...ev.map((x) => x.t)), role: `${c.Poss} side (the investor)`, path: taxPath('CLNTE'), terms, scenario,
    story: `${c.W} ${c.vb('buys', 'buy')} a ${years}-year credit-linked note for ${f0(A)}. It pays ${pcs(coupon)} a year, but if Borealis Steel defaults the note stops and repays only what is recovered.`,
    note: 'A credit-linked note uses ACTUS type CLNTE: a bond whose holder sells credit protection on a named borrower, so its repayment depends on that borrower’s performance.',
    legend: [{ label: 'Principal', sw: PRI }, { label: 'Coupons', sw: INT }],
    stats: [
      { label: 'Coupons received', raw: coupons, fmt: f0 },
      { label: 'Principal returned', raw: back, fmt: f0 },
      { label: 'Net result', raw: cum, fmt: sf0, fmtD: f0 },
      { label: 'Coupon rate', raw: coupon, fmt: pcs },
    ],
    line: { label: 'Cumulative net cashflow', fmt: sf0 },
    sliders: [
      { k: 'amount', label: 'Amount invested', min: 10000, max: 5000000, step: 10000, fmt: f0 },
      { k: 'coupon', label: 'Coupon rate', min: 1, max: 15, step: 0.25, fmt: pcs },
      { k: 'years', label: 'Term', min: 1, max: 10, step: 1, fmt: yrs },
      { k: 'def', label: 'Borrower defaults', min: 0, max: years, step: 1, fmt: (v) => (v ? `In year ${Math.min(v, years)}` : 'Never') },
      { k: 'rec', label: 'Expected recovery', min: 0, max: 90, step: 5, fmt: (v) => `${v}%` },
    ],
  };
}
