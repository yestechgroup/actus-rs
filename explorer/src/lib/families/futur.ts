// Index future: FUTUR on a stock index, cash settled at expiry. Nothing is
// paid up front; at maturity the engine observes the index (XD) and settles
// the difference from the agreed futures price (STD). Each contract is a
// number of index points at a fixed dollar value.
import { evaluate, num, parseTs, ts, type EventDto, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, f0, sf0, sf2 } from '../format';
import { header, mech, START } from './kit';
import { PRI, TXT, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const INDEX = 'IDX-500';
/** Dollars per index point per contract. */
const MULT = 50;
const pts = (v: number): string => v.toLocaleString('en-US', { maximumFractionDigits: 2 });

export function futur(t: FamTerms, c: Narr): Family {
  const long = t.side !== 'S';
  const n = Number(t.contracts);
  const F = Number(t.fut);
  const months = Number(t.months);
  const lo = Math.round(F * 0.8);
  const hi = Math.round(F * 1.2);
  const S = Math.min(hi, Math.max(lo, Number(t.spot)));
  const Q = n * MULT;
  const start = START();
  const md = addM(months);
  const terms: Terms = {
    ...header('FUTUR', 'explorer-future', long ? 'RPA' : 'RPL'),
    purchaseDate: ts(start),
    priceAtPurchaseDate: '0',
    futuresPrice: String(F),
    maturityDate: ts(md),
    settlementPeriod: 'P2D',
    contractStructure: [{ object: { marketObjectCode: INDEX }, referenceRole: 'UDL', referenceType: 'MOC' }],
  };
  const run = (s: number): EventDto[] => evaluate(terms, { unitPrices: { [INDEX]: { [ts(md)]: s } } }).events;
  const events = run(S);
  const perUnit = (s: number): number => num(run(s).find((e) => e.eventType === 'STD')?.payoff);
  const xa = perUnit(S);
  const pay = Q * xa;
  const ev: FamEvent[] = [];
  for (const e of events) {
    const date = parseTs(e.eventDate);
    if (e.eventType === 'PRD') {
      ev.push({ t: 0, date, codes: ['PRD'], comps: [], title: 'Future agreed',
        lead: `${c.W} ${c.vb('agrees', 'agree')} to ${long ? 'buy' : 'sell'} ${n} index futures at ${pts(F)} points, for settlement in ${months} months. Nothing is paid today; each index point is worth ${f0(MULT)} a contract, so ${f0(Q)} a point in all.`,
        cause: 'The purchase date (PRD) opens the position. A future costs nothing to enter: both sides simply agree the price for a later date.',
        state: [{ label: 'Agreed price', before: '—', after: `${pts(F)} points`, fw: 600 }, { label: 'Exposure', before: '—', after: f0(Q * F) }],
        mech: [mech('PRD', 'Purchase', 'R(CNTRL) · (−1) · PPRD', `= ${sf2(num(e.payoff))} (nothing is paid to enter)`, 'Xa ← 0 · Sd ← t')], raw: [e] });
    } else if (e.eventType === 'XD') {
      const mdE = events.filter((x) => x.eventType === 'MD');
      ev.push({ t: months / 12, date, codes: ['MD', 'XD'], comps: [], title: 'Expiry', jump: 'Expiry',
        lead: `At expiry the index stands at ${pts(S)}, ${S >= F ? 'above' : 'below'} the agreed ${pts(F)}. The difference is ${pts(Math.abs(S - F))} points: ${f0(Math.abs(pay))} ${pay >= 0 ? `to ${c.w}` : `from ${c.w}`}.`,
        cause: 'At maturity (MD) the exercise date (XD) observes the index and fixes the amount owed, the difference from the futures price. Money moves at settlement (STD).',
        state: [{ label: 'Index (observed)', before: '—', after: `${pts(S)} points`, fw: 600 }, { label: 'Amount owed per contract point', before: '$0.00', after: sf2(xa), fw: 600 }],
        mech: [mech('XD', 'Exercise', '0', `= 0 (no cashflow) · O(${INDEX}, t) = ${pts(S)}`, 'Xa ← O(S, t) − PFUT')], raw: [...mdE, e] });
    } else if (e.eventType === 'STD') {
      ev.push({ t: months / 12 + 2 / 365, date, codes: ['STD'], comps: [{ label: pay >= 0 ? 'Settlement received' : 'Settlement paid', v: pay, tone: 'p' }], title: 'Settlement', jump: 'Settlement',
        lead: `${pay >= 0 ? `${c.W} ${c.vb('receives', 'receive')}` : `${c.W} ${c.vb('pays', 'pay')}`} ${f0(Math.abs(pay))}. Unlike an option, a future can lose as well as gain: the result is symmetric around the agreed price.`,
        cause: 'Settlement (STD), two days after expiry, pays the amount fixed at XD. Here it is settled in cash, as index futures are.',
        state: [{ label: 'Amount owed', before: sf0(pay), after: '$0', fw: 600 }],
        mech: [mech('STD', 'Settlement', 'R(CNTRL) · Xa', `= ${sf2(xa)} a point · ${Q} points = ${sf2(pay)}`, 'Xa ← 0 · contract ends')], raw: [e] });
    }
  }
  const xs: number[] = [];
  for (let i = 0; i <= 40; i++) xs.push(lo + ((hi - lo) * i) / 40);
  const ys = xs.map((x) => Q * perUnit(x));
  return {
    ev, maxT: months / 12 + 0.03, role: `${c.Poss} side (${long ? 'long' : 'short'})`, path: taxPath('FUTUR'), terms, scenario: { unitPrices: { [INDEX]: { [ts(md)]: S } } },
    story: long
      ? `${c.W} ${c.vb('expects', 'expect')} the stock market to rise and ${c.vb('buys', 'buy')} ${n} index futures at ${pts(F)} points, settling in ${months} months.`
      : `${c.W} ${c.vb('holds', 'hold')} shares and ${c.vb('wants', 'want')} protection against a fall, so ${c.w} ${c.vb('sells', 'sell')} ${n} index futures at ${pts(F)} points, settling in ${months} months.`,
    note: 'An index future uses ACTUS type FUTUR. Exchanges also settle gains and losses daily through margin; ACTUS models the agreement itself, settled once at expiry.',
    legend: [{ label: 'Settlement', sw: PRI }, { label: 'Opening', sw: TXT }],
    stats: [
      { label: 'Agreed price', raw: F, fmt: (v) => `${pts(v)} pts` },
      { label: 'Index at expiry', raw: S, fmt: (v) => `${pts(v)} pts` },
      { label: 'Gain or loss', raw: pay, fmt: sf0, fmtD: f0 },
      { label: 'Exposure', raw: Q * F, fmt: f0 },
    ],
    payoff: {
      label: 'Gain or loss at expiry', hint: `Drag the index at expiry. Every point ${long ? 'above' : 'below'} the agreed price gains ${f0(Q)}, and every point the other way loses the same.`,
      lo, hi, step: 5, xs, ys, f: (x) => Q * perUnit(x), at: S, be: F, xfmt: (v) => pts(Math.round(v)), yfmt: sf0, k: 'spot', sliderLabel: 'Index at expiry',
    },
    sliders: [
      { k: 'contracts', label: 'Contracts', min: 1, max: 100, step: 1, fmt: (v) => `${v} contracts` },
      { k: 'fut', label: 'Agreed price', min: 1000, max: 10000, step: 50, fmt: (v) => `${pts(v)} pts` },
      { k: 'months', label: 'Time to expiry', min: 1, max: 24, step: 1, fmt: (v) => `${v} months` },
    ],
    segs: [{ k: 'side', label: 'Side', opts: [['L', 'Long: agree to buy'], ['S', 'Short: agree to sell']] }],
  };
}
