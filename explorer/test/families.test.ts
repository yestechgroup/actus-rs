import { beforeAll, describe, expect, it } from 'vitest';
import { loadTestEngine } from './engine';
import { FAM, type Narr } from '../src/lib/families';
import { PRODUCTS } from '../src/lib/catalog';
import { engine } from '../src/lib/engine';

const narr = (who: string): Narr => ({ narr: true, W: who, w: who, vb: (a) => a, Poss: `${who}’s` });
const terms = (id: string) => ({ ...PRODUCTS.find((p) => p.id === id)!.terms! });
const stat = (f: ReturnType<(typeof FAM)['UMP']>, label: string) => f.stats.find((s) => s.label === label)!.raw;

beforeAll(loadTestEngine);

describe('family adapters through the engine', () => {
  it('savings: 59 deposits, quarterly interest credits, the balance paid out at close', () => {
    const f = FAM.UMP(terms('savings') as never, narr('Maya'));
    expect(f.ev.filter((e) => e.codes[0] === 'PI')).toHaveLength(59);
    expect(f.ev.filter((e) => e.codes[0] === 'IPCI').length).toBeGreaterThanOrEqual(19);
    const close = f.ev[f.ev.length - 1];
    expect(close.codes).toEqual(['TD']);
    expect(stat(f, 'Total deposited')).toBe(10000 + 59 * 500);
    // Payout = deposits + interest.
    const paid = close.comps.reduce((a, c) => a + c.v, 0);
    expect(paid).toBeCloseTo(stat(f, 'Paid out at close'), 6);
    expect(stat(f, 'Interest earned')).toBeGreaterThan(3000);
    expect(stat(f, 'Interest earned')).toBeLessThan(6000);
  });

  it('shares: purchase, 20 dividends and the sale', () => {
    const f = FAM.STK(terms('stock') as never, narr('Daniel'));
    expect(f.ev[0].comps[0].v).toBe(-10000);
    expect(f.ev.filter((e) => e.codes[0] === 'DV')).toHaveLength(20);
    expect(f.ev[f.ev.length - 1].codes).toEqual(['TD']);
    expect(stat(f, 'Sale proceeds')).toBeGreaterThan(0);
  });

  it('swap: 20 net settlements equal floating minus fixed, 19 resets', () => {
    const f = FAM.SWAPS(terms('swap') as never, narr('Northwind'));
    const ips = f.ev.filter((e) => e.codes[0] === 'IP₁');
    expect(ips).toHaveLength(20);
    expect(f.ev.filter((e) => e.codes[0] === 'RR')).toHaveLength(19);
    for (const e of ips) {
      const net = Number(e.raw[0].payoff);
      expect(e.comps[0].v + e.comps[1].v).toBeCloseTo(net, 4);
      expect(e.comps[0].v).toBeCloseTo(-100000, 4); // 4% fixed on 10M a quarter
    }
  });

  it('fx forward: the engine’s cash settlement is the gain against the market', () => {
    const f = FAM.FXOUT(terms('fx') as never, narr('Atlas'));
    // 1M euros at 1.14 against 1.10: 40,000 dollars.
    expect(stat(f, 'Gain against the market')).toBeCloseTo(40000, 4);
    expect(f.payoff!.ys[0]).toBeLessThan(0);
    expect(f.payoff!.ys[f.payoff!.ys.length - 1]).toBeGreaterThan(0);
  });

  it('option: a call 15 in the money on 1000 shares pays 15,000', () => {
    const f = FAM.OPTNS(terms('opt') as never, narr('Lena'));
    expect(stat(f, 'Payoff at expiry')).toBeCloseTo(15000, 6);
    expect(stat(f, 'Profit or loss')).toBeCloseTo(9000, 6);
    const put = FAM.OPTNS({ ...terms('opt'), kind: 'P' } as never, narr('Lena'));
    expect(stat(put, 'Payoff at expiry')).toBe(0);
    // Payoff curve floor is minus the premium.
    expect(Math.min(...f.payoff!.ys)).toBeCloseTo(-6000, 6);
  });

  it('guarantee: a default in year 3 pays the unrecovered share', () => {
    const f = FAM.CEG(terms('ceg') as never, narr('Harbour Bank'));
    const xd = f.ev.find((e) => e.codes[0] === 'XD')!;
    expect(xd.date.getUTCFullYear()).toBe(2029);
    expect(stat(f, 'Guarantee payout')).toBeGreaterThanOrEqual(1200000);
    expect(stat(f, 'Guarantee payout')).toBeLessThan(1210000);
    const never = FAM.CEG({ ...terms('ceg'), def: 0 } as never, narr('Harbour Bank'));
    expect(stat(never, 'Guarantee payout')).toBe(0);
    expect(never.ev[never.ev.length - 1].codes).toEqual(['MD']);
    expect(stat(never, 'Fees paid')).toBeCloseTo(20 * 6000, 6);
  });
});

const fam = (id: string, over: Record<string, number | string> = {}) => {
  const p = PRODUCTS.find((x) => x.id === id)!;
  return FAM[p.fam!]({ ...p.terms!, ...over } as never, narr(p.who!));
};
const codesOf = (f: ReturnType<typeof fam>) => f.ev.map((e) => e.codes.join('+'));
const net = (e: ReturnType<typeof fam>['ev'][number]) => e.comps.reduce((a, c) => a + c.v, 0);

describe('every implemented contract type is explorable', () => {
  it('each engine type has a live product with an adapter', () => {
    const live = new Set(PRODUCTS.filter((p) => p.live).map((p) => p.type));
    for (const t of engine.contractTypes()) expect(live, t.acronym).toContain(t.acronym);
    for (const p of PRODUCTS) expect(p.live, p.id).toBe(true);
    for (const p of PRODUCTS.filter((x) => x.fam)) expect(FAM[p.fam!], p.id).toBeTypeOf('function');
  });

  it('every family product evaluates at its defaults, slider extremes and every option', () => {
    for (const p of PRODUCTS.filter((x) => x.fam)) {
      const base = fam(p.id);
      const variants: Record<string, number | string>[] = [{}];
      for (const sl of base.sliders) variants.push({ [sl.k]: sl.min }, { [sl.k]: sl.max });
      for (const sg of base.segs ?? []) for (const [v] of sg.opts) variants.push({ [sg.k]: v });
      if (base.payoff) variants.push({ [base.payoff.k]: base.payoff.lo }, { [base.payoff.k]: base.payoff.hi });
      for (const v of variants) {
        const label = `${p.id} ${JSON.stringify(v)}`;
        const f = fam(p.id, v);
        expect(f.ev.length, label).toBeGreaterThan(0);
        expect(f.maxT, label).toBeGreaterThan(0);
        for (const s of f.stats) expect(Number.isFinite(s.raw), `${label} ${s.label}`).toBe(true);
        for (const e of f.ev) {
          expect(e.title, label).toBeTruthy();
          expect(e.lead, label).not.toMatch(/NaN|undefined|Infinity/);
          for (const c of e.comps) expect(Number.isFinite(c.v), label).toBe(true);
        }
        for (let i = 1; i < f.ev.length; i++) expect(f.ev[i].t, label).toBeGreaterThanOrEqual(f.ev[i - 1].t);
      }
    }
  });
});

describe('lending products', () => {
  it('negative amortisation: payments below the interest grow the debt, repaid at the end', () => {
    const f = fam('nam');
    expect(f.ev).toHaveLength(121);
    // 300,000 at 6%: 1,500 of interest a month against a 1,200 payment.
    expect(f.ev[1].comps).toEqual([{ label: 'Interest paid', v: -1200, tone: 'i' }]);
    expect(f.ev[1].lineVal).toBeCloseTo(300300, 6);
    expect(stat(f, 'Highest balance')).toBeGreaterThan(300000);
    expect(stat(f, 'Due on the last day')).toBeCloseTo(stat(f, 'Highest balance'), 6);
    // A payment above the interest amortises it instead.
    const amortising = fam('nam', { payment: 3500 });
    expect(stat(amortising, 'Highest balance')).toBe(300000);
  });

  it('step-rate mortgage: the instalment is recalculated once the rate steps up', () => {
    const f = fam('step-rate');
    expect(f.ev).toHaveLength(301);
    expect(codesOf(f)[24]).toBe('PR+IP+RRF');
    expect(stat(f, 'Payment after the step')).toBeGreaterThan(stat(f, 'First payment') + 500);
    expect(f.ev[f.ev.length - 1].lineVal).toBe(0);
  });

  it('graduated payments rise by the step each year', () => {
    const f = fam('graduated');
    expect(stat(f, 'Final payment')).toBeCloseTo(1300 * 1.075 ** 5, 1);
    const pays = f.ev.filter((e) => e.codes.includes('PR')).map((e) => -net(e));
    expect(pays[0]).toBeCloseTo(1300, 6);
    expect(pays[11]).toBeCloseTo(1397.5, 6);
  });

  it('step-up loan: 15,000 a quarter for two years, then 20,000', () => {
    const f = fam('step-up');
    const prin = f.ev.filter((e) => e.codes[0] === 'PR').map((e) => e.comps.find((c) => c.label === 'Principal')!.v);
    expect(prin[0]).toBe(-15000);
    expect(prin[8]).toBe(-20000);
    expect(f.ev[f.ev.length - 1].codes).toEqual(['IP', 'MD']);
  });

  it('call money capitalises monthly until the call, then repays after the notice', () => {
    const f = fam('call-money');
    // The last month before the call is a stub, paid by the final IP (SI-048).
    expect(codesOf(f)).toEqual(['IED', 'IPCI', 'IPCI', 'IPCI', 'IPCI', 'IPCI', 'IPCI', 'XD', 'IP+STD']);
    const xd = f.ev[7];
    const std = f.ev[8];
    expect((std.date.getTime() - xd.date.getTime()) / 864e5).toBe(7);
    expect(stat(f, 'Repaid at the end')).toBeCloseTo(5000000 + stat(f, 'Interest earned'), 4);
  });
});

describe('cash, bonds and holdings', () => {
  it('cash: one statement a month, the balance never moves', () => {
    const f = fam('cash');
    expect(f.ev).toHaveLength(12);
    for (const e of f.ev) expect(e.lineVal).toBe(25000);
  });

  it('perpetual bond: coupons and a sale, never a maturity', () => {
    const f = fam('perpetual');
    expect(codesOf(f)).not.toContain('MD');
    expect(f.ev.filter((e) => e.codes.includes('IP'))).toHaveLength(24);
    expect(stat(f, 'Coupons received')).toBeCloseTo(24 * 2250, 6);
    expect(stat(f, 'Net result')).toBeCloseTo(24 * 2250 - 8000, 6);
  });

  it('gold: sold at the observed price', () => {
    const f = fam('com');
    expect(stat(f, 'Gain or loss')).toBeCloseTo(50 * (2750 - 2400), 6);
    expect(f.payoff!.f(2400)).toBeCloseTo(0, 6);
  });

  it('callable bond: called after four years at 102', () => {
    const f = fam('callable');
    expect(codesOf(f)[codesOf(f).length - 1]).toBe('IP+XD+STD');
    expect(stat(f, 'Repaid')).toBeCloseTo(1020000, 6);
    expect(stat(f, 'Coupons received')).toBeCloseTo(8 * 30000, 6);
    const never = fam('callable', { ex: 0 });
    expect(stat(never, 'Coupons received')).toBeCloseTo(20 * 30000, 6);
  });

  it('bond with warrants: the warrants settle in cash and the bond carries on', () => {
    const f = fam('warrant');
    expect(stat(f, 'Warrant payout')).toBeCloseTo(10000 * (32 - 25), 6);
    expect(f.ev[f.ev.length - 1].title).toBe('Bond matures');
    expect(fam('warrant', { spot: 20 }).stats.find((s) => s.label === 'Warrant payout')!.raw).toBe(0);
  });
});

describe('derivatives', () => {
  it('plain vanilla swap: each settlement is notional × (floating − fixed) for the quarter', () => {
    const f = fam('plain-swap');
    expect(f.ev.filter((e) => e.codes.includes('IP'))).toHaveLength(16);
    expect(stat(f, 'Net result')).toBeCloseTo(stat(f, 'Floating received') - stat(f, 'Fixed paid'), 4);
  });

  it('index future: 250 points on 10 contracts at $50 a point', () => {
    expect(stat(fam('future'), 'Gain or loss')).toBeCloseTo(125000, 6);
    expect(stat(fam('future', { side: 'S' }), 'Gain or loss')).toBeCloseTo(-125000, 6);
  });

  it('cap pays only in quarters above the strike; a floor only below', () => {
    const f = fam('cap');
    for (const e of f.ev.filter((x) => x.codes[0] === 'IP' && x.comps.length)) expect(e.lineVal!).toBeGreaterThan(4.5);
    expect(stat(f, 'Total payouts')).toBeGreaterThan(0);
    const floor = fam('cap', { kind: 'F', strike: 3.5 });
    for (const e of floor.ev.filter((x) => x.comps.length)) expect(e.lineVal!).toBeLessThan(3.5);
  });

  it('barrier note: the coupon drops after the crossing', () => {
    const f = fam('barrier');
    const i = f.ev.findIndex((e) => e.codes.includes('BDC'));
    expect(i).toBeGreaterThan(0);
    const after = f.ev.slice(i + 1).filter((e) => e.codes.includes('IP'));
    expect(after[0].comps.find((c) => c.label === 'Coupon')!.v).toBeCloseTo(5000, 6);
    expect(fam('barrier', { trend: 10 }).ev.some((e) => e.codes.includes('BDC'))).toBe(false);
  });

  it('total return swap: index return less funding, quarter by quarter', () => {
    const f = fam('trs');
    for (const e of f.ev.filter((x) => x.raw.length)) expect(net(e)).toBeCloseTo(Number(e.raw.find((r) => r.eventType === 'IP')?.payoff ?? 0), 4);
    expect(stat(f, 'Funding paid')).toBeCloseTo(12 * 62500, 4);
  });
});

describe('credit products', () => {
  it('credit default swap: premiums, then the protection less accrued premium', () => {
    const f = fam('cds');
    expect(stat(f, 'Protection payout')).toBeGreaterThan(5980000);
    expect(stat(f, 'Protection payout')).toBeLessThan(6000000);
    const never = fam('cds', { def: 0 });
    expect(stat(never, 'Premiums paid')).toBeCloseTo(20 * 30000, 6);
    expect(never.ev[never.ev.length - 1].codes).toEqual(['MD']);
  });

  it('credit-linked note: a default repays only the recovery', () => {
    expect(stat(fam('cln'), 'Principal returned')).toBe(1000000);
    const d = fam('cln', { def: 3 });
    expect(stat(d, 'Principal returned')).toBeCloseTo(400000, 6);
    expect(codesOf(d)).toContain('XD');
  });

  it('collateral: the recovery is capped at the gold’s value', () => {
    expect(stat(fam('cec'), 'Recovered')).toBeCloseTo(400 * 2300, 6);
    expect(stat(fam('cec', { oz: 1000 }), 'Recovered')).toBeCloseTo(1000000, 6);
    expect(stat(fam('cec', { def: 0 }), 'Recovered')).toBe(0);
  });

  it('margin: initial margin, variation calls and the balance returned', () => {
    const f = fam('margin');
    expect(f.ev[0].comps[0].v).toBe(500000);
    const total = f.ev.reduce((a, e) => a + net(e), 0);
    expect(total).toBeCloseTo(0, 4);
  });

  it('repo: cash back with interest; margin nets to zero', () => {
    const f = fam('repo');
    expect(stat(f, 'Repo interest')).toBeCloseTo(10000000 * 0.04 * 0.5, 4);
    const margin = f.ev.flatMap((e) => e.raw).filter((r) => r.eventType === 'MR').reduce((a, r) => a + Number(r.payoff), 0);
    expect(margin).toBeCloseTo(0, 4);
  });
});

describe('start-up funding', () => {
  it('SAFE converts at the cap price into shares', () => {
    // Post-money cap: (8M − 0.5M) / 10M = $0.75 a share, below 1.5 × 0.8.
    expect(stat(fam('safe'), 'Shares received')).toBeCloseTo(500000 / 0.75, 4);
    expect(stat(fam('safe', { outcome: 'LIQ', price: 3 }), 'Cash back')).toBeCloseTo((500000 / 0.75) * 3, 4);
    expect(stat(fam('safe', { outcome: 'DIS' }), 'Cash back')).toBe(500000);
  });

  it('convertible note converts with its interest, or is repaid at maturity', () => {
    const f = fam('convertible');
    expect(stat(f, 'Shares received')).toBeGreaterThan(500000 / 0.75);
    const repaid = fam('convertible', { outcome: 'NONE' });
    expect(stat(repaid, 'Cash back')).toBeCloseTo(560000, 6);
    expect(codesOf(repaid)).toEqual(['IED', 'IP+MD']);
  });
});
