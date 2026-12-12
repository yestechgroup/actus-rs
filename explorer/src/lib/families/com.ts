// Gold holding: COM bought at a price and sold later at whatever the market
// pays. The sale price is an observation of the gold price (the market
// object of the contract), so the payoff curve comes from the engine too.
import { evaluate, num, parseTs, ts, type EventDto, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, f0, f2, sf0, sf2 } from '../format';
import { header, mech, START } from './kit';
import { TXT, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const GOLD = 'XAU-USD';

export function com(t: FamTerms, c: Narr): Family {
  const oz = Number(t.oz);
  const price = Number(t.price);
  const months = Number(t.months);
  const lo = Math.round(price * 0.5);
  const hi = Math.round(price * 1.6);
  const sale = Math.min(hi, Math.max(lo, Number(t.sale)));
  const start = START();
  const end = addM(months);
  const terms: Terms = {
    ...header('COM', 'explorer-gold', 'RPA'),
    purchaseDate: ts(start),
    priceAtPurchaseDate: String(price),
    quantity: String(oz),
    unit: 'TOZ',
    marketObjectCode: GOLD,
    terminationDate: ts(end),
  };
  const run = (p: number): EventDto[] => evaluate(terms, { unitPrices: { [GOLD]: { [ts(end)]: p } } }).events;
  const events = run(sale);
  const cost = oz * price;
  const proceeds = (p: number): number => num(run(p).find((e) => e.eventType === 'TD')?.payoff);
  const got = proceeds(sale);
  const pl = got - cost;
  const ev: FamEvent[] = [];
  for (const e of events) {
    const date = parseTs(e.eventDate);
    if (e.eventType === 'PRD') {
      ev.push({ t: 0, date, codes: ['PRD'], comps: [{ label: 'Gold bought', v: num(e.payoff), tone: 'k' }], lineVal: cost, title: 'Gold bought',
        lead: `${c.W} ${c.vb('buys', 'buy')} ${oz} troy ounces of gold at ${f2(price)} an ounce, paying ${f0(cost)}.`,
        cause: 'The purchase date (PRD) is when the agreed price is paid. A commodity holding pays nothing while it is held: no interest, no dividends.',
        state: [{ label: 'Ounces held', before: '0', after: String(oz), fw: 600 }, { label: 'Gold price', before: '—', after: f2(price) }],
        mech: [mech('PRD', 'Purchase', 'R(CNTRL) · (−1) · QT · PPRD', `= −1 · ${oz} · ${f2(price)} = ${sf2(num(e.payoff))}`, 'Sd ← t')], raw: [e] });
    } else if (e.eventType === 'TD') {
      ev.push({ t: months / 12, date, codes: ['TD'], comps: [{ label: 'Gold sold', v: num(e.payoff), tone: 'k' }], lineVal: got, title: 'Gold sold', jump: 'Gold sold',
        lead: `${c.W} ${c.vb('sells', 'sell')} at ${f2(sale)} an ounce for ${f0(got)}: ${pl >= 0 ? 'a gain' : 'a loss'} of ${f0(Math.abs(pl))} on the ${f0(cost)} paid${pl ? `, ${((pl / cost) * 100).toFixed(1)}%` : ''}.`,
        cause: 'The termination (TD) sells at the market price observed on the day. Nothing in the contract sets that price: the whole result depends on it.',
        state: [{ label: 'Ounces held', before: String(oz), after: '0', fw: 600 }, { label: 'Gold price (observed)', before: f2(price), after: f2(sale), fw: 600 }],
        mech: [mech('TD', 'Termination', 'R(CNTRL) · QT · O(MOC, t)', `= ${oz} · ${f2(sale)} = ${sf2(num(e.payoff))}`, 'Contract ends')], raw: [e] });
    }
  }
  const xs: number[] = [];
  for (let i = 0; i <= 40; i++) xs.push(lo + ((hi - lo) * i) / 40);
  const ys = xs.map((x) => proceeds(x) - cost);
  return {
    ev, maxT: months / 12 + 0.02, role: `${c.Poss} side`, path: taxPath('COM'), terms, scenario: { unitPrices: { [GOLD]: { [ts(end)]: sale } } },
    story: `${c.W} ${c.vb('buys', 'buy')} ${oz} ounces of gold at ${f2(price)} an ounce as a store of value, and ${c.vb('sells', 'sell')} after ${months} months at the market price.`,
    note: 'A gold holding uses ACTUS type COM. Like a share without dividends, its only cashflows are the purchase and the sale, and the sale price comes from the market.',
    legend: [{ label: 'Purchase and sale', sw: TXT }],
    stats: [
      { label: 'Purchase cost', raw: cost, fmt: f0 },
      { label: 'Sale proceeds', raw: got, fmt: f0 },
      { label: 'Gain or loss', raw: pl, fmt: sf0, fmtD: f0 },
      { label: 'Return', raw: (pl / cost) * 100, fmt: (v) => `${v.toFixed(1)}%` },
    ],
    payoff: {
      label: 'Gain or loss at the sale', hint: 'Drag the gold price on the day of the sale. Every dollar on the price is a dollar an ounce on the result.',
      lo, hi, step: 10, xs, ys, f: (x) => proceeds(x) - cost, at: sale, be: price, xfmt: f2, yfmt: sf0, k: 'sale', sliderLabel: 'Gold price at the sale',
    },
    sliders: [
      { k: 'oz', label: 'Ounces bought', min: 1, max: 1000, step: 1, fmt: (v) => `${v} oz` },
      { k: 'price', label: 'Purchase price', min: 500, max: 5000, step: 10, fmt: f2 },
      { k: 'months', label: 'Held for', min: 1, max: 60, step: 1, fmt: (v) => `${v} months` },
    ],
  };
}
