// Share option: a cash-settled European OPTNS on an observed share price.
// The engine prices one unit (one share); the holding is the quantity of
// units, so every payoff is scaled by it.
import { evaluate, num, parseTs, ts, type EventDto, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addD, addM, f0, f2, sf0, sf2, yearsSince } from '../format';
import { INT, PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const UNDERLYING = 'EQ-SHARE';

export function optns(t: FamTerms, c: Narr): Family {
  const call = t.kind === 'C';
  const Q = Number(t.qty);
  const K = Number(t.strike);
  const Pm = Number(t.premium);
  const months = Number(t.months);
  const T = months / 12;
  const lo = Math.round(K * 0.6);
  const hi = Math.round(K * 1.4);
  const S = Math.min(hi, Math.max(lo, Number(t.spot)));
  const start = addM(0);
  const xd = addM(months);
  const terms: Terms = {
    contractType: 'OPTNS',
    contractID: 'explorer-option',
    contractRole: 'RPA',
    currency: 'USD',
    contractDealDate: ts(start),
    statusDate: ts(addD(start, -1)),
    purchaseDate: ts(start),
    priceAtPurchaseDate: String(Pm),
    optionType: call ? 'C' : 'P',
    optionStrike1: String(K),
    optionExerciseType: 'E',
    maturityDate: ts(xd),
    settlementPeriod: 'P2DL0',
    deliverySettlement: 'S',
    contractStructure: [{ object: { marketObjectCode: UNDERLYING }, referenceRole: 'UDL', referenceType: 'MOC' }],
  };
  const run = (spot: number): EventDto[] => evaluate(terms, { unitPrices: { [UNDERLYING]: { [ts(xd)]: spot } } }).events;
  const events = run(S);
  const perShare = (spot: number): number => {
    const std = run(spot).find((e) => e.eventType === 'STD');
    return std ? num(std.payoff) : 0;
  };
  const prem = Q * Pm;
  const std = events.find((e) => e.eventType === 'STD');
  const xa = std ? num(std.payoff) : 0;
  const pay = Q * xa;
  const pl = pay - prem;
  const be = call ? K + Pm : K - Pm;
  const itm = pay > 0;

  const ev: FamEvent[] = [];
  for (const e of events) {
    const date = parseTs(e.eventDate);
    if (e.eventType === 'PRD') {
      ev.push({ t: 0, date, codes: ['PRD'], comps: [{ label: 'Premium paid', v: Q * num(e.payoff), tone: 'i' }], title: 'Option bought',
        lead: `${c.W} ${c.vb('pays', 'pay')} ${f2(Pm)} a share, ${f0(prem)} in total, for the right to ${call ? 'buy' : 'sell'} ${Q} shares at ${f2(K)} in ${months} months.`,
        cause: 'The purchase date (PRD) is when the premium is paid. From here the holder has a right, not an obligation: the option is only used if it pays.',
        state: [{ label: 'Strike price', before: '—', after: f2(K) }, { label: 'Exercise amount', before: '—', after: '$0.00' }],
        mech: [{ code: 'PRD', name: 'Purchase', pof: 'R(CNTRL) · (−1) · PPRD', calc: `= −1 · ${f2(Pm)} = ${sf2(num(e.payoff))} a share · ${Q} shares = ${sf2(-prem)}`, stf: 'Xa ← 0 · Sd ← t' }], raw: [e] });
    } else if (e.eventType === 'XD') {
      const md = events.filter((x) => x.eventDate === e.eventDate && x.eventType === 'MD');
      ev.push({ t: T, date, codes: [...md.map(() => 'MD'), 'XD'], comps: [], title: itm ? 'Option exercised' : 'Option expires unused', jump: 'Exercise date',
        lead: itm
          ? `On the exercise date the share trades at ${f2(S)}, ${call ? 'above' : 'below'} the ${f2(K)} strike. Exercising is worth ${f2(xa)} a share, ${f0(pay)} in total.`
          : `On the exercise date the share trades at ${f2(S)}, ${call ? 'below' : 'above'} the ${f2(K)} strike. Exercising would lose money, so the option expires unused and the ${f0(prem)} premium is gone.`,
        cause: 'At the exercise date (XD), ACTUS observes the underlying price and fixes the exercise amount. The state changes now; money only moves at settlement (STD).',
        state: [{ label: 'Share price (observed)', before: '—', after: f2(S), fw: 600 }, { label: 'Exercise amount', before: '$0.00', after: f2(pay), fw: 600 }],
        mech: [{ code: 'XD', name: 'Exercise', pof: '0', calc: `= 0 (no cashflow) · O(${UNDERLYING}, t) = ${f2(S)}`, stf: call ? 'Xa ← max(O(S, t) − OPS1, 0)' : 'Xa ← max(OPS1 − O(S, t), 0)' }], raw: [...md, e] });
    } else if (e.eventType === 'STD') {
      ev.push({ t: yearsSince(date), date, codes: ['STD'], comps: itm ? [{ label: 'Settlement received', v: pay, tone: 'p' }] : [], title: itm ? 'Settlement' : 'Nothing to settle', jump: 'Settlement',
        lead: itm
          ? `The seller pays ${f0(pay)}. After the ${f0(prem)} premium, ${c.w} ${pl >= 0 ? c.vb('makes', 'make') : c.vb('loses', 'lose')} ${f0(Math.abs(pl))}.`
          : `The exercise amount is zero, so the settlement pays nothing. The loss is the ${f0(prem)} premium, and no more.`,
        cause: 'Settlement (STD) pays the exercise amount fixed at XD, two days later. Cash settlement is assumed: the difference is paid instead of delivering shares.',
        state: [{ label: 'Exercise amount', before: f2(pay), after: '$0.00', fw: 600 }],
        mech: [{ code: 'STD', name: 'Settlement', pof: 'R(CNTRL) · Xa', calc: `= ${sf2(xa)} a share · ${Q} shares = ${sf2(pay)}`, stf: 'Xa ← 0 · contract ends' }], raw: [e] });
    }
  }
  ev.sort((a, b) => a.t - b.t);
  const xs: number[] = [];
  for (let i = 0; i <= 40; i++) xs.push(lo + ((hi - lo) * i) / 40);
  const ys = xs.map((x) => Q * (perShare(x) - Pm));
  return {
    ev, maxT: T + 0.03, role: `${c.Poss} side`, path: taxPath('OPTNS'), terms, scenario: { unitPrices: { [UNDERLYING]: { [ts(xd)]: S } } },
    story: call
      ? c.narr
        ? `Lena expects a company’s share price to rise. She pays ${f2(Pm)} a share for the right to buy ${Q} shares at ${f2(K)} in ${months} months.`
        : `You expect a company’s share price to rise. You pay ${f2(Pm)} a share for the right to buy ${Q} shares at ${f2(K)} in ${months} months.`
      : c.narr
        ? `Lena wants protection in case a company’s share price falls. She pays ${f2(Pm)} a share for the right to sell ${Q} shares at ${f2(K)} in ${months} months.`
        : `You want protection in case a company’s share price falls. You pay ${f2(Pm)} a share for the right to sell ${Q} shares at ${f2(K)} in ${months} months.`,
    note: 'An option uses ACTUS type OPTNS. Its lifecycle is short; what matters is how the payoff depends on the market price on one day.',
    legend: [{ label: 'Settlement', sw: PRI }, { label: 'Premium', sw: INT }],
    stats: [
      { label: 'Premium paid', raw: prem, fmt: f0 },
      { label: 'Payoff at expiry', raw: pay, fmt: f0 },
      { label: 'Profit or loss', raw: pl, fmt: sf0, fmtD: f0 },
      { label: 'Break-even price', raw: be, fmt: f2 },
    ],
    payoff: {
      label: 'Profit or loss at expiry',
      hint: `Drag the share price at expiry. The loss is capped at the premium; the gain grows as the price ${call ? 'rises above' : 'falls below'} the strike.`,
      lo, hi, step: 1, xs, ys, f: (x) => Q * (perShare(x) - Pm), at: S, be, xfmt: f2, yfmt: sf0, k: 'spot', sliderLabel: 'Share price at expiry',
    },
    sliders: [
      { k: 'qty', label: 'Shares covered', min: 100, max: 10000, step: 100, fmt: (v) => `${v} shares` },
      { k: 'strike', label: 'Strike price', min: 20, max: 300, step: 1, fmt: f2 },
      { k: 'premium', label: 'Premium a share', min: 0.5, max: 30, step: 0.5, fmt: f2 },
      { k: 'months', label: 'Time to expiry', min: 1, max: 24, step: 1, fmt: (v) => `${v} months` },
    ],
    segs: [{ k: 'kind', label: 'Type', opts: [['C', 'Call: right to buy'], ['P', 'Put: right to sell']] }],
  };
}
