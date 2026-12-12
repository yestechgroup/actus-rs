// Step-rate mortgage: ANX whose rate steps from an introductory rate to a
// higher one after a few years (an array rate reset), when the annuity
// instalment is recalculated for the rest of the term.
import { ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, f0, f2, pcs, yrs } from '../format';
import { amortize } from './amortizer';
import { header, START } from './kit';
import { INT, PRI, type FamTerms, type Family, type Narr } from './types';

export function anx(t: FamTerms, c: Narr): Family {
  const P = Number(t.principal);
  const intro = Number(t.intro);
  const rate = Number(t.rate);
  const years = Number(t.years);
  const fix = Math.max(1, Math.min(Number(t.fix), years - 1));
  const terms: Terms = {
    ...header('ANX', 'explorer-anx', 'RPL'),
    dayCountConvention: '30E360',
    initialExchangeDate: ts(START()),
    maturityDate: ts(addM(years * 12)),
    notionalPrincipal: String(P),
    nominalInterestRate: String(intro / 100),
    arrayCycleAnchorDateOfPrincipalRedemption: [ts(addM(1))],
    arrayCycleOfPrincipalRedemption: ['P1ML0'],
    arrayIncreaseDecrease: ['DEC'],
    arrayCycleAnchorDateOfInterestPayment: [ts(addM(1))],
    arrayCycleOfInterestPayment: ['P1ML0'],
    // One step: a fixed rate from the anniversary, with a cycle longer
    // than any term so it does not repeat.
    arrayCycleAnchorDateOfRateReset: [ts(addM(fix * 12))],
    arrayCycleOfRateReset: ['P100YL0'],
    arrayRate: [String(rate / 100)],
    arrayFixedVariable: ['F'],
  };
  const a = amortize({
    terms, c, payLabel: 'Monthly payment', prnxtTotal: true,
    payCause: 'The payment schedule (every month) generated a principal redemption (PR) and an interest payment (IP). An annuity payment is the same every month while the rate holds; interest takes less of it each time and the debt more.',
    prPof: 'R(CNTRL) · Nsc · (Prnxt − Ipac − Y(Sd, t) · Ipnr · Nt)', prStf: 'Nt ← Nt − R · (Prnxt − Ipac − Y · Ipnr · Nt)',
  });
  return {
    ev: a.ev, maxT: years, role: c.narr ? `${c.Poss} side (the borrower)` : 'your side (the borrower)', path: taxPath('ANX'), terms,
    story: `${c.W} ${c.vb('borrows', 'borrow')} ${f0(P)} over ${yrs(years)} at an introductory ${pcs(intro)} for ${yrs(fix)}. After that the rate steps to ${pcs(rate)} and the monthly payment is recalculated so the loan still ends on time.`,
    note: 'A step-rate mortgage uses ACTUS type ANX, an annuity whose schedule is given as arrays: here an array of rate resets with one fixed step.',
    legend: [{ label: 'Principal', sw: PRI }, { label: 'Interest', sw: INT }],
    stats: [
      { label: 'First payment', raw: a.firstPay, fmt: f2 },
      { label: 'Payment after the step', raw: a.maxPay, fmt: f2 },
      { label: 'Total interest', raw: a.interest, fmt: f0 },
      { label: 'Total paid', raw: a.paid, fmt: f0 },
    ],
    line: { label: 'Balance owed', fmt: f0, ref: P, refLabel: 'amount borrowed' },
    sliders: [
      { k: 'principal', label: 'Amount borrowed', min: 50000, max: 2000000, step: 10000, fmt: f0 },
      { k: 'intro', label: 'Introductory rate', min: 0.5, max: 8, step: 0.25, fmt: pcs },
      { k: 'rate', label: 'Rate after the step', min: 1, max: 12, step: 0.25, fmt: pcs },
      { k: 'fix', label: 'Introductory period', min: 1, max: 10, step: 1, fmt: yrs },
      { k: 'years', label: 'Term', min: 5, max: 35, step: 1, fmt: yrs },
    ],
  };
}
