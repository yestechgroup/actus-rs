// Callable (or puttable) bond: BNDCP over a bullet bond. The option to end
// the bond early can be used on any coupon date; when it is (an observed
// exercise, XD), the bond's remaining coupons are dropped and it is
// redeemed at the agreed price (STD).
import { evaluate, num, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, f0, f2, pcs, sf0, sf2, yrs } from '../format';
import { byDate, header, mech, pamLeg, pick } from './kit';
import { INT, PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

export function bndcp(t: FamTerms, c: Narr): Family {
  const call = t.kind !== 'P';
  const F = Number(t.face);
  const coupon = Number(t.coupon);
  const years = Number(t.years);
  const price = Number(t.price);
  const ex = Math.min(Number(t.ex), years - 1);
  const terms: Terms = {
    ...header('BNDCP', 'explorer-callable', 'RPA'),
    optionType: call ? 'C' : 'P',
    optionExerciseType: 'B',
    optionStrike1: String(price / 100),
    optionExerciseEndDate: ts(addM(years * 12 - 6)),
    settlementPeriod: 'P0D',
    contractStructure: [{ object: pamLeg('callable-bond', { notional: F, rate: coupon / 100, months: years * 12, cycle: 6 }), referenceRole: 'UDL', referenceType: 'CNT' }],
  };
  const scenario = ex > 0 ? { observedEvents: [{ eventType: 'XD', time: ts(addM(ex * 12)), payoff: '0' }] } : undefined;
  const events = evaluate(terms, scenario).events;
  const who = call ? 'The issuer' : c.W;
  const ev: FamEvent[] = [];
  let coupons = 0;
  let cum = 0;
  let back = 0;
  let k = 0;
  for (const g of byDate(events)) {
    const codes = g.events.map((e) => e.eventType);
    const ied = pick(g.events, 'IED');
    const ip = pick(g.events, 'IP');
    const xd = pick(g.events, 'XD');
    const std = pick(g.events, 'STD');
    const md = pick(g.events, 'MD');
    const ipV = ip ? num(ip.payoff) : 0;
    if (ied) {
      cum += num(ied.payoff);
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Bond bought', v: num(ied.payoff), tone: 'p' }], lineVal: cum, title: 'Bond bought',
        lead: `${c.W} ${c.vb('pays', 'pay')} ${f0(F)} for a ${years}-year bond paying ${pcs(coupon)}. ${call ? 'The issuer can repay it early' : `${c.W} can hand it back early`} on any coupon date, at ${price}% of face value.`,
        cause: `The bond and its option are one contract. The bond is an ordinary bullet bond; the option (${call ? 'a call held by the issuer' : 'a put held by the investor'}) can cut it short.`,
        state: [{ label: 'Face value held', before: '$0', after: f0(F), fw: 600 }, { label: call ? 'Issuer’s call' : 'Holder’s put', before: '—', after: `at ${price}%` }],
        mech: [mech('IED', 'Initial Exchange (bond)', 'R(CNTRL) · (−1) · NT', `= −1 · ${f0(F)} = ${sf2(num(ied.payoff))}`, 'Nt ← NT · Sd ← t')], raw: g.events });
      continue;
    }
    if (ip) {
      k += 1;
      coupons += ipV;
      cum += ipV;
    }
    if (xd && std) {
      const stdV = num(std.payoff);
      back = stdV;
      cum += stdV;
      ev.push({ t: g.t, date: g.date, codes, comps: [...(ip ? [{ label: 'Coupon', v: ipV, tone: 'i' as const }] : []), { label: 'Redemption', v: stdV, tone: 'p' }], lineVal: cum, title: call ? 'Bond called' : 'Bond put back', jump: call ? 'Called' : 'Put',
        lead: call
          ? `After paying the coupon, the issuer uses its call: rates have fallen and it can borrow more cheaply. ${c.W} ${c.vb('receives', 'receive')} ${f0(stdV)}, ${price}% of face, and ${c.vb('loses', 'lose')} the ${2 * (years - ex)} coupons still to come.`
          : `After the coupon, ${c.w} ${c.vb('uses', 'use')} the put: rates have risen and the money earns more elsewhere. The issuer repays ${f0(stdV)}, ${price}% of face.`,
        cause: 'The exercise (XD) is observed from outside: nothing in the terms says whether or when the option is used. It drops the bond’s later events, and settlement (STD) redeems it at the strike.',
        state: [{ label: 'Face value held', before: f0(F), after: '$0', fw: 600 }, { label: 'Coupons still to come', before: String(2 * (years - ex)), after: '0' }],
        mech: [...(ip ? [mech('IP', 'Interest Payment', 'Isc · (Ipac + Y(Sd, t) · Ipnr · Nt)', `= ${sf2(ipV)}`, 'Ipac ← 0')] : []), mech('XD', 'Exercise', '0', '= 0 (no cashflow)', 'Bond events after t dropped'), mech('STD', 'Settlement', 'R(CNTRL) · (OPS1 · Nt + Ipac)', `= ${(price / 100).toFixed(2)} · ${f0(F)} = ${sf2(stdV)}`, 'Nt ← 0 · contract ends')], raw: g.events });
      continue;
    }
    if (md) {
      const mdV = num(md.payoff);
      back = mdV;
      cum += mdV;
      ev.push({ t: g.t, date: g.date, codes, comps: [...(ip ? [{ label: 'Coupon', v: ipV, tone: 'i' as const }] : []), { label: 'Principal repaid', v: mdV, tone: 'p' }], lineVal: cum, title: 'Bond matures', jump: 'Maturity',
        lead: `The option was never used. The bond pays its last coupon and repays ${f0(mdV)} at par. In all ${c.w} ${c.vb('receives', 'receive')} ${f0(coupons)} of coupons.`,
        cause: 'Without an exercise the bond runs to its maturity date (MD), exactly as an ordinary bond would.',
        state: [{ label: 'Face value held', before: f0(F), after: '$0', fw: 600 }],
        mech: [...(ip ? [mech('IP', 'Interest Payment', 'Isc · (Ipac + Y(Sd, t) · Ipnr · Nt)', `= ${sf2(ipV)}`, 'Ipac ← 0')] : []), mech('MD', 'Maturity', 'R(CNTRL) · Nsc · Nt', `= ${sf2(mdV)}`, 'Nt ← 0 · contract ends')], raw: g.events });
      continue;
    }
    if (ip) {
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Coupon', v: ipV, tone: 'i' }], lineVal: cum, title: `Coupon ${k}`, jump: k === 1 ? 'First coupon' : null,
        lead: `The bond pays its half-yearly coupon of ${f2(ipV)}. ${call ? 'The issuer could call it today but does not.' : `${c.W} could put it back today but ${c.vb('keeps', 'keep')} it.`}`,
        cause: 'The bond’s coupon schedule (every 6 months) generated an interest payment (IP). Each coupon date is also a date the option could be used.',
        state: [{ label: 'Coupons received', before: f0(coupons - ipV), after: f0(coupons), fw: 600 }],
        mech: [mech('IP', 'Interest Payment', 'Isc · (Ipac + Y(Sd, t) · Ipnr · Nt)', `= ${sf2(ipV)}`, 'Ipac ← 0 · Sd ← t')], raw: g.events });
    }
  }
  return {
    ev, maxT: years, role: `${c.Poss} side (the holder)`, path: taxPath('BNDCP'), terms, scenario,
    story: call
      ? `${c.W} ${c.vb('buys', 'buy')} a ${f0(F)} bond paying ${pcs(coupon)} for ${yrs(years)}. The issuer can repay it early at ${price}% of face, and ${ex ? `does so after ${yrs(ex)}` : 'never does'}.`
      : `${c.W} ${c.vb('buys', 'buy')} a ${f0(F)} bond paying ${pcs(coupon)} for ${yrs(years)}, with the right to hand it back early at ${price}% of face. ${ex ? `${c.W} ${c.vb('uses', 'use')} it after ${yrs(ex)}.` : `${c.W} never ${c.vb('uses', 'use')} it.`}`,
    note: 'A bond with a call or put uses ACTUS type BNDCP: an ordinary bond plus an option that ends it early. Who uses the option changes the story, not the cashflows.',
    legend: [{ label: 'Principal', sw: PRI }, { label: 'Coupons', sw: INT }],
    stats: [
      { label: 'Coupons received', raw: coupons, fmt: f0 },
      { label: 'Repaid', raw: back, fmt: f0 },
      { label: 'Net result', raw: cum, fmt: sf0, fmtD: f0 },
      { label: 'Coupons if never used', raw: (F * coupon * years) / 100, fmt: f0 },
    ],
    line: { label: 'Cumulative net cashflow', fmt: sf0 },
    sliders: [
      { k: 'face', label: 'Bond bought', min: 10000, max: 5000000, step: 10000, fmt: f0 },
      { k: 'coupon', label: 'Coupon rate', min: 1, max: 12, step: 0.25, fmt: pcs },
      { k: 'years', label: 'Term', min: 2, max: 30, step: 1, fmt: yrs },
      { k: 'ex', label: call ? 'Called after' : 'Put back after', min: 0, max: years - 1, step: 1, fmt: (v) => (v ? yrs(Math.min(v, years - 1)) : 'Never') },
      { k: 'price', label: call ? 'Call price' : 'Put price', min: 90, max: 110, step: 0.5, fmt: (v) => `${v}% of face` },
    ],
    segs: [{ k: 'kind', label: 'Option', opts: [['C', 'Call: issuer can repay'], ['P', 'Put: holder can sell back']] }],
  };
}
