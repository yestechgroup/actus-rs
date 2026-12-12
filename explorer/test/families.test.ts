import { beforeAll, describe, expect, it } from 'vitest';
import { loadTestEngine } from './engine';
import { FAM, type Narr } from '../src/lib/families';
import { PRODUCTS } from '../src/lib/catalog';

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
