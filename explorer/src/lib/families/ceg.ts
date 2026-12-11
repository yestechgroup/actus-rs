// Loan guarantee: CEG covering a PAM loan to Okafor Joinery, paid for with
// a fixed quarterly fee (FEB = A). A default is an observed credit event on
// the covered loan; the guarantee then fixes the payout (XD) and settles it
// (STD) a month later. The coverage ratio is the share not expected to be
// recovered, so the payout is the covered amount less the recovery.
import { evaluate, num, parseTs, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addD, addM, f0, f2, pcs, sf0, sf2, yearsSince, yrs } from '../format';
import { INT, PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const LOAN_ID = 'okafor-joinery-loan';

export function ceg(t: FamTerms, c: Narr): Family {
  const C = Number(t.covered);
  const fee = Number(t.fee);
  const years = Number(t.years);
  const rec = Number(t.rec);
  const q = years * 4;
  const fa = (C * fee) / 100 / 4;
  const d = Math.min(Number(t.def), years);
  const dq = d > 0 ? d * 4 : null;
  const start = addM(0);
  const covered: Terms = {
    contractType: 'PAM',
    contractID: LOAN_ID,
    contractRole: 'RPA',
    currency: 'USD',
    dayCountConvention: '30E360',
    contractDealDate: ts(start),
    statusDate: ts(addD(start, -1)),
    initialExchangeDate: ts(start),
    maturityDate: ts(addM(q * 3)),
    notionalPrincipal: String(C),
    nominalInterestRate: '0.06',
    cycleOfInterestPayment: 'P3ML0',
    cycleAnchorDateOfInterestPayment: ts(addM(3)),
  };
  const terms: Terms = {
    contractType: 'CEG',
    contractID: 'explorer-guarantee',
    contractRole: 'BUY',
    currency: 'USD',
    contractDealDate: ts(start),
    statusDate: ts(start),
    maturityDate: ts(addM(q * 3)),
    notionalPrincipal: String(C),
    coverageOfCreditEnhancement: String(1 - rec / 100),
    creditEventTypeCovered: 'DF',
    guaranteedExposure: 'NO',
    feeBasis: 'A',
    feeRate: String(fa),
    cycleOfFee: 'P3ML0',
    cycleAnchorDateOfFee: ts(addM(3)),
    settlementPeriod: 'P1ML0',
    contractStructure: [{ object: covered, referenceRole: 'COVE', referenceType: 'CNT' }],
  };
  // A week into the last quarter of the default year, so even a default in
  // the final year falls before the loan matures.
  const defaultDate = dq ? addD(addM((dq - 1) * 3), 7) : null;
  const scenario = defaultDate ? { creditEvents: [{ time: ts(defaultDate), performance: 'DF', contractId: LOAN_ID }] } : undefined;
  const events = evaluate(terms, scenario).events;

  const bank = c.narr ? 'Harbour Bank' : 'you';
  const ev: FamEvent[] = [
    { t: 0, date: start, codes: ['CDD'], comps: [], lineVal: 0, title: 'Guarantee starts',
      lead: `The guarantee covers ${f0(C)} of the loan to Okafor Joinery. Nothing is paid today; fees are due every quarter.`,
      cause: 'A guarantee is a contract about another contract. Its terms point at the covered loan and say what happens if that loan stops performing.',
      state: [{ label: 'Covered loan', before: '—', after: 'Performing', fw: 600 }, { label: 'Amount covered', before: '—', after: f0(C) }],
      mech: [{ code: 'CDD', name: 'Contract deal date (a term, not an event)', pof: '—', calc: 'No payoff is evaluated', stf: '—' }], raw: [] },
  ];
  let fees = 0;
  let cum = 0;
  let payout = 0;
  let k = 0;
  let owed = 0;
  for (const e of events) {
    const date = parseTs(e.eventDate);
    const tt = yearsSince(date);
    const payoff = num(e.payoff);
    if (e.eventType === 'FP') {
      // ACTUS signs CEG fees and the payout alike (testbed convention,
      // SI-010); from the buyer's side the fee is money paid.
      const paidFee = Math.abs(payoff);
      k += 1;
      fees += paidFee;
      cum -= paidFee;
      ev.push({ t: tt, date, codes: ['FP'], comps: [{ label: 'Guarantee fee paid', v: -paidFee, tone: 'i' }], lineVal: cum, title: `Fee payment ${k}`,
        lead: `${c.W} ${c.vb('pays', 'pay')} Meridian its quarterly fee of ${f0(paidFee)}. Fees paid so far: ${f0(fees)}. The loan is still being repaid on time.`,
        cause: 'The fee payment schedule (every 3 months) generated a fee payment (FP). While the borrower keeps paying, the guarantee pays nothing.',
        state: [{ label: 'Covered loan', before: 'Performing', after: 'Performing' }, { label: 'Fees paid to date', before: f0(fees - paidFee), after: f0(fees), fw: 600 }],
        mech: [{ code: 'FP', name: 'Fee Payment (absolute basis)', pof: 'R(CNTRL) · FER', calc: `= ${sf2(payoff)} as ACTUS signs it (BUY, R = +1); the buyer pays it`, stf: 'Feac ← 0 · Sd ← t' }], raw: [e] });
    } else if (e.eventType === 'XD') {
      owed = num(e.notionalPrincipal);
      ev.push({ t: tt, date, codes: ['XD'], comps: [], lineVal: cum, title: 'Borrower defaults', jump: 'Default',
        lead: `Okafor Joinery stops repaying the loan. The guarantee is triggered: Meridian now owes ${bank} the covered loss of ${f0(owed)}.`,
        cause: 'A credit event on the covered loan moves its performance to default (DF). The guarantee observes it, fixes the amount it must pay at the exercise date (XD), and settles a month later.',
        state: [{ label: 'Covered loan', before: 'Performing', after: 'Default', fw: 600 }, { label: 'Amount owed by guarantor', before: '$0.00', after: f2(owed), fw: 600 }],
        mech: [{ code: 'XD', name: 'Exercise (credit event observed)', pof: '0', calc: '= 0 (no cashflow)', stf: `Xa ← CECV · NT = ${(1 - rec / 100).toFixed(2)} · ${f0(C)}` }], raw: [e] });
    } else if (e.eventType === 'STD') {
      payout = payoff;
      cum += payoff;
      ev.push({ t: tt, date, codes: ['STD'], comps: [{ label: 'Guarantee payout', v: payoff, tone: 'p' }], lineVal: cum, title: 'Guarantor pays', jump: 'Payout',
        lead: `Meridian pays ${f0(payoff)}: the ${f0(C)} covered, less the ${rec}% expected to be recovered from the borrower${Math.abs(payoff - owed) >= 0.5 ? `, plus ${f2(payoff - owed)} of fee accrued since the last payment` : ''}. Against ${f0(fees)} of fees, the net result is ${sf0(payoff - fees)}.`,
        cause: 'Settlement (STD) pays the amount fixed at the exercise date. The guarantee then ends.',
        state: [{ label: 'Amount owed by guarantor', before: f2(owed), after: '$0.00', fw: 600 }],
        mech: [{ code: 'STD', name: 'Settlement', pof: 'R(CNTRL) · (Xa + Feac)', calc: `= ${sf2(payoff)}`, stf: 'Xa ← 0 · contract ends' }], raw: [e] });
    } else if (e.eventType === 'MD') {
      ev.push({ t: tt + 0.001, date, codes: ['MD'], comps: [], lineVal: cum, title: 'Guarantee expires', jump: 'Guarantee expires',
        lead: `The loan is repaid without a default. The guarantee expires having paid nothing: the ${f0(fees)} of fees were the price of certainty.`,
        cause: 'At maturity (MD) the guarantee ends. No credit event occurred, so nothing was paid out.',
        state: [{ label: 'Covered loan', before: 'Performing', after: 'Repaid', fw: 600 }],
        mech: [{ code: 'MD', name: 'Maturity', pof: '0', calc: '= 0 (no cashflow)', stf: 'Contract ends' }], raw: [e] });
    }
  }
  ev.sort((a, b) => a.t - b.t);
  return {
    ev, maxT: Math.max(years, ...ev.map((x) => x.t)), role: c.narr ? 'Harbour Bank’s side' : 'your side', path: taxPath('CEG'), terms, scenario,
    story: c.narr
      ? `Harbour Bank lends ${f0(C)} to Okafor Joinery and buys a guarantee from Meridian Insurance. The bank pays ${pcs(fee)} of the amount each year; if Okafor defaults, Meridian covers the loss.`
      : `You lend ${f0(C)} to Okafor Joinery and buy a guarantee from Meridian Insurance. You pay ${pcs(fee)} of the amount each year; if Okafor defaults, Meridian covers the loss.`,
    note: 'A guarantee uses ACTUS type CEG (credit enhancement guarantee). Its payout depends on the performance of a different contract: the loan it covers.',
    legend: [{ label: 'Payout', sw: PRI }, { label: 'Fees', sw: INT }],
    stats: [
      { label: 'Fees paid', raw: fees, fmt: f0 },
      { label: 'Guarantee payout', raw: payout, fmt: f0 },
      { label: 'Net result', raw: payout - fees, fmt: sf0, fmtD: f0 },
      { label: 'Fees as share of cover', raw: (fees / C) * 100, fmt: (v) => `${v.toFixed(2)}%` },
    ],
    line: { label: 'Cumulative net cashflow from the guarantee', fmt: sf0 },
    sliders: [
      { k: 'covered', label: 'Amount covered', min: 100000, max: 10000000, step: 100000, fmt: f0 },
      { k: 'fee', label: 'Annual fee', min: 0.1, max: 5, step: 0.05, fmt: pcs },
      { k: 'years', label: 'Term', min: 1, max: 10, step: 1, fmt: yrs },
      { k: 'def', label: 'Borrower defaults', min: 0, max: years, step: 1, fmt: (v) => (v ? `In year ${Math.min(v, years)}` : 'Never') },
      { k: 'rec', label: 'Expected recovery', min: 0, max: 90, step: 5, fmt: (v) => `${v}%` },
    ],
  };
}
