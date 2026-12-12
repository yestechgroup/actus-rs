// Negative amortisation loan: NAM with a fixed monthly payment that can be
// smaller than the interest due, so the shortfall is added to the debt and
// what is left is repaid at maturity.
import { ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, f0, pcs, yrs } from '../format';
import { amortize } from './amortizer';
import { header, START } from './kit';
import { INT, PRI, type FamTerms, type Family, type Narr } from './types';

export function nam(t: FamTerms, c: Narr): Family {
  const P = Number(t.principal);
  const rate = Number(t.rate);
  const pay = Number(t.payment);
  const years = Number(t.years);
  const terms: Terms = {
    ...header('NAM', 'explorer-nam', 'RPL'),
    dayCountConvention: '30E360',
    initialExchangeDate: ts(START()),
    maturityDate: ts(addM(years * 12)),
    notionalPrincipal: String(P),
    nominalInterestRate: String(rate / 100),
    cycleOfInterestPayment: 'P1ML0',
    cycleAnchorDateOfInterestPayment: ts(addM(1)),
    cycleOfPrincipalRedemption: 'P1ML0',
    cycleAnchorDateOfPrincipalRedemption: ts(addM(1)),
    nextPrincipalRedemptionPayment: String(pay),
  };
  const a = amortize({
    terms, c, payLabel: 'Monthly payment', prnxtTotal: true,
    payCause: 'The payment schedule (every month) generated a principal redemption (PR) and an interest payment (IP). A NAM payment is a fixed amount that covers interest first; whatever is left reduces the debt, and if the interest is larger the difference is added to it.',
    prPof: 'R(CNTRL) · Nsc · (Prnxt − Ipac − Y(Sd, t) · Ipnr · Ipcb)', prStf: 'Nt ← Nt − R · (Prnxt − Ipac − Y · Ipnr · Ipcb)',
  });
  const firstInterest = (P * rate) / 100 / 12;
  return {
    ev: a.ev, maxT: years, role: c.narr ? `${c.Poss} side (the borrower)` : 'your side (the borrower)', path: taxPath('NAM'), terms,
    story: `${c.W} ${c.vb('borrows', 'borrow')} ${f0(P)} at ${pcs(rate)} over ${yrs(years)}, with the monthly payment fixed at ${f0(pay)}. ${pay < firstInterest ? `That is less than the ${f0(firstInterest)} of interest due each month, so the debt grows instead of shrinking.` : 'Each payment covers the interest first and reduces the debt with the rest.'}`,
    note: 'A negative amortisation loan uses ACTUS type NAM. The payment is fixed, so the interest decides how much of it repays the debt, and the balance can rise.',
    legend: [{ label: 'Principal', sw: PRI }, { label: 'Interest', sw: INT }],
    stats: [
      { label: 'Total paid', raw: a.paid, fmt: f0 },
      { label: 'Interest charged', raw: a.interest, fmt: f0 },
      { label: 'Highest balance', raw: a.peak, fmt: f0 },
      { label: 'Due on the last day', raw: a.last, fmt: f0 },
    ],
    line: { label: 'Balance owed', fmt: f0, ref: P, refLabel: 'amount borrowed' },
    sliders: [
      { k: 'principal', label: 'Amount borrowed', min: 50000, max: 1000000, step: 10000, fmt: f0 },
      { k: 'rate', label: 'Interest rate', min: 1, max: 12, step: 0.25, fmt: pcs },
      { k: 'payment', label: 'Monthly payment', min: 200, max: 10000, step: 50, fmt: f0 },
      { k: 'years', label: 'Term', min: 2, max: 30, step: 1, fmt: yrs },
    ],
  };
}
