// Bond with warrants: BNDWR, a bullet bond sold together with warrants on
// the issuer's shares (OPTNS). The two parts run independently: the bond
// pays its coupons and principal, and the warrants settle in cash at their
// expiry if the share price is above the strike.
import { evaluate, num, ts, type EventDto, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, f0, f2, pcs, sf0, sf2, yrs } from '../format';
import { byDate, header, mech, pamLeg, pick } from './kit';
import { INT, PRI, TXT, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const SHARE = 'EQ-HALDEN';

export function bndwr(t: FamTerms, c: Narr): Family {
  const F = Number(t.face);
  const coupon = Number(t.coupon);
  const years = Number(t.years);
  const W = Number(t.warrants);
  const K = Number(t.strike);
  const months = Math.min(Number(t.months), years * 12 - 1);
  const lo = Math.round(K * 0.5);
  const hi = Math.round(K * 2);
  const S = Math.min(hi, Math.max(lo, Number(t.spot)));
  const xd = addM(months);
  const warrant: Terms = {
    ...header('OPTNS', 'halden-warrants', 'BUY'),
    optionType: 'C',
    optionExerciseType: 'E',
    optionStrike1: String(K),
    maturityDate: ts(xd),
    quantity: String(W),
    deliverySettlement: 'S',
    settlementPeriod: 'P2D',
    contractStructure: [{ object: { marketObjectCode: SHARE }, referenceRole: 'UDL', referenceType: 'MOC' }],
  };
  const terms: Terms = {
    ...header('BNDWR', 'explorer-bond-warrant', 'RPA'),
    contractStructure: [
      { object: pamLeg('halden-bond', { notional: F, rate: coupon / 100, months: years * 12, cycle: 6 }), referenceRole: 'FIL', referenceType: 'CNT' },
      { object: warrant, referenceRole: 'SEL', referenceType: 'CNT' },
    ],
  };
  const run = (s: number): EventDto[] => evaluate(terms, { unitPrices: { [SHARE]: { [ts(xd)]: s } } }).events;
  const events = run(S);
  const payoffAt = (s: number): number => num(run(s).find((e) => e.eventType === 'STD')?.payoff);
  const ev: FamEvent[] = [];
  let coupons = 0;
  let cum = 0;
  let wpay = 0;
  let k = 0;
  for (const g of byDate(events)) {
    const codes = g.events.map((e) => e.eventType);
    const ied = pick(g.events, 'IED');
    const ip = pick(g.events, 'IP');
    const xdE = pick(g.events, 'XD');
    const std = pick(g.events, 'STD');
    const md = g.events.find((e) => e.eventType === 'MD' && num(e.payoff) !== 0);
    const ipV = ip ? num(ip.payoff) : 0;
    if (ip) {
      k += 1;
      coupons += ipV;
      cum += ipV;
    }
    if (ied) {
      cum += num(ied.payoff);
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Bond bought', v: num(ied.payoff), tone: 'p' }], lineVal: cum, title: 'Bond and warrants bought',
        lead: `${c.W} ${c.vb('pays', 'pay')} ${f0(F)} for a Halden Energy bond paying ${pcs(coupon)}, with ${W.toLocaleString('en-US')} warrants attached: the right to buy its shares at ${f2(K)} in ${months} months.`,
        cause: 'The package is two contracts: a bullet bond and a set of call options on the issuer’s shares. The warrants are why the coupon can be lower than on a plain bond.',
        state: [{ label: 'Face value held', before: '$0', after: f0(F), fw: 600 }, { label: 'Warrants held', before: '0', after: W.toLocaleString('en-US') }],
        mech: [mech('IED', 'Initial Exchange (bond)', 'R(CNTRL) · (−1) · NT', `= −1 · ${f0(F)} = ${sf2(num(ied.payoff))}`, 'Nt ← NT · Sd ← t')], raw: g.events });
    } else if (xdE) {
      ev.push({ t: g.t, date: g.date, codes, comps: [], lineVal: cum, title: 'Warrants expire', jump: 'Warrant expiry',
        lead: S > K
          ? `On the warrants’ expiry date Halden’s shares trade at ${f2(S)}, above the ${f2(K)} strike. Each warrant is worth ${f2(S - K)}: ${f0(W * (S - K))} in all, paid in cash.`
          : `On the warrants’ expiry date Halden’s shares trade at ${f2(S)}, below the ${f2(K)} strike. The warrants are worthless; the bond is not affected.`,
        cause: 'At the warrants’ maturity (MD) the exercise date (XD) observes the share price and fixes the amount owed. The bond carries on regardless.',
        state: [{ label: 'Share price (observed)', before: '—', after: f2(S), fw: 600 }, { label: 'Warrants held', before: W.toLocaleString('en-US'), after: '0' }],
        mech: [mech('XD', 'Exercise (warrants)', '0', `= 0 (no cashflow) · O(${SHARE}, t) = ${f2(S)}`, 'Xa ← max(O(S, t) − OPS1, 0)')], raw: g.events });
    } else if (std) {
      wpay = num(std.payoff);
      cum += wpay;
      ev.push({ t: g.t, date: g.date, codes, comps: wpay ? [{ label: 'Warrant settlement', v: wpay, tone: 'k' }] : [], lineVal: cum, title: wpay ? 'Warrants settled' : 'Nothing to settle', jump: 'Warrants settled',
        lead: wpay ? `The warrants settle: ${c.w} ${c.vb('receives', 'receive')} ${f0(wpay)} in cash, on top of the bond’s coupons.` : 'The warrants expired worthless, so nothing is paid. The bond’s coupons continue.',
        cause: 'Settlement (STD), two days after expiry, pays the warrants’ value: their quantity times the amount fixed at XD.',
        state: [{ label: 'Warrant value', before: f0(wpay), after: '$0', fw: 600 }],
        mech: [mech('STD', 'Settlement (warrants)', 'R(CNTRL) · QT · Xa', `= ${W} · ${f2(Math.max(0, S - K))} = ${sf2(wpay)}`, 'Xa ← 0 · warrants end')], raw: g.events });
    } else if (md) {
      const mdV = num(md.payoff);
      cum += mdV;
      ev.push({ t: g.t, date: g.date, codes: [...new Set(codes)], comps: [...(ip ? [{ label: 'Coupon', v: ipV, tone: 'i' as const }] : []), { label: 'Principal repaid', v: mdV, tone: 'p' }], lineVal: cum, title: 'Bond matures', jump: 'Maturity',
        lead: `The bond repays ${f0(mdV)}. In all ${c.w} ${c.vb('receives', 'receive')} ${f0(coupons)} of coupons and ${f0(wpay)} from the warrants.`,
        cause: 'At maturity (MD) the bond repays its principal. The warrant’s exercise never touched it: the two parts are independent.',
        state: [{ label: 'Face value held', before: f0(F), after: '$0', fw: 600 }],
        mech: [...(ip ? [mech('IP', 'Interest Payment', 'Isc · (Ipac + Y(Sd, t) · Ipnr · Nt)', `= ${sf2(ipV)}`, 'Ipac ← 0')] : []), mech('MD', 'Maturity', 'R(CNTRL) · Nsc · Nt', `= ${sf2(mdV)}`, 'Nt ← 0 · contract ends')], raw: g.events });
    } else if (ip) {
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Coupon', v: ipV, tone: 'i' }], lineVal: cum, title: `Coupon ${k}`, jump: k === 1 ? 'First coupon' : null,
        lead: `The bond pays its half-yearly coupon of ${f2(ipV)}. Coupons so far: ${f0(coupons)}.`,
        cause: 'The bond’s coupon schedule (every 6 months) generated an interest payment (IP).',
        state: [{ label: 'Coupons received', before: f0(coupons - ipV), after: f0(coupons), fw: 600 }],
        mech: [mech('IP', 'Interest Payment', 'Isc · (Ipac + Y(Sd, t) · Ipnr · Nt)', `= ${sf2(ipV)}`, 'Ipac ← 0 · Sd ← t')], raw: g.events });
    }
  }
  const xs: number[] = [];
  for (let i = 0; i <= 40; i++) xs.push(lo + ((hi - lo) * i) / 40);
  const ys = xs.map(payoffAt);
  return {
    ev, maxT: years, role: `${c.Poss} side (the holder)`, path: taxPath('BNDWR'), terms, scenario: { unitPrices: { [SHARE]: { [ts(xd)]: S } } },
    story: `${c.W} ${c.vb('buys', 'buy')} a ${f0(F)} Halden Energy bond paying ${pcs(coupon)} for ${yrs(years)}. It comes with ${W.toLocaleString('en-US')} warrants to buy Halden shares at ${f2(K)}, a share in the company’s success on top of the coupons.`,
    note: 'A bond with warrants uses ACTUS type BNDWR: a bond and options on the issuer’s shares, evaluated side by side. Using the warrants does not end the bond.',
    legend: [{ label: 'Principal', sw: PRI }, { label: 'Coupons', sw: INT }, { label: 'Warrants', sw: TXT }],
    stats: [
      { label: 'Coupons received', raw: coupons, fmt: f0 },
      { label: 'Warrant payout', raw: wpay, fmt: f0 },
      { label: 'Net result', raw: cum, fmt: sf0, fmtD: f0 },
      { label: 'Share price at expiry', raw: S, fmt: f2 },
    ],
    payoff: {
      label: 'Warrant payout at expiry', hint: 'Drag the share price on the warrants’ expiry date. Below the strike they pay nothing; above it, every dollar adds a dollar a warrant.',
      lo, hi, step: 0.5, xs, ys, f: payoffAt, at: S, be: K, xfmt: f2, yfmt: f0, k: 'spot', sliderLabel: 'Share price at expiry',
    },
    line: { label: 'Cumulative net cashflow', fmt: sf0 },
    sliders: [
      { k: 'face', label: 'Bond bought', min: 10000, max: 5000000, step: 10000, fmt: f0 },
      { k: 'coupon', label: 'Coupon rate', min: 0, max: 10, step: 0.25, fmt: pcs },
      { k: 'years', label: 'Term', min: 2, max: 15, step: 1, fmt: yrs },
      { k: 'warrants', label: 'Warrants', min: 100, max: 50000, step: 100, fmt: (v) => v.toLocaleString('en-US') },
      { k: 'strike', label: 'Strike price', min: 5, max: 200, step: 1, fmt: f2 },
      { k: 'months', label: 'Warrants expire after', min: 3, max: 60, step: 1, fmt: (v) => `${v} months` },
    ],
  };
}
