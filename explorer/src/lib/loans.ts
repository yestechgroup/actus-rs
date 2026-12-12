// Loans (ANN, LAM, PAM) through the engine: terms from the slider values,
// an annual rate path as the scenario for a variable rate, and the evaluated
// events grouped by date into the steps the explorer walks through.
import { evaluate, num, parseTs, ts, type EventDto, type Scenario, type Terms } from './engine';
import type { Freq, LoanTerms, LoanType } from './catalog';
import { addD, D0, yearsSince } from './format';

export const PPY: Record<Freq, number> = { M: 12, F: 26, Q: 4 };
export const FW: Record<Freq, string> = { M: 'monthly', F: 'fortnightly', Q: 'quarterly' };
export const CYC: Record<Freq, string> = { M: 'P1ML0', F: 'P2WL0', Q: 'P3ML0' };

/** The illustrative market path of a variable rate: percentage points
 * added to the starting rate in each year of the loan. */
export const PATH = [0, 0.25, 0.5, 1, 1.25, 1, 0.75, 0.5, 0.25, 0.25, 0, -0.25, -0.25, 0, 0.25, 0.5, 0.5, 0.75, 1, 0.75, 0.5, 0.5, 0.25, 0, 0, 0.25, 0.5, 0.5, 0.25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/** The reference rate the variable loans reset against. */
export const RATE_REF = 'REF-RATE';

export type LoanKind = 'IED' | 'PAY' | 'RR' | 'PRF';

export interface LoanEvent {
  kind: LoanKind;
  codes: string[];
  /** Payment number (1-based) for PAY; payments made so far otherwise. */
  k: number;
  n: number;
  /** Years since the start, for positioning. */
  t: number;
  date: Date;
  interest: number;
  principal: number;
  cash: number;
  balBefore: number;
  balAfter: number;
  rateBefore: number;
  rateAfter: number;
  /** Repayment amount PRNXT in force before / after the event (ANN, LAM). */
  payBefore: number;
  payAfter: number;
  /** Day count fraction of the interest period (PAY). */
  yf: number;
  last: boolean;
  year: number;
  left: number;
  /** The raw engine events behind this step. */
  raw: EventDto[];
}

export interface LoanSim {
  ev: LoanEvent[];
  n: number;
  ppy: number;
  totI: number;
  totPaid: number;
  firstPay: number;
  maxPay: number;
  lastPay: number;
  terms: Terms;
  scenario: Scenario | undefined;
  maturity: Date;
}

/** Payment dates: fortnightly is every 14 days, otherwise calendar months. */
export function dateAt(freq: Freq, k: number): Date {
  const d = new Date(D0);
  if (freq === 'F') d.setUTCDate(d.getUTCDate() + 14 * k);
  else d.setUTCMonth(d.getUTCMonth() + (freq === 'Q' ? 3 : 1) * k);
  return d;
}

export function loanPayments(t: LoanTerms): number {
  return Math.max(1, Math.round(t.years * PPY[t.freq]));
}

/** The ACTUS terms and scenario of a loan, from the role of the borrower. */
export function loanContract(t: LoanTerms, type: LoanType): { terms: Terms; scenario?: Scenario } {
  const n = loanPayments(t);
  const start = new Date(D0);
  const first = dateAt(t.freq, 1);
  const terms: Terms = {
    contractType: type,
    contractID: `explorer-${type.toLowerCase()}`,
    contractRole: 'RPL',
    currency: 'USD',
    dayCountConvention: '30E360',
    contractDealDate: ts(start),
    statusDate: ts(addD(start, -1)),
    initialExchangeDate: ts(start),
    maturityDate: ts(dateAt(t.freq, n)),
    notionalPrincipal: String(t.principal),
    nominalInterestRate: String(t.rate / 100),
    cycleOfInterestPayment: CYC[t.freq],
    cycleAnchorDateOfInterestPayment: ts(first),
  };
  if (type !== 'PAM') {
    terms.cycleOfPrincipalRedemption = CYC[t.freq];
    terms.cycleAnchorDateOfPrincipalRedemption = ts(first);
  }
  if (type === 'LAM') terms.nextPrincipalRedemptionPayment = String(t.principal / n);
  if (!t.variable) return { terms };
  terms.cycleOfRateReset = 'P1YL0';
  terms.cycleAnchorDateOfRateReset = ts(dateAt('M', 12));
  terms.marketObjectCodeOfRateReset = RATE_REF;
  terms.rateMultiplier = '1';
  terms.rateSpread = '0';
  const series: Record<string, number> = {};
  for (let y = 1; y <= t.years; y++) series[ts(dateAt('M', 12 * y))] = variableRate(t.rate, y);
  return { terms, scenario: { rates: { [RATE_REF]: series } } };
}

/** The reference rate (fraction) observed at the start of year `y`. */
export function variableRate(startPct: number, y: number): number {
  return Math.max(0.0025, (startPct + PATH[y % PATH.length]) / 100);
}

const PAY_TYPES = new Set(['IP', 'PR', 'MD']);

/** Evaluates a loan and groups its events into explorer steps. */
export function simulate(t: LoanTerms, type: LoanType): LoanSim {
  const { terms, scenario } = loanContract(t, type);
  const result = evaluate(terms, scenario);
  const n = loanPayments(t);
  const ppy = PPY[t.freq];

  // Group consecutive events on the same date into payment / reset steps.
  const groups: { kind: LoanKind; raw: EventDto[] }[] = [];
  for (const e of result.events) {
    const kind: LoanKind = e.eventType === 'IED' ? 'IED' : PAY_TYPES.has(e.eventType) ? 'PAY' : e.eventType === 'RR' ? 'RR' : 'PRF';
    const prev = groups[groups.length - 1];
    const sameDay = prev && prev.raw[0].eventDate === e.eventDate;
    if (sameDay && prev.kind === kind) prev.raw.push(e);
    else if (sameDay && prev.kind === 'RR' && kind === 'PRF') prev.raw.push(e);
    else groups.push({ kind, raw: [e] });
  }

  const ev: LoanEvent[] = [];
  let bal = 0;
  let rate = 0;
  let pay = 0;
  let k = 0;
  let prevPayDate = new Date(D0);
  let totI = 0;
  let maxPay = 0;
  let firstPay = 0;
  let lastPay = 0;
  let paid = 0;
  const payCount = groups.filter((g) => g.kind === 'PAY').length;
  for (const g of groups) {
    const date = parseTs(g.raw[0].eventDate);
    const last = g.raw[g.raw.length - 1];
    const balAfter = Math.abs(num(last.notionalPrincipal));
    const rateAfter = num(last.nominalInterestRate);
    const payAfter = Math.abs(num(last.nextPrincipalRedemptionPayment));
    let interest = 0;
    let principal = 0;
    for (const e of g.raw) {
      const v = Math.abs(num(e.payoff));
      if (e.eventType === 'IP') interest += v;
      else if (e.eventType === 'PR' || e.eventType === 'MD') principal += v;
    }
    const base = {
      date,
      n,
      raw: g.raw,
      balBefore: bal,
      balAfter,
      rateBefore: rate,
      rateAfter,
      payBefore: pay,
      payAfter,
      year: Math.round(yearsSince(date)),
      left: n - k,
      yf: 0,
      last: false,
    };
    if (g.kind === 'IED') {
      ev.push({ ...base, kind: 'IED', codes: ['IED'], k: 0, t: 0, interest: 0, principal: 0, cash: Math.abs(num(g.raw[0].payoff)), rateBefore: rateAfter });
    } else if (g.kind === 'PAY') {
      k += 1;
      paid += 1;
      const cash = interest + principal;
      const isLast = paid === payCount;
      const codes = g.raw.map((e) => e.eventType);
      // Show the conventional IP-then-PR order (the engine evaluates PR first).
      codes.sort((a, b) => ['IP', 'PR', 'MD'].indexOf(a) - ['IP', 'PR', 'MD'].indexOf(b));
      ev.push({
        ...base,
        kind: 'PAY',
        codes: [...new Set(codes)],
        k,
        t: yearsSince(date),
        interest,
        principal,
        cash,
        rateBefore: rate,
        yf: yfBetween(prevPayDate, date),
        last: isLast,
      });
      totI += interest;
      if (k === 1) firstPay = cash;
      if (!isLast) maxPay = Math.max(maxPay, cash);
      if (isLast) lastPay = cash;
      prevPayDate = date;
    } else {
      const codes = [...new Set(g.raw.map((e) => e.eventType))];
      ev.push({ ...base, kind: g.kind, codes, k, t: yearsSince(date) + (g.kind === 'RR' ? 0.0001 : -0.0001), interest: 0, principal: 0, cash: 0 });
    }
    bal = balAfter;
    rate = rateAfter;
    pay = payAfter;
  }
  if (!maxPay) maxPay = firstPay;
  return {
    ev,
    n,
    ppy,
    totI,
    totPaid: totI + t.principal,
    firstPay,
    maxPay,
    lastPay,
    terms,
    scenario,
    maturity: dateAt(t.freq, n),
  };
}

function yfBetween(a: Date, b: Date): number {
  const d1 = Math.min(a.getUTCDate(), 30);
  const d2 = Math.min(b.getUTCDate(), 30);
  return (360 * (b.getUTCFullYear() - a.getUTCFullYear()) + 30 * (b.getUTCMonth() - a.getUTCMonth()) + (d2 - d1)) / 360;
}

/** Index of the event nearest to a time (years). */
export function nearest(ev: { t: number }[], tt: number): number {
  let b = 0;
  let bd = Infinity;
  for (let i = 0; i < ev.length; i++) {
    const d = Math.abs(ev[i].t - tt);
    if (d < bd - 1e-9) {
      bd = d;
      b = i;
    }
  }
  return b;
}
