// Savings account: UMP with monthly deposits as observed principal
// increases (PI), quarterly interest capitalisation (IPCI) and a
// termination (TD) that pays out the balance.
import { evaluate, num, parseTs, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addD, addM, f0, f2, pcs, sf2, yearsSince, yrs } from '../format';
import { INT, PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

export function ump(t: FamTerms, c: Narr): Family {
  const open = Number(t.open);
  const monthly = Number(t.monthly);
  const rate = Number(t.rate);
  const years = Number(t.years);
  const n = years * 12;
  const start = addM(0);
  const end = addM(n);
  const base: Terms = {
    contractType: 'UMP',
    contractID: 'explorer-savings',
    contractRole: 'RPA',
    currency: 'USD',
    dayCountConvention: '30E360',
    contractDealDate: ts(start),
    statusDate: ts(addD(start, -1)),
    initialExchangeDate: ts(start),
    notionalPrincipal: String(open),
    nominalInterestRate: String(rate / 100),
    cycleOfInterestPayment: 'P3ML0',
    cycleAnchorDateOfInterestPayment: ts(addM(3)),
    terminationDate: ts(end),
    priceAtTerminationDate: '0',
  };
  const observedEvents = [];
  if (monthly > 0) for (let k = 1; k < n; k++) observedEvents.push({ eventType: 'PI', time: ts(addM(k)), payoff: String(monthly) });
  const scenario = { observedEvents };
  // The payout price of the account is its balance on the closing day:
  // evaluate once to read it, then close at that price.
  const probe = evaluate(base, scenario).events;
  const beforeClose = probe.filter((e) => e.eventType !== 'TD');
  const closing = beforeClose.length ? num(beforeClose[beforeClose.length - 1].notionalPrincipal) : open;
  const terms = { ...base, priceAtTerminationDate: String(closing) };
  const events = evaluate(terms, scenario).events;

  const ev: FamEvent[] = [];
  let bal = 0;
  let acc = 0;
  let dep = 0;
  let intr = 0;
  let first = true;
  let deposits = 0;
  for (const e of events) {
    const date = parseTs(e.eventDate);
    const tt = yearsSince(date);
    const nt = num(e.notionalPrincipal);
    const payoff = num(e.payoff);
    if (e.eventType === 'IED') {
      bal = nt;
      dep += open;
      ev.push({ t: 0, date, codes: ['IED'], comps: [{ label: 'Opening deposit', v: payoff, tone: 'p' }], lineVal: bal, title: 'Account opened',
        lead: `${c.W} ${c.vb('deposits', 'deposit')} ${f0(open)}. The bank now owes this money back, and interest accrues at ${pcs(rate)} a year.`,
        cause: 'The initial exchange (IED) starts the contract. A UMP contract has no maturity date: it runs until someone closes it.',
        state: [{ label: 'Balance', before: '$0.00', after: f2(bal), fw: 600 }, { label: 'Accrued interest', before: '$0.00', after: '$0.00' }],
        mech: [{ code: 'IED', name: 'Initial Exchange', pof: 'R(CNTRL) · (−1) · NT', calc: `= 1 · (−1) · ${f2(open)} = ${sf2(payoff)} for the saver`, stf: 'Nt ← NT · Ipnr ← IPNR · Ipac ← 0 · Sd ← t' }], raw: [e] });
    } else if (e.eventType === 'PI') {
      const b = bal;
      const accB = acc;
      bal = nt;
      dep += -payoff;
      deposits += 1;
      ev.push({ t: tt, date, codes: ['PI'], comps: [{ label: 'Monthly deposit', v: payoff, tone: 'p' }], lineVal: bal, title: `Deposit ${deposits}`,
        lead: `${c.W} ${c.vb('adds', 'add')} ${f0(-payoff)}. The balance is now ${f0(bal)}, plus ${f2(num(e.accruedInterest))} of interest earned but not yet credited.`,
        cause: 'Deposits into a UMP contract are unscheduled: the saver decides when and how much. ACTUS records each one as an observed principal increase (PI) that changes the notional.',
        state: [{ label: 'Balance', before: f2(b), after: f2(bal), fw: 600 }, { label: 'Accrued interest', before: f2(accB), after: f2(num(e.accruedInterest)) }],
        mech: [{ code: 'PI', name: 'Principal Increase (deposit)', pof: 'R(CNTRL) · (−1) · O(PI, t)', calc: `= 1 · (−1) · ${f2(-payoff)} = ${sf2(payoff)}`, stf: 'Ipac ← Ipac + Y(Sd, t) · Ipnr · Nt · Nt ← Nt + O(PI, t) · Sd ← t' }], raw: [e] });
      acc = num(e.accruedInterest);
    } else if (e.eventType === 'IPCI') {
      const b2 = bal;
      const cp = nt - b2;
      bal = nt;
      intr += cp;
      acc = 0;
      ev.push({ t: tt + 0.001, date, codes: ['IPCI'], comps: [], lineVal: bal, title: 'Interest credited', jump: first ? 'First interest credited' : null,
        lead: `The bank adds ${f2(cp)} of interest to the balance. No money moves: the interest becomes part of the savings and starts earning interest itself.`,
        cause: 'The interest capitalisation schedule (every 3 months) moves accrued interest into the notional. Compounding is a state transition, not a payment.',
        state: [{ label: 'Balance', before: f2(b2), after: f2(bal), fw: 600 }, { label: 'Accrued interest', before: f2(cp), after: '$0.00', fw: 600 }],
        mech: [{ code: 'IPCI', name: 'Interest Capitalisation', pof: '0', calc: '= 0 (no cashflow)', stf: 'Nt ← Nt + Ipac + Y(Sd, t) · Ipnr · Nt · Ipac ← 0' }], raw: [e] });
      first = false;
    } else if (e.eventType === 'TD') {
      const tail = payoff - closing;
      intr += tail;
      ev.push({ t: tt, date, codes: ['TD'], comps: [{ label: 'Balance paid out', v: closing, tone: 'p' }, { label: 'Interest since last credit', v: tail, tone: 'i' }], lineVal: 0, title: 'Account closed', jump: 'Account closed',
        lead: `After ${yrs(years)} ${c.w} ${c.vb('closes', 'close')} the account and ${c.vb('receives', 'receive')} ${f0(payoff)}: ${f0(dep)} deposited plus ${f0(intr)} of interest.`,
        cause: `Closing the account is a termination event (TD), paid at the balance on the day plus the interest accrued since the last credit. This view stops at year ${years}; a real UMP contract carries on until it is closed.`,
        state: [{ label: 'Balance', before: f2(bal), after: '$0.00', fw: 600 }, { label: 'Accrued interest', before: f2(tail), after: '$0.00' }],
        mech: [{ code: 'TD', name: 'Termination', pof: 'R(CNTRL) · (PTD + Ipac + Y(Sd, t) · Ipnr · Nt)', calc: `= ${f2(closing)} + ${f2(tail)} = ${sf2(payoff)}`, stf: 'Nt ← 0 · Ipac ← 0' }], raw: [e] });
      bal = 0;
    }
  }
  return {
    ev, maxT: years, role: `${c.Poss} side`, path: taxPath('UMP'), terms, scenario,
    story: c.narr
      ? `Maya opens a savings account with ${f0(open)} and adds ${f0(monthly)} every month. The bank pays ${pcs(rate)} a year, credited every quarter.`
      : `You open a savings account with ${f0(open)} and add ${f0(monthly)} every month. The bank pays ${pcs(rate)} a year, credited every quarter.`,
    note: 'Savings accounts use ACTUS type UMP (undefined maturity profile). Money goes in and out when the saver chooses, and interest is added to the balance on a schedule.',
    legend: [{ label: 'Deposits and payout', sw: PRI }, { label: 'Interest', sw: INT }],
    stats: [
      { label: 'Total deposited', raw: dep, fmt: f0 },
      { label: 'Interest earned', raw: intr, fmt: f0 },
      { label: 'Paid out at close', raw: dep + intr, fmt: f0 },
      { label: 'Interest share of payout', raw: (intr / (dep + intr || 1)) * 100, fmt: (v) => `${v.toFixed(1)}%` },
    ],
    line: { label: 'Balance', fmt: f0 },
    sliders: [
      { k: 'open', label: 'Opening deposit', min: 500, max: 50000, step: 500, fmt: f0 },
      { k: 'monthly', label: 'Monthly deposit', min: 0, max: 3000, step: 50, fmt: f0 },
      { k: 'rate', label: 'Interest rate', min: 0.25, max: 8, step: 0.05, fmt: pcs },
      { k: 'years', label: 'Years shown', min: 1, max: 15, step: 1, fmt: yrs },
    ],
  };
}
