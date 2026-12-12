// Step-up business loan: LAX repaying a small fixed slice of principal each
// quarter during a start-up phase, then a larger one (two array segments).
import { ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, f0, f2, pcs, yrs } from '../format';
import { amortize } from './amortizer';
import { header, START } from './kit';
import { INT, PRI, type FamTerms, type Family, type Narr } from './types';

export function lax(t: FamTerms, c: Narr): Family {
  const P = Number(t.principal);
  const rate = Number(t.rate);
  const years = Number(t.years);
  const grace = Math.max(1, Math.min(Number(t.grace), years - 1));
  const early = Number(t.early);
  const q1 = grace * 4;
  const q2 = (years - grace) * 4;
  const slice1 = Math.round((P * early) / 100 / q1);
  const slice2 = Math.round((P - slice1 * q1) / q2);
  const terms: Terms = {
    ...header('LAX', 'explorer-lax', 'RPL'),
    dayCountConvention: '30E360',
    initialExchangeDate: ts(START()),
    maturityDate: ts(addM(years * 12)),
    notionalPrincipal: String(P),
    nominalInterestRate: String(rate / 100),
    arrayCycleAnchorDateOfPrincipalRedemption: [ts(addM(3)), ts(addM(grace * 12 + 3))],
    arrayCycleOfPrincipalRedemption: ['P3ML0', 'P3ML0'],
    arrayIncreaseDecrease: ['DEC', 'DEC'],
    arrayNextPrincipalRedemptionPayment: [String(slice1), String(slice2)],
    arrayCycleAnchorDateOfInterestPayment: [ts(addM(3))],
    arrayCycleOfInterestPayment: ['P3ML0'],
  };
  const a = amortize({
    terms, c, payLabel: 'Principal repayment', prnxtTotal: false,
    payCause: 'The repayment schedule (every 3 months) generated a principal redemption (PR) and an interest payment (IP). A linear amortizer repays a fixed slice of principal each time; this one has two slices, set by an array of repayment amounts.',
    prPof: 'R(CNTRL) · Nsc · Prnxt', prStf: 'Nt ← Nt − R · Prnxt',
  });
  return {
    ev: a.ev, maxT: years, role: c.narr ? `${c.Poss} side (the borrower)` : 'your side (the borrower)', path: taxPath('LAX'), terms,
    story: `${c.W} ${c.vb('borrows', 'borrow')} ${f0(P)} at ${pcs(rate)} over ${yrs(years)}. For the first ${yrs(grace)} only ${pcs(early)} of the loan is repaid, ${f0(slice1)} a quarter, while the new business gets going; then ${f0(slice2)} a quarter clears the rest.`,
    note: 'A step-up loan uses ACTUS type LAX, a linear amortizer whose principal repayments are given as an array of amounts, each with its own start date.',
    legend: [{ label: 'Principal', sw: PRI }, { label: 'Interest', sw: INT }],
    stats: [
      { label: 'Quarterly repayment at first', raw: a.firstPay, fmt: f2 },
      { label: 'Largest quarterly repayment', raw: a.maxPay, fmt: f2 },
      { label: 'Total interest', raw: a.interest, fmt: f0 },
      { label: 'Total paid', raw: a.paid, fmt: f0 },
    ],
    line: { label: 'Balance owed', fmt: f0, ref: P, refLabel: 'amount borrowed' },
    sliders: [
      { k: 'principal', label: 'Amount borrowed', min: 50000, max: 3000000, step: 10000, fmt: f0 },
      { k: 'rate', label: 'Interest rate', min: 1, max: 12, step: 0.25, fmt: pcs },
      { k: 'years', label: 'Term', min: 3, max: 15, step: 1, fmt: yrs },
      { k: 'grace', label: 'Start-up phase', min: 1, max: 5, step: 1, fmt: yrs },
      { k: 'early', label: 'Repaid in that phase', min: 0, max: 50, step: 5, fmt: pcs },
    ],
  };
}
