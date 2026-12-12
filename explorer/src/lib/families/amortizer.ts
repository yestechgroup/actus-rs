// The exotic and negative amortizers (NAM, ANX, NAX, LAX) narrated from
// the borrower's side (RPL). Each adapter builds its own terms; this turns
// the engine's events into steps: the loan paid out, each repayment (PR and
// IP on the same day, with any rate reset), and the final repayment.
import { evaluate, num, type EventDto, type Scenario, type Terms } from '../engine';
import { f0, f2, pc, sf2 } from '../format';
import { byDate, mech, pick } from './kit';
import type { FamEvent, Mech, Narr, StateRow } from './types';

export interface AmortSpec {
  terms: Terms;
  scenario?: Scenario;
  c: Narr;
  /** The scheduled repayment, as it is called on this loan. */
  payLabel: string;
  /** What the repayment amount (PRNXT) covers: everything (NAM, NAX,
   * ANX) or principal only (LAX). */
  prnxtTotal: boolean;
  /** Why a repayment happens, in plain words. */
  payCause: string;
  /** ACTUS payoff and state transition text of the PR event. */
  prPof: string;
  prStf: string;
}

export interface AmortResult {
  ev: FamEvent[];
  events: EventDto[];
  n: number;
  interest: number;
  paid: number;
  peak: number;
  /** Principal repaid on the last day (the balloon, if any). */
  last: number;
  firstPay: number;
  maxPay: number;
  lastPay: number;
}

const rateOf = (e: EventDto): number => num(e.nominalInterestRate);
const balOf = (e: EventDto): number => Math.abs(num(e.notionalPrincipal));
const prnxtOf = (e: EventDto): number => Math.abs(num(e.nextPrincipalRedemptionPayment));

export function amortize(s: AmortSpec): AmortResult {
  const { c } = s;
  const events = evaluate(s.terms, s.scenario).events;
  const groups = byDate(events);
  const n = groups.filter((g) => pick(g.events, 'PR') || pick(g.events, 'IP')).length;
  const ev: FamEvent[] = [];
  let bal = 0;
  let rate = 0;
  let prnxt = 0;
  let k = 0;
  let interest = 0;
  let paid = 0;
  let peak = 0;
  let last = 0;
  let firstPay = 0;
  let maxPay = 0;
  let lastPay = 0;
  const seen = new Set<string>();
  const once = (label: string): string | null => (seen.has(label) ? null : (seen.add(label), label));

  for (const g of groups) {
    const ied = pick(g.events, 'IED');
    const pr = pick(g.events, 'PR');
    const ip = pick(g.events, 'IP');
    const md = pick(g.events, 'MD');
    const rr = g.events.find((e) => e.eventType === 'RR' || e.eventType === 'RRF');
    const after = g.events[g.events.length - 1];
    if (ied) {
      bal = balOf(ied);
      rate = rateOf(ied);
      // The opening PRNXT can be a placeholder until the first repayment.
      prnxt = 0;
      peak = bal;
      ev.push({ t: g.t, date: g.date, codes: ['IED'], comps: [{ label: 'Loan received', v: num(ied.payoff), tone: 'p' }], lineVal: bal, title: 'Loan paid out',
        lead: `${c.W} ${c.vb('receives', 'receive')} ${f0(bal)} at ${pc(rate)} a year. From here ${c.w} ${c.vb('owes', 'owe')} the balance, and interest accrues on it every day.`,
        cause: 'The initial exchange date (IED) is when the principal changes hands. It sets the balance and the interest rate the schedule starts from.',
        state: [{ label: 'Balance owed', before: '$0.00', after: f2(bal), fw: 600 }, { label: 'Interest rate', before: '—', after: pc(rate) }],
        mech: [mech('IED', 'Initial Exchange', 'R(CNTRL) · (−1) · NT', `= −1 · (−1) · ${f2(bal)} = ${sf2(num(ied.payoff))}`, 'Nt ← R · NT · Ipnr ← IPNR · Sd ← t')], raw: g.events });
      continue;
    }
    const ipV = ip ? num(ip.payoff) : 0;
    const prV = pr ? num(pr.payoff) : 0;
    const mdV = md ? num(md.payoff) : 0;
    const before = bal;
    const rBefore = rate;
    const pBefore = prnxt;
    bal = md ? 0 : balOf(after);
    rate = rr ? rateOf(rr) : rate;
    prnxt = prnxtOf(after) || prnxt;
    peak = Math.max(peak, bal);
    const mechs: Mech[] = [];
    if (pr) mechs.push(mech('PR', 'Principal Redemption', s.prPof, `= ${sf2(prV)}`, s.prStf));
    if (ip) mechs.push(mech('IP', 'Interest Payment', 'Isc · (Ipac + Y(Sd, t) · Ipnr · Ipcb)', `= ${sf2(ipV)}`, 'Ipac ← 0 · Sd ← t'));
    if (md) mechs.push(mech('MD', 'Maturity', 'R(CNTRL) · Nsc · Nt', `= ${sf2(mdV)}`, 'Nt ← 0 · contract ends'));
    if (rr) mechs.push(mech(rr.eventType, rr.eventType === 'RRF' ? 'Rate Reset (fixed)' : 'Rate Reset', '0', '= 0 (no cashflow)', `Ipnr ← ${pc(rate)}${s.prnxtTotal ? ' · Prnxt recalculated' : ''}`));
    const state: StateRow[] = [{ label: 'Balance owed', before: f2(before), after: f2(bal), fw: 600 }];
    if (rate !== rBefore) state.push({ label: 'Interest rate', before: pc(rBefore), after: pc(rate), fw: 600 });
    const payChanged = pBefore > 0 && Math.abs(prnxt - pBefore) > 0.005;
    if (!md && payChanged) state.push({ label: s.payLabel, before: f2(pBefore), after: f2(prnxt), fw: 600 });
    const codes = g.events.map((e) => e.eventType);
    const cash = ipV + prV + mdV;
    interest -= ipV;
    paid -= cash;
    if (md) {
      last = -(mdV + Math.min(0, prV));
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Interest', v: ipV, tone: 'i' }, { label: 'Principal', v: mdV + prV, tone: 'p' }], lineVal: 0, title: 'Final repayment', jump: 'Final repayment',
        lead: `${c.W} ${c.vb('repays', 'repay')} the remaining ${f0(before)} with ${f0(-ipV)} of interest, ${f0(-cash)} in all. ${before > 3 * Math.max(pBefore, 1) ? 'Because the scheduled repayments did not clear the debt, most of it falls due on this one day.' : 'The loan is cleared.'}`,
        cause: 'At the maturity date (MD) whatever is still owed is repaid, together with the interest accrued since the last payment.',
        state, mech: mechs, raw: g.events });
      continue;
    }
    if (pr || ip) {
      k += 1;
      const pay = -cash;
      if (!firstPay) firstPay = pay;
      maxPay = Math.max(maxPay, pay);
      lastPay = pay;
      const shortfall = prV > 0;
      const comps: FamEvent['comps'] = shortfall
        ? [{ label: 'Interest paid', v: cash, tone: 'i' }]
        : [{ label: 'Interest', v: ipV, tone: 'i' }, { label: 'Principal', v: prV, tone: 'p' }];
      let lead = shortfall
        ? `${c.W} ${c.vb('pays', 'pay')} ${f2(pay)}, less than the ${f2(-ipV)} of interest due. The ${f2(prV)} shortfall is added to the debt, which grows to ${f0(bal)}.`
        : `${c.W} ${c.vb('pays', 'pay')} ${f2(pay)}: ${f2(-ipV)} of interest and ${f2(-prV)} off the debt, which falls to ${f0(bal)}.`;
      if (rate !== rBefore) lead += ` The rate then moves from ${pc(rBefore)} to ${pc(rate)}.`;
      if (payChanged) {
        const now = s.prnxtTotal ? pay : -prV;
        lead += Math.abs(now - prnxt) < 0.01
          ? ` This is the first ${s.payLabel.toLowerCase()} at the new amount of ${f2(prnxt)}, up from ${f2(pBefore)}.`
          : ` From the next payment the ${s.payLabel.toLowerCase()} is ${f2(prnxt)}, ${prnxt > pBefore ? 'up' : 'down'} from ${f2(pBefore)}.`;
      }
      const jump = k === 1 ? 'First payment' : rate !== rBefore ? once('Rate changes') : payChanged ? once('Payment changes') : null;
      ev.push({ t: g.t, date: g.date, codes, comps, lineVal: bal, title: `Payment ${k} of ${n}`, jump,
        lead, cause: s.payCause, state, mech: mechs, raw: g.events });
      continue;
    }
    if (rr) {
      ev.push({ t: g.t, date: g.date, codes, comps: [], lineVal: bal, title: 'Rate changes', jump: once('Rate changes'),
        lead: `The interest rate moves from ${pc(rBefore)} to ${pc(rate)}.${payChanged ? ` The ${s.payLabel.toLowerCase()} is recalculated to ${f2(prnxt)}.` : ''}`,
        cause: 'A rate reset (RR) applies a new interest rate from this date on. No money moves.',
        state, mech: mechs, raw: g.events });
    }
  }
  return { ev, events, n, interest, paid, peak, last, firstPay, maxPay, lastPay };
}
