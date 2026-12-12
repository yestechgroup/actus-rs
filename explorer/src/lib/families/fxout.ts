// Currency forward: FXOUT exchanging euros (NT, CUR) against dollars (NT2,
// CUR2) at maturity. Delivery (DS = D) gives the two gross currency legs;
// cash settlement (DS = S) under an observed exchange rate gives the
// engine's value of the forward against the market, which also draws the
// payoff diagram.
import { evaluate, num, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, eur, f0, sf0, sf2 } from '../format';
import { INT, PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const fx = (v: number): string => v.toFixed(3);

export function fxout(t: FamTerms, c: Narr): Family {
  const N = Number(t.notional);
  const F = Number(t.fwd);
  const months = Number(t.months);
  const T = months / 12;
  const lo = F * 0.85;
  const hi = F * 1.15;
  const S = Math.min(hi, Math.max(lo, Number(t.spot)));
  const usd = N * F;
  const start = addM(0);
  const end = addM(months);
  const terms: Terms = {
    contractType: 'FXOUT',
    contractID: 'explorer-fx-forward',
    contractRole: 'RPA',
    currency: 'EUR',
    currency2: 'USD',
    notionalPrincipal: String(N),
    notionalPrincipal2: String(usd),
    contractDealDate: ts(start),
    statusDate: ts(start),
    maturityDate: ts(end),
    deliverySettlement: 'D',
  };
  const gross = evaluate(terms).events;
  // Cash settlement values the euros at the observed market rate. The
  // engine reads the rate as CUR2/CUR, i.e. euros per dollar.
  const settled = (spot: number): number => {
    const r = evaluate(
      { ...terms, deliverySettlement: 'S', settlementPeriod: 'P0DL0' },
      { fxRates: { 'USD/EUR': { [ts(end)]: 1 / spot } } },
    ).events;
    const std = r.find((e) => e.eventType === 'STD');
    return std ? num(std.payoff) : 0;
  };
  const netEur = settled(S);
  const gain = netEur * S;
  const val = N * S;
  const eurLeg = gross.find((e) => e.currency === 'EUR');
  const usdLeg = gross.find((e) => e.currency === 'USD');
  const ev: FamEvent[] = [
    { t: 0, date: start, codes: ['CDD'], comps: [], title: 'Forward agreed',
      lead: `${c.W} and the bank agree today: in ${months} months ${c.w} will pay ${f0(usd)} and receive ${eur(N)}. No money moves until then.`,
      cause: 'The contract deal date records when the terms were agreed. Nothing is evaluated: the only scheduled events are the two currency payments at maturity.',
      state: [{ label: 'Forward rate', before: '—', after: `${fx(F)} $/€`, fw: 600 }, { label: 'Market rate', before: '—', after: 'not yet known' }],
      mech: [{ code: 'CDD', name: 'Contract deal date (a term, not an event)', pof: '—', calc: 'No payoff is evaluated', stf: '—' }], raw: [] },
    { t: T, date: end, codes: ['MD₁', 'MD₂'], comps: [{ label: 'US dollars paid', v: usdLeg ? num(usdLeg.payoff) : -usd, tone: 'i' }, { label: `${eur(N)} received, at market value`, v: val, tone: 'p' }], title: 'Currencies exchanged', jump: 'Currencies exchanged',
      lead: `${c.W} ${c.vb('pays', 'pay')} ${f0(usd)} and ${c.vb('receives', 'receive')} ${eur(N)}. Buying those euros at the market rate of ${fx(S)} would have cost ${f0(val)}, so the forward ${gain >= 0 ? 'saved' : 'cost'} ${f0(Math.abs(gain))}.`,
      cause: 'At maturity both currency legs are delivered. Each is a payoff in its own currency; ACTUS converts them with the observed exchange rate only when reporting in one currency, or when the forward is cash-settled.',
      state: [{ label: 'Forward rate', before: `${fx(F)} $/€`, after: `${fx(F)} $/€` }, { label: 'Market rate (observed)', before: '—', after: `${fx(S)} $/€`, fw: 600 }],
      mech: [
        { code: 'MD₁', name: 'Maturity, euro leg', pof: 'R(CNTRL) · NT', calc: `= ${eurLeg ? eur(num(eurLeg.payoff)) : eur(N)} (in EUR)`, stf: 'Contract ends' },
        { code: 'MD₂', name: 'Maturity, dollar leg', pof: 'R(CNTRL) · (−1) · NT2', calc: `= ${usdLeg ? sf2(num(usdLeg.payoff)) : sf2(-usd)} (in USD)`, stf: 'Contract ends' },
        { code: 'STD', name: 'If cash-settled (DS = S)', pof: 'R(CNTRL) · (NT − O(CUR2/CUR, MD) · NT2)', calc: `= ${eur(N)} − ${fx(1 / S)} · ${f0(usd)} = ${eur(netEur)} = ${sf2(gain)}`, stf: 'Contract ends' },
      ], raw: gross },
  ];
  const xs: number[] = [];
  for (let i = 0; i <= 30; i++) xs.push(lo + ((hi - lo) * i) / 30);
  const ys = xs.map((x) => settled(x) * x);
  return {
    ev, maxT: T, role: `${c.Poss} side`, path: taxPath('FXOUT'), terms, scenario: { fxRates: { 'USD/EUR': { [ts(end)]: 1 / S } } },
    story: c.narr
      ? `Atlas Imports owes a supplier ${eur(N)} in ${months} months. To remove the currency risk, it agrees with its bank today to buy the euros at ${fx(F)} US dollars each, whatever the market rate is then.`
      : `You owe a supplier ${eur(N)} in ${months} months. To remove the currency risk, you agree with your bank today to buy the euros at ${fx(F)} US dollars each, whatever the market rate is then.`,
    note: 'A currency forward uses ACTUS type FXOUT (foreign exchange outright): two payments in two currencies on one future date, at a rate fixed today.',
    legend: [{ label: 'Euros received', sw: PRI }, { label: 'Dollars paid', sw: INT }],
    stats: [
      { label: 'Dollars paid', raw: usd, fmt: f0 },
      { label: 'Euros at market value', raw: val, fmt: f0 },
      { label: 'Gain against the market', raw: gain, fmt: sf0, fmtD: f0 },
      { label: 'Gain as share of payment', raw: (gain / usd) * 100, fmt: (v) => `${v.toFixed(1)}%` },
    ],
    payoff: {
      label: 'Gain or loss against the market rate',
      hint: `Drag the market rate at maturity. Above ${fx(F)}, locking in paid off; below it, waiting would have been cheaper.`,
      lo, hi, step: 0.005, xs, ys, f: (x) => settled(x) * x, at: S, be: F,
      xfmt: (v) => `${fx(v)} $/€`, yfmt: sf0, k: 'spot', sliderLabel: 'Market rate at maturity (US dollars per euro)',
    },
    sliders: [
      { k: 'notional', label: 'Euros needed', min: 100000, max: 10000000, step: 100000, fmt: eur },
      { k: 'fwd', label: 'Forward rate', min: 0.9, max: 1.4, step: 0.005, fmt: (v) => `${fx(v)} $/€` },
      { k: 'months', label: 'Months to maturity', min: 1, max: 24, step: 1, fmt: (v) => `${v} months` },
    ],
  };
}

