// Graduated-payment loan: NAX whose fixed payment starts low and rises in
// yearly steps (an array of payment amounts). Early payments can fall short
// of the interest, so the debt grows before it shrinks.
import { ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, f0, f2, pcs, yrs } from '../format';
import { amortize } from './amortizer';
import { header, START } from './kit';
import { INT, PRI, type FamTerms, type Family, type Narr } from './types';

export function nax(t: FamTerms, c: Narr): Family {
  const P = Number(t.principal);
  const rate = Number(t.rate);
  const pay = Number(t.payment);
  const step = Number(t.step);
  const years = Number(t.years);
  const steps = Math.max(0, Math.min(Number(t.steps), years - 1));
  const anchors = [ts(addM(1))];
  const amounts = [String(pay)];
  for (let i = 1; i <= steps; i++) {
    anchors.push(ts(addM(i * 12)));
    amounts.push((pay * (1 + step / 100) ** i).toFixed(2));
  }
  const terms: Terms = {
    ...header('NAX', 'explorer-nax', 'RPL'),
    dayCountConvention: '30E360',
    initialExchangeDate: ts(START()),
    maturityDate: ts(addM(years * 12)),
    notionalPrincipal: String(P),
    nominalInterestRate: String(rate / 100),
    arrayCycleAnchorDateOfPrincipalRedemption: anchors,
    arrayCycleOfPrincipalRedemption: anchors.map(() => 'P1ML0'),
    arrayIncreaseDecrease: anchors.map(() => 'DEC'),
    arrayNextPrincipalRedemptionPayment: amounts,
    arrayCycleAnchorDateOfInterestPayment: [ts(addM(1))],
    arrayCycleOfInterestPayment: ['P1ML0'],
  };
  const a = amortize({
    terms, c, payLabel: 'Monthly payment', prnxtTotal: true,
    payCause: 'The payment schedule (every month) generated a principal redemption (PR) and an interest payment (IP). The payment is a fixed amount for the year; interest is covered first, and a shortfall is added to the debt.',
    prPof: 'R(CNTRL) · Nsc · (Prnxt − Ipac − Y(Sd, t) · Ipnr · Ipcb)', prStf: 'Nt ← Nt − R · (Prnxt − Ipac − Y · Ipnr · Ipcb)',
  });
  const finalPay = Number(amounts[amounts.length - 1]);
  return {
    ev: a.ev, maxT: years, role: c.narr ? `${c.Poss} side (the borrower)` : 'your side (the borrower)', path: taxPath('NAX'), terms,
    story: `${c.W} ${c.vb('borrows', 'borrow')} ${f0(P)} at ${pcs(rate)} over ${yrs(years)}. Payments start at ${f0(pay)} a month and rise by ${pcs(step)} a year for ${yrs(steps)}, in step with an income that is expected to grow.`,
    note: 'A graduated-payment loan uses ACTUS type NAX: a negative amortizer whose payment amounts are given as an array, one for each step.',
    legend: [{ label: 'Principal', sw: PRI }, { label: 'Interest', sw: INT }],
    stats: [
      { label: 'First payment', raw: pay, fmt: f2 },
      { label: 'Final payment', raw: finalPay, fmt: f2 },
      { label: 'Highest balance', raw: a.peak, fmt: f0 },
      { label: 'Due on the last day', raw: a.last, fmt: f0 },
    ],
    line: { label: 'Balance owed', fmt: f0, ref: P, refLabel: 'amount borrowed' },
    sliders: [
      { k: 'principal', label: 'Amount borrowed', min: 50000, max: 1000000, step: 10000, fmt: f0 },
      { k: 'rate', label: 'Interest rate', min: 1, max: 12, step: 0.25, fmt: pcs },
      { k: 'payment', label: 'Starting payment', min: 200, max: 6000, step: 50, fmt: f0 },
      { k: 'step', label: 'Yearly rise', min: 0, max: 15, step: 0.5, fmt: pcs },
      { k: 'steps', label: 'Years of rises', min: 0, max: 10, step: 1, fmt: yrs },
      { k: 'years', label: 'Term', min: 5, max: 30, step: 1, fmt: yrs },
    ],
  };
}
