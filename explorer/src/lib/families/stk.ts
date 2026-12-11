// Shares: STK bought at PRD, quarterly dividends observed from a dividend
// series (DV), sold at TD at the observed market price.
import { evaluate, num, parseTs, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addD, addM, f0, f2, pcs, sf2, yearsSince, yrs } from '../format';
import { INT, TXT, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const PRICE = 'EQ-PRICE';
const DIVIDEND = 'EQ-DIVIDEND';

/** The illustrative share price path: a trend with two cycles. */
export const sharePrice = (price: number, growth: number, tt: number): number =>
  price * (1 + growth / 100) ** tt * (1 + 0.07 * Math.sin(tt * 2.6) + 0.03 * Math.sin(tt * 7.1));

export function stk(t: FamTerms, c: Narr): Family {
  const shares = Number(t.shares);
  const price = Number(t.price);
  const dy = Number(t.dy);
  const growth = Number(t.growth);
  const years = Number(t.years);
  const q = years * 4;
  const px = (tt: number) => sharePrice(price, growth, tt);
  const start = addM(0);
  const sold = addD(addM(q * 3), 1);
  const terms: Terms = {
    contractType: 'STK',
    contractID: 'explorer-shares',
    contractRole: 'RPA',
    currency: 'USD',
    contractDealDate: ts(start),
    statusDate: ts(addD(start, -1)),
    purchaseDate: ts(start),
    priceAtPurchaseDate: String(price),
    quantity: String(shares),
    marketObjectCode: PRICE,
    terminationDate: ts(sold),
  };
  const divs: Record<string, number> = {};
  if (dy > 0) {
    terms.cycleOfDividend = 'P3ML0';
    terms.cycleAnchorDateOfDividend = ts(addM(3));
    terms.marketObjectCodeOfDividends = DIVIDEND;
    for (let k = 1; k <= q; k++) divs[ts(addM(k * 3))] = (px(k / 4) * dy) / 100 / 4;
  }
  const pT = px(years);
  const scenario = { unitPrices: { [PRICE]: { [ts(sold)]: pT }, ...(dy > 0 ? { [DIVIDEND]: divs } : {}) } };
  const events = evaluate(terms, scenario).events;

  const ev: FamEvent[] = [];
  const cost = shares * price;
  let received = 0;
  let prev = price;
  let firstDv = true;
  let k = 0;
  let sale = 0;
  for (const e of events) {
    const date = parseTs(e.eventDate);
    const tt = yearsSince(date);
    const payoff = num(e.payoff);
    if (e.eventType === 'PRD') {
      ev.push({ t: 0, date, codes: ['PRD'], comps: [{ label: 'Shares bought', v: payoff, tone: 'k' }], lineVal: cost, title: 'Shares bought',
        lead: `${c.W} ${c.vb('buys', 'buy')} ${shares} shares at ${f2(price)} each, paying ${f0(-payoff)}.`,
        cause: 'The purchase date (PRD) is when the agreed price is paid. A stock contract carries almost no state of its own: its value comes from the market price, which ACTUS treats as an observed risk factor.',
        state: [{ label: 'Shares held', before: '0', after: String(shares), fw: 600 }, { label: 'Market price', before: '—', after: f2(price) }],
        mech: [{ code: 'PRD', name: 'Purchase', pof: 'R(CNTRL) · (−1) · QT · PPRD', calc: `= −1 · ${shares} · ${f2(price)} = ${sf2(payoff)}`, stf: 'Sd ← t' }], raw: [e] });
    } else if (e.eventType === 'DV') {
      k += 1;
      const pt = px(tt);
      const mv = shares * pt;
      const dps = payoff / shares;
      received += payoff;
      ev.push({ t: tt, date, codes: ['DV'], comps: [{ label: 'Dividend received', v: payoff, tone: 'i' }], lineVal: mv, title: `Dividend ${k} of ${q}`, jump: firstDv ? 'First dividend' : null,
        lead: `The company pays ${f2(dps)} a share, so ${c.w} ${c.vb('receives', 'receive')} ${f2(payoff)}. At today’s price of ${f2(pt)} the holding is worth ${f0(mv)}.`,
        cause: `The dividend schedule (every 3 months) generated a dividend payment. The amount is whatever the company declares, observed as a market input; this example assumes a ${pcs(dy)} yield.`,
        state: [{ label: 'Market price', before: f2(prev), after: f2(pt), fw: 600 }, { label: 'Value of holding', before: f0(shares * prev), after: f0(mv) }],
        mech: [{ code: 'DV', name: 'Dividend Payment', pof: 'R(CNTRL) · QT · O(DVMO, t)', calc: `= 1 · ${shares} · ${f2(dps)} = ${sf2(payoff)}`, stf: 'Sd ← t' }], raw: [e] });
      firstDv = false;
      prev = pt;
    } else if (e.eventType === 'TD') {
      sale = payoff;
      const ret = ((sale + received - cost) / cost) * 100;
      ev.push({ t: years + 0.001, date, codes: ['TD'], comps: [{ label: 'Shares sold', v: payoff, tone: 'k' }], lineVal: 0, title: 'Shares sold', jump: 'Shares sold',
        lead: `${c.W} ${c.vb('sells', 'sell')} at ${f2(pT)} a share for ${f0(sale)}. With ${f0(received)} of dividends, the total return is ${ret.toFixed(1)}% on the ${f0(cost)} invested.`,
        cause: 'Selling is a termination event (TD) at the market price on the day. Nothing in the contract fixes that price: it comes entirely from the market.',
        state: [{ label: 'Shares held', before: String(shares), after: '0', fw: 600 }, { label: 'Market price', before: f2(pT), after: f2(pT) }],
        mech: [{ code: 'TD', name: 'Termination', pof: 'R(CNTRL) · QT · O(MOC, t)', calc: `= ${shares} · ${f2(pT)} = ${sf2(payoff)}`, stf: 'Contract ends' }], raw: [e] });
    }
  }
  const ret = ((sale + received - cost) / cost) * 100;
  return {
    ev, maxT: years, role: `${c.Poss} side`, path: taxPath('STK'), terms, scenario,
    story: c.narr
      ? `Daniel buys ${shares} shares in a listed company at ${f2(price)} each. The company pays a dividend every quarter, and after ${yrs(years)} he sells at the market price.`
      : `You buy ${shares} shares in a listed company at ${f2(price)} each. The company pays a dividend every quarter, and after ${yrs(years)} you sell at the market price.`,
    note: 'A share holding uses ACTUS type STK. The contract fixes almost nothing: dividends and the sale price come from the market, so the price path here is illustrative.',
    legend: [{ label: 'Purchase and sale', sw: TXT }, { label: 'Dividends', sw: INT }],
    stats: [
      { label: 'Purchase cost', raw: cost, fmt: f0 },
      { label: 'Dividends received', raw: received, fmt: f0 },
      { label: 'Sale proceeds', raw: sale, fmt: f0 },
      { label: 'Total return', raw: ret, fmt: (v) => `${v.toFixed(1)}%` },
    ],
    line: { label: 'Value of holding', fmt: f0, ref: cost, refLabel: 'purchase cost' },
    sliders: [
      { k: 'shares', label: 'Shares bought', min: 10, max: 2000, step: 10, fmt: (v) => `${v} shares` },
      { k: 'price', label: 'Price a share', min: 5, max: 300, step: 1, fmt: f2 },
      { k: 'dy', label: 'Dividend yield', min: 0, max: 8, step: 0.25, fmt: pcs },
      { k: 'growth', label: 'Share price trend', min: -10, max: 15, step: 0.5, fmt: (v) => `${v > 0 ? '+' : ''}${v}% a year` },
      { k: 'years', label: 'Held for', min: 1, max: 10, step: 1, fmt: yrs },
    ],
  };
}
