// Derived view data for the loan screens: chart paths and the event
// inspector, computed from the engine-backed loan simulation.
import type { LoanTerms, LoanType, Product } from './catalog';
import { TYPES } from './catalog';
import { cap, f0, f2, fd, ord, pc } from './format';
import { CYC, FW, type LoanEvent, type LoanSim } from './loans';
import { ENGINE_LABEL, INT, PRI, TXT, type InsView, type Mech, type StateRow } from './families/types';

export interface Ins extends InsView {
  iPct: number;
  pPct: number;
  oPct: number;
  showBal: boolean;
  bPct: number;
  aPct: number;
  dPct: number;
  balNote: string;
}

export interface ChartPaths {
  iP: string;
  pP: string;
  iF: string;
  pF: string;
  ticks: string;
  clipped: boolean;
  clipLabel: string;
  bal: { line: string; area: string; pastArea: string };
  Yb: (b: number) => number;
  pathOf: (list: LoanEvent[]) => string;
}

const onLine = (x: LoanEvent): boolean => x.kind === 'IED' || x.kind === 'PAY';

/** Bars for each payment (past solid, future faded) and the balance line. */
export function paths(sim: LoanSim, curT: number, maxYears: number, maxY: number, maxBal: number): ChartPaths {
  const X = (tt: number) => (tt / maxYears) * 1000;
  const H = 200;
  const bw = Math.max(0.5, (1000 / (maxYears * sim.ppy)) * 0.62);
  let iP = '';
  let pP = '';
  let iF = '';
  let pF = '';
  let ticks = '';
  let clipped = false;
  let clipLabel = '';
  for (const x of sim.ev) {
    if (x.kind !== 'PAY') continue;
    const cx = X(x.t);
    const x0 = Math.max(0, cx - bw).toFixed(2);
    const w = bw.toFixed(2);
    const hi = Math.min((x.interest / maxY) * H, H);
    const hp = Math.min((x.principal / maxY) * H, H - hi);
    if (x.cash > maxY) {
      clipped = true;
      clipLabel = `Final ${f0(x.cash)} ↑ off scale`;
    }
    const ri = `M${x0} ${(H - hi).toFixed(2)}h${w}v${hi.toFixed(2)}h-${w}Z`;
    const rp = `M${x0} ${(H - hi - hp).toFixed(2)}h${w}v${hp.toFixed(2)}h-${w}Z`;
    if (x.t <= curT + 1e-9) {
      iP += ri;
      pP += rp;
    } else {
      iF += ri;
      pF += rp;
    }
    ticks += `M${cx.toFixed(2)} 11v12`;
  }
  const Hb = 160;
  const Yb = (b: number) => Hb - (b / maxBal) * (Hb - 4);
  const pathOf = (list: LoanEvent[]) =>
    list.map((x, i) => `${i ? 'L' : 'M'}${X(x.t).toFixed(2)} ${Yb(x.balAfter).toFixed(2)}`).join('');
  const pts = sim.ev.filter(onLine);
  const past = pts.filter((x) => x.t <= curT + 1e-9);
  const line = pathOf(pts);
  const lastX = X(pts[pts.length - 1].t).toFixed(2);
  const pl = pathOf(past);
  const plX = past.length ? X(past[past.length - 1].t).toFixed(2) : '0';
  return {
    iP, pP, iF, pF, ticks, clipped, clipLabel,
    bal: { line, area: `${line}L${lastX} ${Hb}L0 ${Hb}Z`, pastArea: past.length > 1 ? `${pl}L${plX} ${Hb}L0 ${Hb}Z` : '' },
    Yb,
    pathOf: (list) => pathOf(list.filter(onLine)),
  };
}

export interface InsCtx {
  t: LoanTerms;
  type: LoanType;
  p: Product;
  narr: boolean;
  sim: LoanSim;
}

/** The inspector for one loan step: narration, cashflow, state before and
 * after, and the ACTUS payoff and state transition functions with the
 * engine's numbers. */
export function buildIns(e: LoanEvent, ctx: InsCtx): Ins {
  const { t, type, p, narr, sim } = ctx;
  const fw = FW[t.freq];
  const Poss = narr ? p.poss! : 'Your';
  const who = narr ? p.who! : 'you';
  const meta = [
    { k: 'Contract type', v: `${type} · ${TYPES[type]}` },
    { k: 'Contract role', v: 'RPL (borrower), R(CNTRL) = −1' },
    { k: 'Cycle', v: CYC[t.freq] },
    { k: 'Day count', v: '30E/360' },
    { k: 'Engine', v: ENGINE_LABEL },
  ];
  const maxB = Math.max(e.balBefore, e.balAfter, 1);
  const none = { noCash: true, hasCash: false, cashTitle: 'Cashflow', iPct: 0, pPct: 0, oPct: 0, cashRows: [], totalLabel: '', total: '', showBal: false, bPct: 0, aPct: 0, dPct: 0, balNote: '' };
  if (e.kind === 'IED') {
    return {
      codesLabel: 'IED', date: fd(e.date), title: 'Loan begins',
      lead: `${p.lender} advances ${f0(e.cash)} to ${who}. From today, interest accrues on the outstanding balance at ${pc(e.rateAfter)} a year.`,
      noCash: false, hasCash: true, cashTitle: 'Cashflow', iPct: 0, pPct: 0, oPct: 100,
      cashRows: [{ label: `Funds advanced to ${who}`, value: `+${f2(e.cash)}`, sw: TXT }], totalLabel: 'Received', total: `+${f2(e.cash)}`,
      state: [
        { label: 'Outstanding principal', before: '$0.00', after: f2(e.balAfter), fw: 600 },
        { label: 'Accrued interest', before: '$0.00', after: '$0.00', fw: 400 },
        { label: 'Interest rate', before: '—', after: pc(e.rateAfter), fw: 600 },
      ],
      showBal: true, bPct: 0, aPct: 100, dPct: 0, balNote: `Debt goes from nothing to ${f0(e.balAfter)}.`,
      cause: `The initial exchange date (IED) in the contract terms is ${fd(e.date)}. It is when principal first changes hands and the contract starts to run.`,
      mech: [{ code: 'IED', name: 'Initial Exchange', pof: 'R(CNTRL) · (−1) · (NT + PDIED)', calc: `= −1 · (−1) · (${f2(e.cash)} + 0) = ${f2(e.cash)}`, stf: 'Nt ← R(CNTRL)·NT · Ipnr ← IPNR · Ipac ← 0 · Sd ← t' }],
      meta,
    };
  }
  if (e.kind === 'PRF') {
    return {
      ...none, codesLabel: 'PRF', date: fd(e.date), title: 'Repayment amount fixed',
      lead: `The day before the first repayment, the engine fixes ${narr ? p.poss : 'your'} ${fw} repayment at ${f2(e.payAfter)}: the equal payment that clears ${f0(e.balAfter)} over ${e.left} payments at ${pc(e.rateAfter)}. No money moves.`,
      state: [
        { label: 'Next repayment', before: e.payBefore ? f2(e.payBefore) : '—', after: f2(e.payAfter), fw: 600 },
        { label: 'Outstanding principal', before: f2(e.balBefore), after: f2(e.balAfter) },
      ],
      cause: 'An annuity carries its repayment amount (PRNXT) as contract state. The principal redemption amount fixing event (PRF) computes it with the annuity formula before the first repayment, and again whenever the rate resets.',
      mech: [{ code: 'PRF', name: 'Principal Redemption Amount Fixing', pof: '0', calc: '= 0 (no cashflow)', stf: 'Prnxt ← A(Sd, Md, Nt, Ipac, Ipnr)' }],
      meta,
    };
  }
  if (e.kind === 'RR') {
    const up = e.rateAfter > e.rateBefore;
    const st: StateRow[] = [
      { label: 'Interest rate', before: pc(e.rateBefore), after: pc(e.rateAfter), fw: 600 },
      { label: 'Outstanding principal', before: f2(e.balBefore), after: f2(e.balAfter), fw: 400 },
    ];
    if (type === 'ANN') st.push({ label: 'Next repayment', before: f2(e.payBefore), after: f2(e.payAfter), fw: 600 });
    return {
      ...none, codesLabel: e.codes.join(' + '), date: fd(e.date), title: 'Interest rate reset',
      lead: `Year ${e.year}: the rate ${up ? 'rises' : 'falls'} from ${pc(e.rateBefore)} to ${pc(e.rateAfter)} with the market reference rate. No money changes hands.` +
        (type === 'ANN' ? ` Future repayments ${up ? 'rise' : 'fall'} from ${f0(e.payBefore)} to ${f0(e.payAfter)}.` : ''),
      state: st,
      cause: 'The rate reset schedule (every 12 months) observes the reference rate and applies the contract spread. The market path used here is illustrative, not real data.',
      mech: [
        { code: 'RR', name: 'Rate Reset', pof: '0', calc: `= 0 (no cashflow) · O(RRMO, t) = ${e.rateAfter.toFixed(4)}`, stf: 'Ipnr ← min(max(RRMLT · O(RRMO, t) + RRSP, RRLF), RRLC)' },
        ...(type === 'ANN' ? [{ code: 'PRF', name: 'Principal Redemption Amount Fixing', pof: '0', calc: `= 0 · Prnxt recomputed over ${e.left} periods = ${f2(e.payAfter)}`, stf: 'Prnxt ← A(Sd, Md, Nt, Ipac, Ipnr)' }] : []),
      ],
      meta,
    };
  }
  const i = e.interest;
  const pr = e.principal;
  const tot = e.cash || 1;
  let title = e.last ? 'Final repayment' : `${cap(fw)} repayment ${e.k} of ${e.n}`;
  let lead: string;
  let cause: string;
  if (e.last) {
    lead = `The final repayment of ${f0(e.cash)} clears the remaining ${f0(pr)} of principal plus ${f0(i)} of interest. The contract matures and nothing more is owed.`;
    cause = `The maturity date in the contract terms is ${fd(e.date)}. The maturity event (MD) repays the outstanding principal, and the last interest payment (IP) settles accrued interest.`;
  } else if (type === 'PAM') {
    title = `${cap(fw)} interest payment ${e.k} of ${e.n}`;
    lead = `${Poss} ${ord(e.k)} ${fw} payment is due. It covers ${f0(i)} of interest only, so the balance stays at ${f0(e.balAfter)}.`;
    cause = 'The interest payment schedule generated an interest payment. A PAM contract has no principal redemption schedule; principal is repaid only at maturity.';
  } else {
    lead = `${Poss} ${ord(e.k)} ${fw} repayment is due. Of the ${f0(e.cash)}, ${f0(i)} pays interest and ${f0(pr)} reduces the loan. The balance is now ${f0(e.balAfter)}.`;
    cause = type === 'ANN'
      ? `The ${fw} repayment schedule generated an interest payment (IP) and a principal redemption (PR) on the same date. Interest is charged on the balance since the last payment; the rest of the fixed ${f0(e.payBefore)} repayment reduces principal.`
      : `The ${fw} schedule generated an interest payment (IP) and a principal redemption (PR). The redemption is a fixed ${f2(e.payBefore)} each period; interest is charged on whatever balance remains.`;
  }
  const mech: Mech[] = [
    { code: 'IP', name: 'Interest Payment', pof: 'Isc · (Ipac + Y(Sd, t) · Ipnr · Nt)', calc: `= 1 · (0 + ${e.yf.toFixed(6)} · ${e.rateBefore.toFixed(4)} · ${f2(e.balBefore)}) = ${f2(i)}`, stf: 'Ipac ← 0 · Sd ← t' },
  ];
  if (e.last) mech.push({ code: 'MD', name: 'Maturity', pof: 'Nsc · Nt + Isc · Ipac + Feac', calc: `= ${f2(pr)}`, stf: 'Nt ← 0 · Ipac ← 0 · Feac ← 0' });
  else if (type === 'ANN') mech.push({ code: 'PR', name: 'Principal Redemption', pof: 'Nsc · (Prnxt − Ipac − Y(Sd, t) · Ipnr · Nt)', calc: `= ${f2(e.payBefore)} − ${f2(i)} = ${f2(pr)}`, stf: 'Nt ← Nt − (Prnxt − Ipac − Y · Ipnr · Nt)' });
  else if (type === 'LAM') mech.push({ code: 'PR', name: 'Principal Redemption', pof: 'Nsc · Prnxt', calc: `= ${f2(pr)}`, stf: 'Nt ← Nt − Prnxt' });
  return {
    codesLabel: e.codes.join(' + '), date: fd(e.date), title, lead, noCash: false, hasCash: true, cashTitle: 'Payment breakdown',
    iPct: (i / tot) * 100, pPct: (pr / tot) * 100, oPct: 0,
    cashRows: [{ label: 'Interest', value: f2(i), sw: INT }, { label: 'Principal', value: f2(pr), sw: PRI }],
    totalLabel: 'Total payment', total: f2(e.cash),
    state: [
      { label: 'Outstanding principal', before: f2(e.balBefore), after: f2(e.balAfter), fw: pr > 0 ? 600 : 400 },
      { label: 'Accrued interest', before: f2(i), after: '$0.00', fw: 600 },
      { label: 'Interest rate', before: pc(e.rateBefore), after: pc(e.rateAfter), fw: 400 },
    ],
    showBal: true, bPct: 100, aPct: (e.balAfter / maxB) * 100, dPct: ((e.balBefore - e.balAfter) / maxB) * 100,
    balNote: pr > 0 ? `Hatched: the ${f0(pr)} of principal repaid by this event.` : 'Principal unchanged by this event.',
    cause, mech, meta,
  };
}

