// Perpetual bond: PBN pays coupons forever and never repays its principal.
// The only way out is to sell: a termination (TD) at the market price.
import { evaluate, num, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, f0, f2, pcs, sf0, sf2, yrs } from '../format';
import { byDate, header, mech, pick, START } from './kit';
import { INT, TXT, type FamEvent, type FamTerms, type Family, type Narr } from './types';

export function pbn(t: FamTerms, c: Narr): Family {
  const F = Number(t.face);
  const coupon = Number(t.coupon);
  const years = Number(t.years);
  const price = Number(t.price);
  const sale = (F * price) / 100;
  const terms: Terms = {
    ...header('PBN', 'explorer-perpetual', 'RPA'),
    dayCountConvention: '30E360',
    initialExchangeDate: ts(START()),
    notionalPrincipal: String(F),
    nominalInterestRate: String(coupon / 100),
    cycleOfInterestPayment: 'P6ML0',
    cycleAnchorDateOfInterestPayment: ts(addM(6)),
    terminationDate: ts(addM(years * 12)),
    priceAtTerminationDate: String(sale),
  };
  const events = evaluate(terms).events;
  const ev: FamEvent[] = [];
  let cum = 0;
  let coupons = 0;
  let k = 0;
  for (const g of byDate(events)) {
    const codes = g.events.map((e) => e.eventType);
    const ied = pick(g.events, 'IED');
    const ip = pick(g.events, 'IP');
    const td = pick(g.events, 'TD');
    if (ied) {
      cum += num(ied.payoff);
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Bond bought', v: num(ied.payoff), tone: 'k' }], lineVal: cum, title: 'Bond bought',
        lead: `${c.W} ${c.vb('pays', 'pay')} ${f0(F)} for a bond paying ${pcs(coupon)} a year, in two coupons. It has no maturity date: the issuer never has to repay it.`,
        cause: 'The initial exchange date (IED) is when the bond is paid for. A perpetual bond has every term of an ordinary bond except the maturity date.',
        state: [{ label: 'Face value held', before: '$0', after: f0(F), fw: 600 }, { label: 'Maturity date', before: '—', after: 'none' }],
        mech: [mech('IED', 'Initial Exchange', 'R(CNTRL) · (−1) · NT', `= −1 · ${f2(F)} = ${sf2(num(ied.payoff))}`, 'Nt ← NT · Sd ← t')], raw: g.events });
      continue;
    }
    const ipV = ip ? num(ip.payoff) : 0;
    if (td) {
      const tdV = num(td.payoff);
      coupons += ipV;
      cum += ipV + tdV;
      ev.push({ t: g.t, date: g.date, codes, comps: [...(ip ? [{ label: 'Last coupon', v: ipV, tone: 'i' as const }] : []), { label: 'Bond sold', v: tdV, tone: 'k' }], lineVal: cum, title: 'Bond sold', jump: 'Bond sold',
        lead: `${c.W} ${c.vb('sells', 'sell')} the bond for ${f0(tdV)}, ${price}% of its face value${ip ? `, after collecting the last coupon of ${f2(ipV)}` : ''}. In all ${c.w} ${c.vb('gets', 'get')} back ${f0(coupons + tdV)} for the ${f0(F)} paid: ${sf0(cum)}.`,
        cause: 'Since the issuer never repays, a holder who wants the money back sells. The termination (TD) pays the price agreed on the day, which depends on interest rates at the time, not on the terms.',
        state: [{ label: 'Face value held', before: f0(F), after: '$0', fw: 600 }],
        mech: [...(ip ? [mech('IP', 'Interest Payment', 'Isc · (Ipac + Y(Sd, t) · Ipnr · Nt)', `= ${sf2(ipV)}`, 'Ipac ← 0 · Sd ← t')] : []), mech('TD', 'Termination', 'R(CNTRL) · (PTD + Ipac)', `= ${sf2(tdV)}`, 'Nt ← 0 · contract ends')], raw: g.events });
      continue;
    }
    if (ip) {
      k += 1;
      coupons += ipV;
      cum += ipV;
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Coupon', v: ipV, tone: 'i' }], lineVal: cum, title: `Coupon ${k}`, jump: k === 1 ? 'First coupon' : cum >= 0 && cum - ipV < 0 ? 'Paid back' : null,
        lead: `The issuer pays the half-yearly coupon of ${f2(ipV)}. Coupons so far: ${f0(coupons)}, ${((coupons / F) * 100).toFixed(1)}% of the price paid.`,
        cause: 'The coupon schedule (every 6 months) generated an interest payment (IP). For a perpetual bond this schedule runs for ever; it only stops here because the bond is sold.',
        state: [{ label: 'Face value held', before: f0(F), after: f0(F) }, { label: 'Coupons received', before: f0(coupons - ipV), after: f0(coupons), fw: 600 }],
        mech: [mech('IP', 'Interest Payment', 'Isc · (Ipac + Y(Sd, t) · Ipnr · Nt)', `= ${sf2(ipV)}`, 'Ipac ← 0 · Sd ← t')], raw: g.events });
    }
  }
  return {
    ev, maxT: years, role: `${c.Poss} side (the holder)`, path: taxPath('PBN'), terms,
    story: `${c.W} ${c.vb('buys', 'buy')} a ${f0(F)} perpetual bond paying ${pcs(coupon)} a year. It will never be repaid, so after ${yrs(years)} ${c.w} ${c.vb('sells', 'sell')} it in the market at ${price}% of face value.`,
    note: 'A perpetual bond uses ACTUS type PBN: a bullet bond (PAM) with no maturity, so its coupon schedule is open-ended and there is no repayment event.',
    legend: [{ label: 'Purchase and sale', sw: TXT }, { label: 'Coupons', sw: INT }],
    stats: [
      { label: 'Price paid', raw: F, fmt: f0 },
      { label: 'Coupons received', raw: coupons, fmt: f0 },
      { label: 'Sale proceeds', raw: sale, fmt: f0 },
      { label: 'Net result', raw: cum, fmt: sf0, fmtD: f0 },
    ],
    line: { label: 'Cumulative net cashflow', fmt: sf0 },
    sliders: [
      { k: 'face', label: 'Bond bought', min: 10000, max: 1000000, step: 10000, fmt: f0 },
      { k: 'coupon', label: 'Coupon rate', min: 1, max: 10, step: 0.25, fmt: pcs },
      { k: 'years', label: 'Held for', min: 1, max: 30, step: 1, fmt: yrs },
      { k: 'price', label: 'Sale price', min: 50, max: 130, step: 1, fmt: (v) => `${v}% of face` },
    ],
  };
}
