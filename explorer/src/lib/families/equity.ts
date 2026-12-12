// Start-up funding: the non-standard SAFE and ECN (equity convertible
// note) types. Both are settled by one observed trigger: a priced funding
// round (CNV) converts the investment into shares at the lower of the cap
// price and the discounted round price; a sale of the company (LIQ) pays
// the larger of the money in and its value as converted; a shutdown (DIS)
// returns the money. A convertible note also earns interest, converts
// with it, and is repaid at maturity if nothing happens first.
import { evaluate, num, ts, type EventDto, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addD, addM, f0, f2, pcs, sf2, yf30E360, yrs } from '../format';
import { byDate, header, mech, pick, START } from './kit';
import { INT, PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const SHARES = 'LUMEN-PREF';
const COMPANY = 'Lumen Labs';
const shareFmt = (v: number): string => Math.round(v).toLocaleString('en-US');
const ppsFmt = (v: number): string => `$${v.toFixed(4).replace(/0{1,2}$/, '')}`;

function runEquity(code: 'SAFE' | 'ECN', t: FamTerms, c: Narr): Family {
  const note = code === 'ECN';
  const I = Number(t.invest);
  const cap = Number(t.cap);
  const disc = Number(t.disc);
  const price = Number(t.price);
  const months = Number(t.months);
  const years = note ? Number(t.years) : 0;
  const rate = note ? Number(t.rate) : 0;
  const outcome = String(t.outcome);
  const capitalization = 10000000;
  const terms: Terms = {
    ...header(code, `explorer-${code.toLowerCase()}`, 'RPA'),
    notionalPrincipal: String(I),
    initialExchangeDate: ts(START()),
    valuationCap: String(cap),
    discountRate: String(disc / 100),
    capitalization: String(capitalization),
    postMoney: 'true',
    marketObjectCode: SHARES,
    ...(note ? { dayCountConvention: '30E360', nominalInterestRate: String(rate / 100), maturityDate: ts(addM(years * 12)) } : {}),
  };
  const when = addD(addM(months), 14);
  const triggered = outcome !== 'NONE' && (!note || months < years * 12);
  const scenario = triggered ? { observedEvents: [{ eventType: outcome, time: ts(when), payoff: outcome === 'DIS' ? '0' : String(price) }] } : undefined;
  const events = evaluate(terms, scenario).events;
  const ev: FamEvent[] = [];
  let shares = 0;
  let cash = 0;
  let value = I;
  let interest = 0;
  for (const g of byDate(events)) {
    const codes = g.events.map((e) => e.eventType);
    const ied = pick(g.events, 'IED');
    const trig: EventDto | undefined = pick(g.events, 'CNV') ?? pick(g.events, 'LIQ') ?? pick(g.events, 'DIS');
    if (ied) {
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Investment', v: num(ied.payoff), tone: 'p' }], lineVal: I, title: note ? 'Note signed' : 'SAFE signed',
        lead: note
          ? `${c.W} ${c.vb('lends', 'lend')} ${f0(I)} to ${COMPANY} at ${pcs(rate)} interest. Instead of being repaid, the loan is meant to turn into shares at the next funding round, with a ${pcs(disc)} discount or a ${f0(cap)} valuation cap.`
          : `${c.W} ${c.vb('invests', 'invest')} ${f0(I)} in ${COMPANY}. ${c.W} ${c.vb('gets', 'get')} no shares yet: the SAFE turns into shares at the next funding round, with a ${pcs(disc)} discount or a ${f0(cap)} valuation cap, whichever is better.`,
        cause: note
          ? 'The initial exchange (IED) lends the money. The note accrues interest like a loan until a trigger or its maturity.'
          : 'The initial exchange (IED) pays the investment. A SAFE has no interest and no maturity: it waits for a trigger.',
        state: [{ label: note ? 'Amount owed' : 'Investment outstanding', before: '$0', after: f0(I), fw: 600 }, { label: 'Shares held', before: '0', after: '0' }],
        mech: [mech('IED', 'Initial Exchange', 'R(CNTRL) · (−1) · NT', `= −1 · ${f0(I)} = ${sf2(num(ied.payoff))}`, 'Nt ← NT · Sd ← t')], raw: g.events });
      continue;
    }
    if (trig) {
      const type = trig.eventType;
      // The converting amount: the notional plus simple interest to the trigger.
      const amount = note ? I * (1 + (rate / 100) * yf30E360(START(), g.date)) : I;
      if (type === 'CNV') {
        shares = num(trig.deliveredQuantity);
        const pps = amount / shares;
        value = shares * price;
        interest = amount - I;
        ev.push({ t: g.t, date: g.date, codes, comps: [], lineVal: value, title: 'Converted at the round', jump: 'Funding round',
          lead: `${COMPANY} raises a priced round at ${ppsFmt(price)} a share. ${note ? `The note and its interest convert` : 'The SAFE converts'} into ${shareFmt(shares)} shares, about ${ppsFmt(pps)} each, ${pps < price * (1 - disc / 100) - 1e-9 ? 'the cap price' : 'the discounted round price'}. At the round price they are worth ${f0(value)}.`,
          cause: 'The funding round is a conversion trigger (CNV) observed from outside. The conversion price is the lower of the cap price (the cap divided by the shares outstanding, after the converting amount on a post-money cap) and the discounted round price.',
          state: [{ label: note ? 'Amount owed' : 'Investment outstanding', before: f0(note ? amount : I), after: '$0', fw: 600 }, { label: 'Shares held', before: '0', after: shareFmt(shares), fw: 600 }],
          mech: [mech('CNV', 'Conversion', '0 (shares are delivered instead of cash)', `shares = ${f0(amount)} / min(cap price, ${ppsFmt(price)} · (1 − ${pcs(disc)})) = ${shareFmt(shares)}`, 'Nt ← 0 · contract ends')], raw: g.events });
      } else {
        cash = num(trig.payoff);
        value = cash;
        interest = note ? amount - I : 0;
        ev.push({ t: g.t, date: g.date, codes, comps: [{ label: type === 'LIQ' ? 'Sale proceeds' : 'Money returned', v: cash, tone: 'p' }], lineVal: cash, title: type === 'LIQ' ? 'Company sold' : 'Company shuts down', jump: type === 'LIQ' ? 'Company sold' : 'Shutdown',
          lead: type === 'LIQ'
            ? `${COMPANY} is bought for ${ppsFmt(price)} a share before any round. ${c.W} ${c.vb('receives', 'receive')} ${f0(cash)}: the larger of the money ${note ? 'owed' : 'put in'} and what it would be worth converted at the cap price.`
            : `${COMPANY} closes before raising a round. In this reading ${c.w} ${c.vb('gets', 'get')} back ${f0(cash)}; in practice that depends on what is left once other creditors are paid.`,
          cause: type === 'LIQ'
            ? 'A sale of the company is a liquidity event (LIQ). The holder takes the better of cash back and the as-converted value at the cap price.'
            : 'A dissolution (DIS) ends the contract by returning the amount outstanding. The engine does not model who is paid first.',
          state: [{ label: note ? 'Amount owed' : 'Investment outstanding', before: f0(amount), after: '$0', fw: 600 }],
          mech: [mech(type, type === 'LIQ' ? 'Liquidity event' : 'Dissolution', type === 'LIQ' ? 'R(CNTRL) · max(amount, amount / cap price · O(t))' : 'R(CNTRL) · amount', `= ${sf2(cash)}`, 'Nt ← 0 · contract ends')], raw: g.events });
      }
      continue;
    }
    const ip = pick(g.events, 'IP');
    const md = pick(g.events, 'MD');
    if (md) {
      const ipV = ip ? num(ip.payoff) : 0;
      const mdV = num(md.payoff);
      cash = ipV + mdV;
      value = cash;
      interest = ipV;
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Interest', v: ipV, tone: 'i' }, { label: 'Principal', v: mdV, tone: 'p' }], lineVal: cash, title: 'Note repaid', jump: 'Maturity',
        lead: `No round happened before the note’s maturity, so ${COMPANY} repays it: ${f0(mdV)} with ${f0(ipV)} of interest. ${c.W} ${c.vb('gets', 'get')} no shares.`,
        cause: 'Without a trigger the note behaves as the loan it is: at maturity (MD) the principal is repaid with the interest accrued (IP).',
        state: [{ label: 'Amount owed', before: f0(cash), after: '$0', fw: 600 }],
        mech: [...(ip ? [mech('IP', 'Interest Payment', 'Isc · (Ipac + Y(IED, MD) · Ipnr · Nt)', `= ${sf2(ipV)}`, 'Ipac ← 0')] : []), mech('MD', 'Maturity', 'R(CNTRL) · Nt', `= ${sf2(mdV)}`, 'Nt ← 0 · contract ends')], raw: g.events });
    }
  }
  const endT = Math.max(...ev.map((x) => x.t), months / 12);
  return {
    ev, maxT: endT + 0.05, role: `${c.Poss} side (the investor)`, path: taxPath(code), terms, scenario,
    story: note
      ? `${c.W} ${c.vb('lends', 'lend')} ${f0(I)} to ${COMPANY}, a young company, on a ${years}-year convertible note. It is meant to become shares at the next funding round rather than be repaid.`
      : `${c.W} ${c.vb('backs', 'back')} ${COMPANY}, a young company, with ${f0(I)} on a SAFE: no price is set today, and the investment becomes shares when the company raises its next round.`,
    note: note
      ? 'A convertible note is not an ACTUS type: actus-rs adds it as the non-standard ECN, a PAM loan whose conversion is a delivery of shares.'
      : 'A SAFE is not an ACTUS type: actus-rs adds it as a non-standard extension, the first instrument whose settlement delivers shares instead of cash.',
    legend: [{ label: 'Investment and repayment', sw: PRI }, ...(note ? [{ label: 'Interest', sw: INT }] : [])],
    stats: [
      { label: 'Invested', raw: I, fmt: f0 },
      { label: 'Shares received', raw: shares, fmt: shareFmt },
      { label: shares ? 'Value at the round price' : 'Cash back', raw: value, fmt: f0 },
      { label: note ? 'Interest earned' : 'Multiple on the money', raw: note ? interest : value / I, fmt: note ? f0 : (v) => `${v.toFixed(2)}×` },
    ],
    line: { label: 'Value of the investment', fmt: f0, ref: I, refLabel: 'invested' },
    sliders: [
      { k: 'invest', label: 'Amount invested', min: 25000, max: 5000000, step: 25000, fmt: f0 },
      { k: 'cap', label: 'Valuation cap', min: 2000000, max: 50000000, step: 500000, fmt: f0 },
      { k: 'disc', label: 'Discount', min: 0, max: 40, step: 5, fmt: pcs },
      { k: 'price', label: outcome === 'LIQ' ? 'Sale price a share' : 'Round price a share', min: 0.1, max: 10, step: 0.05, fmt: f2 },
      { k: 'months', label: 'Trigger after', min: 1, max: 48, step: 1, fmt: (v) => `${v} months` },
      ...(note
        ? [
            { k: 'rate', label: 'Interest rate', min: 0, max: 12, step: 0.5, fmt: pcs },
            { k: 'years', label: 'Maturity', min: 1, max: 5, step: 1, fmt: yrs },
          ]
        : []),
    ],
    segs: [{ k: 'outcome', label: 'What happens', opts: [['CNV', 'Funding round'], ['LIQ', 'Company sold'], ['DIS', 'Shuts down'], ...(note ? ([['NONE', 'Nothing: repaid']] as [string, string][]) : [])] }],
  };
}

export const safe = (t: FamTerms, c: Narr): Family => runEquity('SAFE', t, c);
export const ecn = (t: FamTerms, c: Narr): Family => runEquity('ECN', t, c);
