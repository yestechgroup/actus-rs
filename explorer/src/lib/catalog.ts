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

export type FamilyKey = 'UMP' | 'STK' | 'SWAPS' | 'FXOUT' | 'OPTNS' | 'CEG';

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
  { id: 'nam', cat: 'Borrowing and lending', name: 'Negative amortisation loan', type: 'NAM', desc: 'Repayments smaller than the interest due, so unpaid interest is added to the debt.' },
  { id: 'savings', cat: 'Saving and cash', name: 'Savings account', type: 'UMP', fam: 'UMP', live: true, desc: 'Pay money in whenever you like and earn interest. There is no fixed end date.', terms: { open: 10000, monthly: 500, rate: 3.5, years: 5 }, who: 'Maya', poss: 'Maya’s' },
  { id: 'cash', cat: 'Saving and cash', name: 'Cash holding', type: 'CSH', desc: 'A balance in one currency with no schedule at all. The simplest contract in ACTUS.' },
  { id: 'stock', cat: 'Investing', name: 'Shares in a company', type: 'STK', fam: 'STK', live: true, desc: 'Buy shares, collect dividends, and sell at whatever the market pays.', terms: { shares: 200, price: 50, dy: 3, growth: 6, years: 5 }, who: 'Daniel', poss: 'Daniel’s' },
  { id: 'com', cat: 'Investing', name: 'Gold holding', type: 'COM', desc: 'Own a quantity of a commodity whose value moves with its market price.' },
  { id: 'swap', cat: 'Hedging and derivatives', name: 'Interest rate swap', type: 'SWAPS', fam: 'SWAPS', live: true, desc: 'Two companies swap a fixed interest rate for a floating one on the same notional amount.', terms: { notional: 10000000, fixed: 4, float0: 3.5, years: 5 }, who: 'Northwind', poss: 'Northwind’s' },
  { id: 'fx', cat: 'Hedging and derivatives', name: 'Currency forward', type: 'FXOUT', fam: 'FXOUT', live: true, desc: 'Lock in an exchange rate today for a payment that falls due later.', terms: { notional: 1000000, fwd: 1.1, spot: 1.14, months: 12 }, who: 'Atlas', poss: 'Atlas’s' },
  { id: 'opt', cat: 'Hedging and derivatives', name: 'Share option', type: 'OPTNS', fam: 'OPTNS', live: true, desc: 'Pay a premium now for the right, not the obligation, to buy or sell a share at a fixed price.', terms: { qty: 1000, strike: 100, premium: 6, spot: 115, months: 6, kind: 'C' }, who: 'Lena', poss: 'Lena’s' },
  { id: 'cap', cat: 'Hedging and derivatives', name: 'Interest rate cap', type: 'CAPFL', desc: 'Pays out whenever a floating interest rate rises above an agreed ceiling.' },
  { id: 'ceg', cat: 'Credit protection', name: 'Loan guarantee', type: 'CEG', fam: 'CEG', live: true, desc: 'A guarantor covers a loan if the borrower defaults, in exchange for a regular fee.', terms: { covered: 2000000, fee: 1.2, years: 5, def: 3, rec: 40 }, who: 'Harbour Bank', poss: 'Harbour Bank’s' },
  { id: 'cec', cat: 'Credit protection', name: 'Collateral', type: 'CEC', desc: 'Assets pledged against a loan, which the lender can claim if repayments stop.' },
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
    }
    a.push({ i, p, o });
  }
  return a;
}

/** Spec documentation, linked from every inspector. */
export const SPEC_URL = 'https://documentation.actusfrf.org/';
