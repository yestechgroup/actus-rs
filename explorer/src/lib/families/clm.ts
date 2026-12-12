// Call money: CLM with no maturity date. Interest is added to the loan
// every month (IPCI) until the lender calls it back; the call is an
// observed exercise notice (XD), and repayment follows after the notice
// period (STD) with the interest accrued to the notice.
import { evaluate, num, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addD, addM, f0, f2, pc, pcs, sf2 } from '../format';
import { byDate, header, mech, pick, START } from './kit';
import { INT, PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

export function clm(t: FamTerms, c: Narr): Family {
  const A = Number(t.amount);
  const rate = Number(t.rate);
  const months = Number(t.months);
  const notice = Number(t.notice);
  const terms: Terms = {
    ...header('CLM', 'explorer-call-money', 'RPA'),
    dayCountConvention: '30E360',
    initialExchangeDate: ts(START()),
    notionalPrincipal: String(A),
    nominalInterestRate: String(rate / 100),
    cycleOfInterestPayment: 'P1ML0',
    cycleAnchorDateOfInterestPayment: ts(addM(1)),
    xDayNotice: `P${notice}D`,
  };
  const callDate = addD(addM(months), 14);
  const scenario = { observedEvents: [{ eventType: 'XD', time: ts(callDate), payoff: '0' }] };
  const events = evaluate(terms, scenario).events;
  const borrower = 'Meridian Bank';
  const ev: FamEvent[] = [];
  let bal = 0;
  let k = 0;
  let interest = 0;
  let repaid = 0;
  for (const g of byDate(events)) {
    const e0 = g.events[0];
    const codes = g.events.map((e) => e.eventType);
    if (pick(g.events, 'IED')) {
      bal = num(e0.notionalPrincipal);
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Money lent', v: num(e0.payoff), tone: 'p' }], lineVal: bal, title: 'Money lent on call',
        lead: `${c.W} ${c.vb('lends', 'lend')} ${f0(A)} to ${borrower} at ${pcs(rate)}, with no end date. Either side can end it with ${notice} days’ notice.`,
        cause: 'The initial exchange date (IED) is when the money changes hands. Call money has no maturity date: the schedule rolls on until someone calls the loan back.',
        state: [{ label: 'Amount owed', before: '$0.00', after: f2(bal), fw: 600 }, { label: 'Interest rate', before: '—', after: pc(rate / 100) }],
        mech: [mech('IED', 'Initial Exchange', 'R(CNTRL) · (−1) · NT', `= −1 · ${f2(A)} = ${sf2(num(e0.payoff))}`, 'Nt ← R · NT · Sd ← t')], raw: g.events });
    } else if (pick(g.events, 'IPCI')) {
      k += 1;
      const after = num(e0.notionalPrincipal);
      const added = after - bal;
      interest += added;
      ev.push({ t: g.t, date: g.date, codes, comps: [], lineVal: after, title: `Interest added ${k}`, jump: k === 1 ? 'First interest' : null,
        lead: `A month’s interest of ${f2(added)} is added to the loan instead of being paid, so ${borrower} now owes ${f2(after)}.`,
        cause: 'The interest schedule (every month) generated an interest capitalisation (IPCI). Nothing is paid: the interest joins the principal and earns interest itself from now on.',
        state: [{ label: 'Amount owed', before: f2(bal), after: f2(after), fw: 600 }, { label: 'Interest accrued', before: f2(added), after: '$0.00' }],
        mech: [mech('IPCI', 'Interest Capitalization', '0', '= 0 (no cashflow)', `Nt ← Nt + Ipac + Y(Sd, t) · Ipnr · Nt = ${f2(after)}`)], raw: g.events });
      bal = after;
    } else if (pick(g.events, 'XD')) {
      ev.push({ t: g.t, date: g.date, codes, comps: [], lineVal: bal, title: 'Loan called', jump: 'Loan called',
        lead: `${c.W} ${c.vb('calls', 'call')} the loan back. ${borrower} has ${notice} days to repay the ${f2(bal)} it owes, with the interest accrued since the last month end.`,
        cause: 'The call is an exercise notice (XD) observed from outside the contract: nothing in the terms says when it comes. It ends the rolling schedule and fixes the repayment date.',
        state: [{ label: 'Amount owed', before: f2(bal), after: f2(bal), fw: 600 }, { label: 'Repayment due', before: '—', after: `in ${notice} days` }],
        mech: [mech('XD', 'Exercise (call notice)', '0', '= 0 (no cashflow)', 'Interest accrual stops at the notice date')], raw: g.events });
    } else if (pick(g.events, 'STD') || pick(g.events, 'MD')) {
      const ip = pick(g.events, 'IP');
      const st = pick(g.events, 'STD') ?? pick(g.events, 'MD')!;
      const ipV = ip ? num(ip.payoff) : 0;
      const stV = num(st.payoff);
      interest += ipV;
      repaid = ipV + stV;
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Interest', v: ipV, tone: 'i' }, { label: 'Principal', v: stV, tone: 'p' }], lineVal: 0, title: 'Loan repaid', jump: 'Repaid',
        lead: `${borrower} repays ${f2(stV)} with ${f2(ipV)} of final interest, ${f0(repaid)} in all. Over the life of the loan ${c.w} ${c.vb('earns', 'earn')} ${f0(interest)}.`,
        cause: 'After the notice period, the final interest payment (IP) and the settlement (STD) repay everything owed. The loan then ends.',
        state: [{ label: 'Amount owed', before: f2(bal), after: '$0.00', fw: 600 }],
        mech: [
          ...(ip ? [mech('IP', 'Interest Payment', 'Isc · (Ipac + Y(Sd, XD) · Ipnr · Nt)', `= ${sf2(ipV)}`, 'Ipac ← 0')] : []),
          mech(st.eventType, st.eventType === 'STD' ? 'Settlement' : 'Maturity', 'R(CNTRL) · Nsc · Nt', `= ${sf2(stV)}`, 'Nt ← 0 · contract ends'),
        ], raw: g.events });
    }
  }
  const T = Math.max(...ev.map((x) => x.t)) || 1;
  return {
    ev, maxT: T + 0.02, role: c.narr ? `${c.Poss} side (the lender)` : 'your side (the lender)', path: taxPath('CLM'), terms, scenario,
    story: `${c.W} ${c.vb('has', 'have')} ${f0(A)} to spare and ${c.vb('lends', 'lend')} it to ${borrower} on call at ${pcs(rate)}. The loan has no end date; after ${months} months ${c.w} ${c.vb('needs', 'need')} the money back and ${c.vb('calls', 'call')} it.`,
    note: 'Call money uses ACTUS type CLM. With no maturity date, the end of the contract is an event observed from outside: the call notice.',
    legend: [{ label: 'Principal', sw: PRI }, { label: 'Interest', sw: INT }],
    stats: [
      { label: 'Amount lent', raw: A, fmt: f0 },
      { label: 'Interest earned', raw: interest, fmt: f0 },
      { label: 'Repaid at the end', raw: repaid, fmt: f0 },
      { label: 'Months outstanding', raw: T * 12, fmt: (v) => v.toFixed(1) },
    ],
    line: { label: 'Amount owed', fmt: f0, ref: A, refLabel: 'amount lent' },
    sliders: [
      { k: 'amount', label: 'Amount lent', min: 100000, max: 50000000, step: 100000, fmt: f0 },
      { k: 'rate', label: 'Interest rate', min: 0.5, max: 10, step: 0.25, fmt: pcs },
      { k: 'months', label: 'Called after', min: 1, max: 36, step: 1, fmt: (v) => `${v} months` },
      { k: 'notice', label: 'Notice period', min: 1, max: 30, step: 1, fmt: (v) => `${v} days` },
    ],
  };
}
