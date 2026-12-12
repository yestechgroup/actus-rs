// Collateral: CEC securing a loan with a pledged gold holding. Nothing
// happens while the borrower pays; a default on the loan is an observed
// credit event, after which the collateral is claimed (XD) and its value,
// up to the amount owed, is paid to the lender (STD).
import { evaluate, num, parseTs, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addD, addM, f0, f2, sf2, yearsSince, yrs } from '../format';
import { header, mech, pamLeg, termMech } from './kit';
import { PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const LOAN_ID = 'aurum-workshop-loan';
const GOLD = 'XAU-PLEDGE';

export function cec(t: FamTerms, c: Narr): Family {
  const L = Number(t.loan);
  const oz = Number(t.oz);
  const gold = Number(t.gold);
  const years = Number(t.years);
  const d = Math.min(Number(t.def), years);
  const covered = pamLeg(LOAN_ID, { notional: L, rate: 0.07, months: years * 12, cycle: 3 });
  const terms: Terms = {
    ...header('CEC', 'explorer-collateral', 'RPA'),
    maturityDate: ts(addM(years * 12)),
    coverageOfCreditEnhancement: '1',
    creditEventTypeCovered: 'DF',
    guaranteedExposure: 'NO',
    settlementPeriod: 'P1ML0',
    contractStructure: [
      { object: covered, referenceRole: 'COVE', referenceType: 'CNT' },
      { object: { ...header('COM', 'pledged-gold', 'RPA'), marketObjectCode: GOLD, quantity: String(oz) }, referenceRole: 'COVI', referenceType: 'CNT' },
    ],
  };
  const defaultDate = d > 0 ? addD(addM((d * 4 - 1) * 3), 10) : null;
  const value = oz * gold;
  // The engine reads the covering object's market value as one observation.
  const scenario = defaultDate
    ? { creditEvents: [{ time: ts(defaultDate), performance: 'DF', contractId: LOAN_ID }], unitPrices: { [GOLD]: { [ts(defaultDate)]: value } } }
    : undefined;
  const events = evaluate(terms, scenario).events;
  const ev: FamEvent[] = [{ t: 0, date: addM(0), codes: ['CDD'], comps: [], lineVal: 0, title: 'Gold pledged',
    lead: `Aurum Workshop borrows ${f0(L)} from ${c.w} and pledges ${oz} ounces of gold as security. If it stops repaying, ${c.w} can claim the gold.`,
    cause: 'A collateral contract points at two others: the loan it secures (the covered contract) and the asset pledged against it (the covering contract, here a gold holding).',
    state: [{ label: 'Loan', before: '—', after: 'Performing', fw: 600 }, { label: 'Gold pledged', before: '—', after: `${oz} oz` }],
    mech: [termMech('CDD', 'Contract deal date')], raw: [] }];
  let recovered = 0;
  let owed = 0;
  for (const e of events) {
    const date = parseTs(e.eventDate);
    const tt = yearsSince(date);
    const payoff = num(e.payoff);
    if (e.eventType === 'XD') {
      owed = num(e.notionalPrincipal);
      ev.push({ t: tt, date, codes: ['XD'], comps: [], lineVal: 0, title: 'Borrower defaults', jump: 'Default',
        lead: `Aurum Workshop stops repaying with ${f0(owed)} still owed. ${c.W} ${c.vb('claims', 'claim')} the gold, worth ${f0(value)} at ${f2(gold)} an ounce.`,
        cause: 'A credit event on the covered loan (default, DF) is observed. The collateral fixes the exposure at the exercise date (XD) and values the pledged gold at the market price.',
        state: [{ label: 'Loan', before: 'Performing', after: 'Default', fw: 600 }, { label: 'Amount owed', before: '—', after: f0(owed) }, { label: 'Gold value (observed)', before: '—', after: f0(value), fw: 600 }],
        mech: [mech('XD', 'Exercise (credit event observed)', '0', `= 0 (no cashflow) · O(${GOLD}, t) = ${f0(value)}`, `Xa ← CECV · NT = ${f0(owed)}`)], raw: [e] });
    } else if (e.eventType === 'STD') {
      recovered = payoff;
      ev.push({ t: tt, date, codes: ['STD'], comps: [{ label: 'Collateral realised', v: payoff, tone: 'p' }], lineVal: payoff, title: 'Collateral realised', jump: 'Settlement',
        lead: payoff >= owed - 0.5
          ? `The gold covers the whole ${f0(owed)}, so ${c.w} ${c.vb('recovers', 'recover')} it in full. Any value above that would go back to the borrower.`
          : `The gold is worth only ${f0(payoff)}, so ${c.w} ${c.vb('recovers', 'recover')} that and ${c.vb('loses', 'lose')} the remaining ${f0(owed - payoff)}.`,
        cause: 'Settlement (STD), a month later, pays the exposure capped by the value of the collateral. The contract then ends.',
        state: [{ label: 'Recovered', before: '$0', after: f0(payoff), fw: 600 }],
        mech: [mech('STD', 'Settlement', 'R(CNTRL) · min(Xa, Σ O(MOC, t))', `= min(${f0(owed)}, ${f0(value)}) = ${sf2(payoff)}`, 'Contract ends')], raw: [e] });
    } else if (e.eventType === 'MD') {
      ev.push({ t: tt, date, codes: ['MD'], comps: [], lineVal: 0, title: 'Loan repaid, gold released', jump: 'Gold released',
        lead: 'Aurum Workshop repays the loan in full. The collateral was never needed, and the gold goes back to its owner.',
        cause: 'At maturity (MD) the collateral agreement ends. No credit event occurred, so nothing was claimed.',
        state: [{ label: 'Loan', before: 'Performing', after: 'Repaid', fw: 600 }, { label: 'Gold pledged', before: `${oz} oz`, after: 'released' }],
        mech: [mech('MD', 'Maturity', '0', '= 0 (no cashflow)', 'Contract ends')], raw: [e] });
    }
  }
  return {
    ev, maxT: Math.max(years, ...ev.map((x) => x.t)), role: c.narr ? `${c.Poss} side (the lender)` : 'your side (the lender)', path: taxPath('CEC'), terms, scenario,
    story: `${c.W} ${c.vb('lends', 'lend')} ${f0(L)} to Aurum Workshop, a jeweller, for ${yrs(years)}, secured on ${oz} ounces of gold. If the jeweller defaults, the gold is sold to repay the loan.`,
    note: 'Collateral uses ACTUS type CEC (credit enhancement collateral). Its payout depends on two other contracts: the loan it secures and the gold that secures it.',
    legend: [{ label: 'Recovery', sw: PRI }],
    stats: [
      { label: 'Loan', raw: L, fmt: f0 },
      { label: 'Collateral value at default', raw: d > 0 ? value : 0, fmt: (v) => (d > 0 ? f0(v) : 'Not needed') },
      { label: 'Recovered', raw: recovered, fmt: f0 },
      { label: 'Loss', raw: Math.max(0, owed - recovered), fmt: f0 },
    ],
    sliders: [
      { k: 'loan', label: 'Loan', min: 50000, max: 5000000, step: 50000, fmt: f0 },
      { k: 'oz', label: 'Gold pledged', min: 10, max: 3000, step: 10, fmt: (v) => `${v} oz` },
      { k: 'gold', label: 'Gold price at default', min: 500, max: 5000, step: 50, fmt: f2 },
      { k: 'years', label: 'Term', min: 1, max: 10, step: 1, fmt: yrs },
      { k: 'def', label: 'Borrower defaults', min: 0, max: years, step: 1, fmt: (v) => (v ? `In year ${Math.min(v, years)}` : 'Never') },
    ],
  };
}
