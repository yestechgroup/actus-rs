// Interest rate swap: SWAPS of two PAM legs on the same notional, the first
// floating (quarterly rate resets against an observed rate path), the second
// fixed, from the side that receives the first leg (RFL), i.e. pays fixed.
// Net settlement (DS = S) gives the cash that moves; the same contract under
// DS = D gives each leg's payment for the breakdown.
import { evaluate, num, parseTs, ts, type EventDto, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addD, addM, f0, pc, pcs, sf0, sf2, yearsSince, yrs } from '../format';
import { INT, PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const REF = 'SOFR-3M';

/** The illustrative floating rate path (fraction) at quarter `i`. */
export const floatingRate = (float0: number, i: number): number =>
  Math.max(0.001, (float0 + 0.9 * Math.sin(i / 3.2) + 0.35 * Math.sin(i / 1.3) + 0.04 * i) / 100);

export function swaps(t: FamTerms, c: Narr): Family {
  const N = Number(t.notional);
  const fixed = Number(t.fixed);
  const float0 = Number(t.float0);
  const years = Number(t.years);
  const q = years * 4;
  const f = fixed / 100;
  const fl: number[] = [];
  for (let i = 0; i <= q; i++) fl.push(floatingRate(float0, i));
  const start = addM(0);
  const leg = (rate: number, extra: Terms): Terms => ({
    contractType: 'PAM',
    contractDealDate: ts(start),
    statusDate: ts(addD(start, -1)),
    initialExchangeDate: ts(start),
    maturityDate: ts(addM(q * 3)),
    notionalPrincipal: String(N),
    nominalInterestRate: String(rate),
    currency: 'USD',
    dayCountConvention: '30E360',
    cycleOfInterestPayment: 'P3ML0',
    cycleAnchorDateOfInterestPayment: ts(addM(3)),
    ...extra,
  });
  const terms: Terms = {
    contractType: 'SWAPS',
    contractID: 'explorer-swap',
    contractRole: 'RFL',
    currency: 'USD',
    contractDealDate: ts(start),
    statusDate: ts(addD(start, -1)),
    deliverySettlement: 'S',
    contractStructure: [
      { object: leg(fl[0], { cycleOfRateReset: 'P3ML0', cycleAnchorDateOfRateReset: ts(addM(3)), marketObjectCodeOfRateReset: REF, rateMultiplier: '1', rateSpread: '0' }), referenceRole: 'FIL', referenceType: 'CNT' },
      { object: leg(f, {}), referenceRole: 'SEL', referenceType: 'CNT' },
    ],
  };
  const series: Record<string, number> = {};
  for (let k = 1; k < q; k++) series[ts(addM(k * 3))] = fl[k];
  const scenario = { rates: { [REF]: series } };
  const net = evaluate(terms, scenario).events;
  const gross = evaluate({ ...terms, deliverySettlement: 'D' }, scenario).events;
  // Leg payments by date: the first leg's state carries a positive notional.
  const legIp = new Map<string, { float: EventDto; fixed: EventDto }>();
  for (const e of gross) {
    if (e.eventType !== 'IP') continue;
    const entry = legIp.get(e.eventDate) ?? ({} as { float: EventDto; fixed: EventDto });
    if (num(e.notionalPrincipal) > 0) entry.float = e;
    else entry.fixed = e;
    legIp.set(e.eventDate, entry);
  }

  const ev: FamEvent[] = [];
  let fixT = 0;
  let flT = 0;
  let wins = 0;
  let wasNeg = false;
  let crossed = false;
  let k = 0;
  let curFloat = fl[0];
  for (const e of net) {
    const date = parseTs(e.eventDate);
    const tt = yearsSince(date);
    if (e.eventType === 'IED') {
      ev.push({ t: 0, date, codes: ['IED'], comps: [], lineVal: curFloat, title: 'Swap agreed',
        lead: `The swap starts. The ${f0(N)} notional is only used to size the payments: under net settlement the two legs’ notionals cancel, so no money moves today.`,
        cause: 'ACTUS models this swap as two legs on the same notional, each a contract in its own right: one pays a fixed rate, the other a floating rate reset every quarter.',
        state: [{ label: 'Fixed rate (leg 2)', before: '—', after: pc(f), fw: 600 }, { label: 'Floating rate (leg 1)', before: '—', after: pc(curFloat), fw: 600 }],
        mech: [{ code: 'IED', name: 'Initial Exchange, both legs merged', pof: 'Σ legs: R(CNTRL) · (−1) · NT', calc: `= ${f0(N)} − ${f0(N)} = $0.00`, stf: 'Ipnr₁ ← floating rate · Ipnr₂ ← fixed rate · Sd ← t' }], raw: [e] });
    } else if (e.eventType === 'IP') {
      k += 1;
      const legs = legIp.get(e.eventDate);
      const la = legs?.float ? num(legs.float.payoff) : 0;
      const fa = legs?.fixed ? -num(legs.fixed.payoff) : 0;
      const netPay = num(e.payoff);
      const before = flT - fixT;
      fixT += fa;
      flT += la;
      if (netPay > 0) wins++;
      const firstWin = netPay > 0 && wasNeg && !crossed;
      if (firstWin) crossed = true;
      if (netPay <= 0) wasNeg = true;
      const applied = num(legs?.float?.nominalInterestRate) || curFloat;
      ev.push({ t: tt, date, codes: ['IP₁', 'IP₂'], comps: [{ label: 'Fixed leg paid', v: -fa, tone: 'i' }, { label: 'Floating leg received', v: la, tone: 'p' }], lineVal: applied, title: `Settlement ${k} of ${q}`, jump: firstWin ? 'Floating overtakes fixed' : null,
        lead: `${c.W} ${c.vb('owes', 'owe')} ${f0(fa)} at the fixed ${pc(f)} and ${c.vb('is', 'are')} owed ${f0(la)} at the floating ${pc(applied)}. Only the difference changes hands: ${c.w} ${netPay >= 0 ? c.vb('receives', 'receive') : c.vb('pays', 'pay')} ${f0(Math.abs(netPay))}.`,
        cause: 'Both legs share a quarterly interest payment schedule. ACTUS evaluates each leg separately and the swap merges their payoffs; with net settlement only the difference is paid.',
        state: [{ label: 'Floating rate applied', before: pc(applied), after: pc(applied) }, { label: 'Net result so far', before: sf0(before), after: sf0(flT - fixT), fw: 600 }],
        mech: [
          { code: 'IP₁', name: 'Interest Payment, floating leg', pof: 'R(CNTRL) · Y(Sd, t) · Ipnr · Nt', calc: `= 1 · 0.25 · ${applied.toFixed(4)} · ${f0(N)} = ${sf2(la)}`, stf: 'Ipac ← 0 · Sd ← t' },
          { code: 'IP₂', name: 'Interest Payment, fixed leg', pof: 'R(CNTRL) · Y(Sd, t) · Ipnr · Nt', calc: `= −1 · 0.25 · ${f.toFixed(4)} · ${f0(N)} = ${sf2(-fa)}`, stf: 'Ipac ← 0 · Sd ← t' },
          { code: 'IP', name: 'Net settlement (DS = S)', pof: 'IP₁ + IP₂', calc: `= ${sf2(la)} ${fa >= 0 ? '−' : '+'} ${f0(Math.abs(fa))} = ${sf2(netPay)}`, stf: 'Merged event' },
        ], raw: [e, ...(legs?.float ? [legs.float] : []), ...(legs?.fixed ? [legs.fixed] : [])] });
    } else if (e.eventType === 'RR') {
      const nr = num(e.nominalInterestRate);
      const up = nr > f;
      ev.push({ t: tt + 0.001, date, codes: ['RR'], comps: [], lineVal: nr, title: 'Floating rate reset', jump: k === 1 ? 'First rate reset' : null,
        lead: `The floating rate for the next quarter is set at ${pc(nr)}, ${up ? 'above' : 'below'} the fixed ${pc(f)}. At the next settlement ${c.w} will ${up ? 'receive' : 'pay'} the difference. No money moves now.`,
        cause: 'The rate reset schedule on the floating leg observes the market reference rate every quarter. The rate path here is illustrative, not market data.',
        state: [{ label: 'Floating rate (leg 1)', before: pc(curFloat), after: pc(nr), fw: 600 }, { label: 'Fixed rate (leg 2)', before: pc(f), after: pc(f) }],
        mech: [{ code: 'RR', name: 'Rate Reset, floating leg', pof: '0', calc: `= 0 (no cashflow) · O(${REF}, t) = ${(nr).toFixed(4)}`, stf: 'Ipnr₁ ← RRMLT · O(RRMO, t) + RRSP' }], raw: [e] });
      curFloat = nr;
    } else if (e.eventType === 'MD') {
      ev.push({ t: tt + 0.002, date, codes: ['MD'], comps: [], lineVal: curFloat, title: 'Swap matures', jump: 'Maturity',
        lead: `The swap ends. The notionals would be repaid on each leg, but they cancel: nothing changes hands. Over ${yrs(years)} the swap ${flT - fixT >= 0 ? 'earned' : 'cost'} ${c.w} ${f0(Math.abs(flT - fixT))} net.`,
        cause: 'Maturity (MD) repays the notional on both legs; with net settlement the two repayments merge to zero.',
        state: [{ label: 'Notional (both legs)', before: f0(N), after: '$0', fw: 600 }],
        mech: [{ code: 'MD', name: 'Maturity, both legs merged', pof: 'Σ legs: R(CNTRL) · Nt', calc: `= ${f0(N)} − ${f0(N)} = $0.00`, stf: 'Nt ← 0 · contract ends' }], raw: [e] });
    }
  }
  return {
    ev, maxT: years, role: `${c.Poss} side (pays fixed)`, path: taxPath('SWAPS'), terms, scenario,
    story: c.narr
      ? `Northwind Energy has a ${f0(N)} floating-rate loan and wants predictable costs. It agrees with Harbour Bank to pay a fixed ${pc(f)} on the same amount for ${yrs(years)}, and receive the floating rate in return.`
      : `You have a ${f0(N)} floating-rate loan and want predictable costs. You agree with a bank to pay a fixed ${pc(f)} on the same amount for ${yrs(years)}, and receive the floating rate in return.`,
    note: 'An interest rate swap uses ACTUS type SWAPS: two legs, each a contract with its own events, combined into one. The floating receipts offset the floating interest on the loan.',
    legend: [{ label: 'Floating leg', sw: PRI }, { label: 'Fixed leg', sw: INT }],
    stats: [
      { label: 'Fixed leg paid', raw: fixT, fmt: f0 },
      { label: 'Floating leg received', raw: flT, fmt: f0 },
      { label: 'Net result', raw: flT - fixT, fmt: sf0, fmtD: f0 },
      { label: 'Quarters received net', raw: wins, fmt: (v) => `${v} of ${q}`, fmtD: String },
    ],
    line: { label: 'Floating rate against the fixed rate', fmt: pc, ref: f, refLabel: `fixed ${pc(f)}` },
    sliders: [
      { k: 'notional', label: 'Notional', min: 1000000, max: 50000000, step: 1000000, fmt: f0 },
      { k: 'fixed', label: 'Fixed rate', min: 0.5, max: 8, step: 0.05, fmt: pcs },
      { k: 'float0', label: 'Floating rate today', min: 0.5, max: 8, step: 0.05, fmt: pcs },
      { k: 'years', label: 'Term', min: 1, max: 10, step: 1, fmt: yrs },
    ],
  };
}
