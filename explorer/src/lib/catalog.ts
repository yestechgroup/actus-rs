// The ACTUS taxonomy, the type descriptions and the product gallery.

export interface TypeInfo {
  name: string;
  desc: string;
  ex: string;
}

export const TI: Record<string, TypeInfo> = {
  PAM: { name: 'Principal at maturity', desc: 'Interest is paid along the way; the whole principal is repaid at the end.', ex: 'Bullet loans, interest-only loans, most bonds' },
  ANN: { name: 'Annuity', desc: 'A fixed repayment that covers the interest due first and reduces the principal with the rest.', ex: 'Mortgages, car loans, personal loans' },
  NAM: { name: 'Negative amortizer', desc: 'Repayments can fall short of the interest due, so the unpaid interest is added to the debt.', ex: 'Negative amortisation mortgages, some student loans' },
  LAM: { name: 'Linear amortizer', desc: 'The same amount of principal is repaid every period, so interest falls with the balance.', ex: 'Equipment loans, commercial loans' },
  ANX: { name: 'Exotic annuity', desc: 'An annuity whose instalment is recalculated whenever its schedule or interest rate changes step.', ex: 'Step-rate mortgages, structured annuities' },
  NAX: { name: 'Exotic negative amortizer', desc: 'Fixed repayments that can fall short of the interest due, on a schedule that changes in steps.', ex: 'Graduated-payment loans' },
  LAX: { name: 'Exotic linear amortizer', desc: 'Principal is repaid in steps whose size can change over the life of the loan.', ex: 'Step-up and step-down loans, structured loans' },
  CLM: { name: 'Call money', desc: 'A loan with no fixed end date that either side can call back at short notice.', ex: 'Call and overnight loans between banks' },
  CSH: { name: 'Cash', desc: 'A cash position in a single currency, with no schedule of events.', ex: 'Cash balances, currency holdings' },
  UMP: { name: 'Undefined maturity profile', desc: 'Principal moves in and out when the holder chooses, and interest is credited on a schedule.', ex: 'Savings accounts, current accounts, deposits' },
  PBN: { name: 'Perpetual bond', desc: 'A bond that pays interest indefinitely and never repays its principal.', ex: 'Perpetual bonds, consols' },
  STK: { name: 'Stock', desc: 'A holding of shares: bought, possibly paid dividends, and later sold at the market price.', ex: 'Shares, equity holdings' },
  COM: { name: 'Commodity', desc: 'A holding of a physical good whose value comes entirely from its market price.', ex: 'Gold, oil and grain positions' },
  SWAPS: { name: 'Swap', desc: 'Two legs, each a contract in its own right, whose payments are exchanged between two parties.', ex: 'Interest rate swaps, cross-currency swaps' },
  SWPPV: { name: 'Plain vanilla swap', desc: 'A fixed-for-floating interest rate swap described as one compact contract.', ex: 'Standard interest rate swaps' },
  FXOUT: { name: 'Foreign exchange outright', desc: 'Two currencies exchanged on a future date at a rate agreed today.', ex: 'Currency forwards, FX deals' },
  FUTUR: { name: 'Future', desc: 'An exchange-traded agreement to buy or sell at a set price on a future date, settled as prices move.', ex: 'Index futures, commodity futures' },
  OPTNS: { name: 'Option', desc: 'The right, but not the obligation, to buy or sell something at a fixed price.', ex: 'Share options, index options' },
  CAPFL: { name: 'Cap and floor', desc: 'Pays out when a floating interest rate moves above a ceiling or below a floor.', ex: 'Interest rate caps, floors, collars' },
  BNDCP: { name: 'Bond with call or put', desc: 'A bond the issuer can repay early, or the holder can hand back, at set prices.', ex: 'Callable and puttable bonds' },
  BNDWR: { name: 'Bond with warrant', desc: 'A bond that comes with the right to buy the issuer’s shares.', ex: 'Bonds with attached warrants' },
  EXOTI: { name: 'Exotic option', desc: 'Options whose payoff depends on more than the price on one day.', ex: 'Asian, lookback and digital options' },
  BCS: { name: 'Boundary-controlled switch', desc: 'A contract that switches on or off when a price crosses a boundary.', ex: 'Knock-in and knock-out structures' },
  CDSWP: { name: 'Credit default swap', desc: 'Regular fees in exchange for a payout if a named borrower defaults.', ex: 'Single-name and index CDS' },
  TRSWP: { name: 'Total return swap', desc: 'One side pays the full return of an asset; the other pays a funding rate.', ex: 'Equity and bond total return swaps' },
  CLNTE: { name: 'Credit-linked note', desc: 'A bond whose repayment depends on whether a named borrower defaults.', ex: 'Credit-linked notes' },
  SCRMR: { name: 'Securitisation, market risk', desc: 'A pool of contracts repackaged into tranches exposed to market movements.', ex: 'Structured notes, repackaged portfolios' },
  SCRCR: { name: 'Securitisation, credit risk', desc: 'A pool of loans repackaged into tranches that absorb defaults in order.', ex: 'Mortgage-backed securities, CLOs' },
  CEC: { name: 'Collateral', desc: 'Assets pledged against other contracts, which can be claimed if those contracts fail.', ex: 'Secured loans, pledged securities' },
  CEG: { name: 'Guarantee', desc: 'A third party covers losses on another contract in exchange for a fee.', ex: 'Loan guarantees, credit insurance' },
  MAR: { name: 'Margining', desc: 'Collateral exchanged regularly to cover changes in the value of a position.', ex: 'Variation margin on derivatives' },
  REP: { name: 'Repurchase agreement', desc: 'Sell a security now and agree to buy it back later at a set price.', ex: 'Repos and reverse repos' },
  SAFE: { name: 'Simple agreement for future equity', desc: 'Not an ACTUS type. An investment now that turns into shares at the next priced funding round.', ex: 'Start-up SAFEs (non-standard)' },
  ECN: { name: 'Equity convertible note', desc: 'Not an ACTUS type. A loan that turns into shares at a funding round, or is repaid with interest.', ex: 'Start-up convertible notes (non-standard)' },
};

export interface TaxGroup {
  a: string;
  b: string;
  types: string[];
}

export const TAX: { name: string; groups: TaxGroup[] }[] = [
  {
    name: 'Basic',
    groups: [
      { a: 'Fixed income', b: 'Maturity', types: ['PAM', 'ANN', 'NAM', 'LAM', 'LAX', 'ANX', 'NAX', 'CLM'] },
      { a: 'Fixed income', b: 'Non-maturity', types: ['CSH', 'UMP', 'PBN'] },
      { a: 'Exchange traded', b: '', types: ['STK', 'COM'] },
    ],
  },
  {
    name: 'Combined / Derivatives',
    groups: [
      { a: 'Symmetric', b: '', types: ['SWAPS', 'SWPPV', 'FXOUT', 'FUTUR'] },
      { a: 'Options', b: 'Plain vanilla', types: ['OPTNS', 'CAPFL', 'BNDCP', 'BNDWR'] },
      { a: 'Options', b: 'Exotic', types: ['EXOTI', 'BCS'] },
      { a: 'Securitisation', b: 'Credit', types: ['CDSWP', 'TRSWP', 'CLNTE'] },
      { a: 'Securitisation', b: 'Market', types: ['SCRMR', 'SCRCR'] },
    ],
  },
  { name: 'Credit enhancement', groups: [{ a: '', b: '', types: ['CEC', 'CEG', 'MAR', 'REP'] }] },
  // Not part of ACTUS: instruments the engine adds as extensions (SI-058).
  { name: 'Non-standard', groups: [{ a: 'Equity conversion', b: '', types: ['SAFE', 'ECN'] }] },
];

export const taxPath = (code: string): string[] => {
  for (const f of TAX)
    for (const g of f.groups) if (g.types.includes(code)) return [f.name, g.a, g.b].filter(Boolean);
  return [];
};

export type LoanType = 'ANN' | 'LAM' | 'PAM';
export const LOAN_TYPES: LoanType[] = ['ANN', 'LAM', 'PAM'];
export const TYPES: Record<LoanType, string> = { ANN: 'Annuity', LAM: 'Linear amortizer', PAM: 'Principal at maturity' };
export const PLAIN: Record<LoanType, string> = { ANN: 'Equal repayments', LAM: 'Equal principal', PAM: 'Interest only' };

export type Freq = 'M' | 'F' | 'Q';
export interface LoanTerms {
  principal: number;
  rate: number;
  years: number;
  freq: Freq;
  variable: boolean;
}

export type FamilyKey =
  | 'NAM' | 'ANX' | 'NAX' | 'LAX' | 'CLM'
  | 'UMP' | 'CSH' | 'PBN'
  | 'STK' | 'COM' | 'BNDCP' | 'BNDWR'
  | 'SWAPS' | 'SWPPV' | 'FXOUT' | 'OPTNS' | 'FUTUR' | 'CAPFL' | 'BCS' | 'TRSWP'
  | 'CEG' | 'CDSWP' | 'CLNTE' | 'CEC' | 'MAR' | 'REP'
  | 'SAFE' | 'ECN';

export interface Product {
  id: string;
  cat: string;
  name: string;
  type: string;
  desc: string;
  live?: boolean;
  fam?: FamilyKey;
  terms?: Record<string, number | string | boolean>;
  who?: string;
  pron?: string;
  poss?: string;
  p3?: string;
  p2?: string;
  lender?: string;
}

export const PRODUCTS: Product[] = [
  { id: 'mortgage', cat: 'Borrowing and lending', name: 'Home mortgage', type: 'ANN', live: true, desc: 'Borrow to buy a home and repay it in equal instalments over decades.', terms: { principal: 500000, rate: 5, years: 25, freq: 'M', variable: false }, who: 'Sarah', pron: 'She', poss: 'Sarah’s', p3: 'buy her first home', p2: 'buy your first home', lender: 'The bank' },
  { id: 'bullet', cat: 'Borrowing and lending', name: 'Bullet loan', type: 'PAM', live: true, desc: 'Pay interest along the way and the whole principal in one go at the end.', terms: { principal: 500000, rate: 6, years: 5, freq: 'Q', variable: false }, who: 'Harbour Café', pron: 'It', poss: 'Harbour Café’s', p3: 'fit out a second site', p2: 'fit out a second site', lender: 'The bank' },
  { id: 'lam', cat: 'Borrowing and lending', name: 'Equal principal loan', type: 'LAM', live: true, desc: 'Repay the same slice of principal each time, so repayments shrink as interest falls.', terms: { principal: 250000, rate: 6, years: 10, freq: 'M', variable: false }, who: 'Okafor Joinery', pron: 'It', poss: 'Okafor Joinery’s', p3: 'buy new equipment', p2: 'buy new equipment', lender: 'The bank' },
  { id: 'nam', cat: 'Borrowing and lending', name: 'Negative amortisation loan', type: 'NAM', fam: 'NAM', live: true, desc: 'Repayments smaller than the interest due, so unpaid interest is added to the debt.', terms: { principal: 300000, rate: 6, payment: 1200, years: 10 }, who: 'Jordan', poss: 'Jordan’s' },
  { id: 'step-rate', cat: 'Borrowing and lending', name: 'Step-rate mortgage', type: 'ANX', fam: 'ANX', live: true, desc: 'An introductory rate for a few years, then a higher one, with the instalment recalculated at the step.', terms: { principal: 400000, intro: 2.5, rate: 5.5, fix: 2, years: 25 }, who: 'Amara', poss: 'Amara’s' },
  { id: 'graduated', cat: 'Borrowing and lending', name: 'Graduated-payment loan', type: 'NAX', fam: 'NAX', live: true, desc: 'Payments start low and rise in yearly steps, so the debt can grow before it shrinks.', terms: { principal: 300000, rate: 6, payment: 1300, step: 7.5, steps: 5, years: 25 }, who: 'Sam', poss: 'Sam’s' },
  { id: 'step-up', cat: 'Borrowing and lending', name: 'Step-up business loan', type: 'LAX', fam: 'LAX', live: true, desc: 'Small principal repayments while a business gets going, then larger ones to clear the rest.', terms: { principal: 600000, rate: 7, years: 8, grace: 2, early: 20 }, who: 'Riverside Bakery', poss: 'Riverside Bakery’s' },
  { id: 'call-money', cat: 'Borrowing and lending', name: 'Call money loan', type: 'CLM', fam: 'CLM', live: true, desc: 'A loan between banks with no end date, repaid a few days after the lender calls it back.', terms: { amount: 5000000, rate: 4, months: 7, notice: 7 }, who: 'Harbour Bank', poss: 'Harbour Bank’s' },
  { id: 'savings', cat: 'Saving and cash', name: 'Savings account', type: 'UMP', fam: 'UMP', live: true, desc: 'Pay money in whenever you like and earn interest. There is no fixed end date.', terms: { open: 10000, monthly: 500, rate: 3.5, years: 5 }, who: 'Maya', poss: 'Maya’s' },
  { id: 'cash', cat: 'Saving and cash', name: 'Cash holding', type: 'CSH', fam: 'CSH', live: true, desc: 'A balance in one currency with no schedule at all. The simplest contract in ACTUS.', terms: { amount: 25000, months: 12 }, who: 'Priya', poss: 'Priya’s' },
  { id: 'perpetual', cat: 'Saving and cash', name: 'Perpetual bond', type: 'PBN', fam: 'PBN', live: true, desc: 'A bond that pays interest for ever and never repays: the way out is to sell it.', terms: { face: 100000, coupon: 4.5, years: 12, price: 92 }, who: 'Arthur', poss: 'Arthur’s' },
  { id: 'stock', cat: 'Investing', name: 'Shares in a company', type: 'STK', fam: 'STK', live: true, desc: 'Buy shares, collect dividends, and sell at whatever the market pays.', terms: { shares: 200, price: 50, dy: 3, growth: 6, years: 5 }, who: 'Daniel', poss: 'Daniel’s' },
  { id: 'com', cat: 'Investing', name: 'Gold holding', type: 'COM', fam: 'COM', live: true, desc: 'Own a quantity of a commodity whose value moves with its market price.', terms: { oz: 50, price: 2400, sale: 2750, months: 24 }, who: 'Isabel', poss: 'Isabel’s' },
  { id: 'callable', cat: 'Investing', name: 'Callable bond', type: 'BNDCP', fam: 'BNDCP', live: true, desc: 'A bond the issuer can repay early, or the holder can hand back, at an agreed price.', terms: { face: 1000000, coupon: 6, years: 10, ex: 4, price: 102, kind: 'C' }, who: 'Grace', poss: 'Grace’s' },
  { id: 'warrant', cat: 'Investing', name: 'Bond with warrants', type: 'BNDWR', fam: 'BNDWR', live: true, desc: 'A bond that comes with the right to buy the issuer’s shares at a fixed price.', terms: { face: 1000000, coupon: 3, years: 5, warrants: 10000, strike: 25, spot: 32, months: 24 }, who: 'Theo', poss: 'Theo’s' },
  { id: 'swap', cat: 'Hedging and derivatives', name: 'Interest rate swap', type: 'SWAPS', fam: 'SWAPS', live: true, desc: 'Two companies swap a fixed interest rate for a floating one on the same notional amount.', terms: { notional: 10000000, fixed: 4, float0: 3.5, years: 5 }, who: 'Northwind', poss: 'Northwind’s' },
  { id: 'plain-swap', cat: 'Hedging and derivatives', name: 'Plain vanilla swap', type: 'SWPPV', fam: 'SWPPV', live: true, desc: 'Pay a fixed rate and receive a floating one, written as a single compact contract.', terms: { notional: 20000000, fixed: 3.75, float0: 3.25, years: 4 }, who: 'Meridian Utilities', poss: 'Meridian Utilities’' },
  { id: 'fx', cat: 'Hedging and derivatives', name: 'Currency forward', type: 'FXOUT', fam: 'FXOUT', live: true, desc: 'Lock in an exchange rate today for a payment that falls due later.', terms: { notional: 1000000, fwd: 1.1, spot: 1.14, months: 12 }, who: 'Atlas', poss: 'Atlas’s' },
  { id: 'opt', cat: 'Hedging and derivatives', name: 'Share option', type: 'OPTNS', fam: 'OPTNS', live: true, desc: 'Pay a premium now for the right, not the obligation, to buy or sell a share at a fixed price.', terms: { qty: 1000, strike: 100, premium: 6, spot: 115, months: 6, kind: 'C' }, who: 'Lena', poss: 'Lena’s' },
  { id: 'future', cat: 'Hedging and derivatives', name: 'Index future', type: 'FUTUR', fam: 'FUTUR', live: true, desc: 'Agree today the level at which a stock index is bought or sold on a future date.', terms: { contracts: 10, fut: 5000, spot: 5250, months: 6, side: 'L' }, who: 'Kenji', poss: 'Kenji’s' },
  { id: 'cap', cat: 'Hedging and derivatives', name: 'Interest rate cap', type: 'CAPFL', fam: 'CAPFL', live: true, desc: 'Pays out whenever a floating interest rate rises above an agreed ceiling.', terms: { notional: 10000000, strike: 4.5, float0: 4, years: 5, kind: 'C' }, who: 'Northwind', poss: 'Northwind’s' },
  { id: 'barrier', cat: 'Hedging and derivatives', name: 'Barrier note', type: 'BCS', fam: 'BCS', live: true, desc: 'A high coupon that switches to a low one if a stock index ever falls below a barrier.', terms: { amount: 1000000, high: 8, low: 1, barrier: 80, trend: -4, years: 5 }, who: 'Nadia', poss: 'Nadia’s' },
  { id: 'trs', cat: 'Hedging and derivatives', name: 'Total return swap', type: 'TRSWP', fam: 'TRSWP', live: true, desc: 'Receive the full return of an index without owning it, and pay a funding rate for it.', terms: { notional: 5000000, funding: 5, growth: 7, years: 3 }, who: 'Kestrel Capital', poss: 'Kestrel Capital’s' },
  { id: 'ceg', cat: 'Credit protection', name: 'Loan guarantee', type: 'CEG', fam: 'CEG', live: true, desc: 'A guarantor covers a loan if the borrower defaults, in exchange for a regular fee.', terms: { covered: 2000000, fee: 1.2, years: 5, def: 3, rec: 40 }, who: 'Harbour Bank', poss: 'Harbour Bank’s' },
  { id: 'cec', cat: 'Credit protection', name: 'Collateral', type: 'CEC', fam: 'CEC', live: true, desc: 'Assets pledged against a loan, which the lender can claim if repayments stop.', terms: { loan: 1000000, oz: 400, gold: 2300, years: 5, def: 3 }, who: 'Harbour Bank', poss: 'Harbour Bank’s' },
  { id: 'cds', cat: 'Credit protection', name: 'Credit default swap', type: 'CDSWP', fam: 'CDSWP', live: true, desc: 'Pay a regular premium for a payout if a named borrower defaults.', terms: { notional: 10000000, spread: 120, years: 5, def: 3, rec: 40 }, who: 'Pinecrest Pension Fund', poss: 'Pinecrest Pension Fund’s' },
  { id: 'cln', cat: 'Credit protection', name: 'Credit-linked note', type: 'CLNTE', fam: 'CLNTE', live: true, desc: 'A high-coupon note that repays only what is recovered if a named borrower defaults.', terms: { amount: 1000000, coupon: 7, years: 5, def: 0, rec: 40 }, who: 'Elif', poss: 'Elif’s' },
  { id: 'margin', cat: 'Credit protection', name: 'Variation margin', type: 'MAR', fam: 'MAR', live: true, desc: 'Collateral that moves every month to follow the value of a derivatives position.', terms: { im: 500000, exposure: 10000000, vol: 3, mta: 50000, months: 12 }, who: 'Northwind', poss: 'Northwind’s' },
  { id: 'repo', cat: 'Credit protection', name: 'Repo', type: 'REP', fam: 'REP', live: true, desc: 'Lend cash against a bond, with margin called as the bond’s price moves.', terms: { cash: 10000000, rate: 4, months: 6, haircut: 2, vol: 1.5 }, who: 'Atlas Fund', poss: 'Atlas Fund’s' },
  { id: 'safe', cat: 'Start-up funding', name: 'SAFE', type: 'SAFE', fam: 'SAFE', live: true, desc: 'Invest in a start-up now and receive shares at its next priced funding round.', terms: { invest: 500000, cap: 8000000, disc: 20, price: 1.5, months: 18, outcome: 'CNV' }, who: 'Ravi', poss: 'Ravi’s' },
  { id: 'convertible', cat: 'Start-up funding', name: 'Convertible note', type: 'ECN', fam: 'ECN', live: true, desc: 'Lend to a start-up and convert the loan and its interest into shares at the next round.', terms: { invest: 500000, rate: 6, years: 2, cap: 8000000, disc: 20, price: 1.5, months: 18, outcome: 'CNV' }, who: 'Chen', poss: 'Chen’s' },
];

export const productById = (id: string): Product | undefined => PRODUCTS.find((p) => p.id === id);

/** The small bar glyph on each gallery card: interest (i), principal (p)
 * and purchase/sale (o) heights for 14 periods. */
export function glyph(type: string): { i: number; p: number; o: number }[] {
  const a = [];
  for (let k = 0; k < 14; k++) {
    let i = 0;
    let p = 0;
    let o = 0;
    switch (type) {
      case 'ANN': i = Math.max(3, 24 - k * 1.6); p = 30 - i; break;
      case 'PAM': i = 7; if (k === 13) p = 34; break;
      case 'LAM': p = 12; i = Math.max(2, 22 - k * 1.5); break;
      case 'NAM': i = 9; if (k === 13) p = 33; break;
      case 'UMP': p = [14, 0, 20, 8, 0, 24, 10, 0, 16, 6, 0, 28, 12, 8][k]; i = k % 4 === 3 ? 3 : 0; break;
      case 'STK': o = k === 0 ? 34 : k === 13 ? 40 : k % 3 === 0 ? 5 : 0; break;
      case 'COM': o = k === 0 ? 32 : k === 13 ? 40 : 0; break;
      case 'FXOUT': o = k === 13 ? 38 : k === 0 ? 4 : 0; break;
      case 'SWAPS': i = 12; p = Math.round(9 + 6 * Math.sin(k / 2)); break;
      case 'OPTNS': o = k === 0 ? 10 : k === 13 ? 38 : 0; break;
      case 'CEG': i = k % 2 === 0 ? 5 : 0; if (k === 10) p = 30; break;
      case 'CSH': o = k === 0 ? 30 : 0; break;
      case 'CAPFL': i = 3; if (k === 5 || k === 6 || k === 9) p = 14; break;
      case 'CEC': if (k === 0 || k === 13) o = 34; break;
      case 'ANX': i = k < 4 ? 9 - k * 0.5 : 18 - k * 0.9; p = (k < 4 ? 16 : 26) - i; break;
      case 'NAX': i = 14; p = k < 3 ? 0 : 4 + k * 1.2; if (k === 13) p = 30; break;
      case 'LAX': p = k < 5 ? 5 : 16; i = Math.max(2, 18 - k * 1.2); break;
      case 'CLM': if (k === 0) o = 30; if (k === 13) { p = 34; i = 6; } break;
      case 'PBN': i = 8; if (k === 0) o = 34; break;
      case 'SWPPV': p = Math.round(10 + 8 * Math.sin(k / 2.2)); break;
      case 'FUTUR': if (k === 13) p = 36; break;
      case 'BNDCP': if (k < 9) i = 8; if (k === 8) p = 34; break;
      case 'BNDWR': i = 6; if (k === 6) o = 20; if (k === 13) p = 34; break;
      case 'BCS': i = k < 8 ? 10 : 3; if (k === 13) p = 34; break;
      case 'CDSWP': i = k % 2 === 0 ? 4 : 0; if (k === 9) p = 36; break;
      case 'TRSWP': p = Math.max(0, Math.round(14 * Math.sin(k / 1.6) + 6)); i = 5; break;
      case 'CLNTE': i = k < 9 ? 9 : 0; if (k === 9) p = 18; break;
      case 'MAR': p = Math.abs(Math.round(16 * Math.sin(k / 1.8))); break;
      case 'REP': if (k === 0) o = 30; p = k > 0 && k < 13 ? Math.abs(Math.round(8 * Math.sin(k))) : 0; if (k === 13) { o = 32; i = 4; } break;
      case 'SAFE': if (k === 0) o = 20; if (k === 9) o = 38; break;
      case 'ECN': if (k === 0) o = 20; i = k > 0 && k < 9 ? 2 : 0; if (k === 9) o = 40; break;
    }
    a.push({ i, p, o });
  }
  return a;
}

/** Spec documentation, linked from every inspector. */
export const SPEC_URL = 'https://documentation.actusfrf.org/';
