import { beforeAll, describe, expect, it } from 'vitest';
import { loadTestEngine } from './engine';
import { simulate } from '../src/lib/loans';
import type { LoanTerms } from '../src/lib/catalog';

const mortgage: LoanTerms = { principal: 500000, rate: 5, years: 25, freq: 'M', variable: false };

beforeAll(loadTestEngine);

describe('loans through the engine', () => {
  it('a 25-year monthly annuity has 300 equal repayments that clear the loan', () => {
    const sim = simulate(mortgage, 'ANN');
    const pays = sim.ev.filter((e) => e.kind === 'PAY');
    expect(pays).toHaveLength(300);
    expect(sim.ev[0].kind).toBe('IED');
    expect(sim.ev[0].cash).toBe(500000);
    // The textbook annuity: P r / (1 - (1 + r)^-n).
    const r = 0.05 / 12;
    const annuity = (500000 * r) / (1 - (1 + r) ** -300);
    expect(sim.firstPay).toBeCloseTo(annuity, 2);
    expect(pays[pays.length - 1].balAfter).toBe(0);
    expect(pays[pays.length - 1].codes).toEqual(['IP', 'MD']);
    expect(pays[0].codes).toEqual(['IP', 'PR']);
    expect(sim.totPaid).toBeCloseTo(annuity * 300, 0);
    // First payment year fraction is a 30E/360 month.
    expect(pays[0].yf).toBeCloseTo(1 / 12, 10);
  });

  it('a bullet loan pays interest only and the principal at maturity', () => {
    const sim = simulate({ principal: 500000, rate: 6, years: 5, freq: 'Q', variable: false }, 'PAM');
    const pays = sim.ev.filter((e) => e.kind === 'PAY');
    expect(pays).toHaveLength(20);
    expect(pays[0].interest).toBeCloseTo(7500, 6);
    expect(pays[0].principal).toBe(0);
    expect(sim.lastPay).toBeCloseTo(507500, 6);
  });

  it('a linear amortizer repays the same principal every period', () => {
    const sim = simulate({ principal: 250000, rate: 6, years: 10, freq: 'M', variable: false }, 'LAM');
    const pays = sim.ev.filter((e) => e.kind === 'PAY');
    expect(pays).toHaveLength(120);
    expect(pays[0].principal).toBeCloseTo(250000 / 120, 6);
    expect(pays[1].interest).toBeLessThan(pays[0].interest);
  });

  it('a variable rate resets every year and re-fixes the annuity', () => {
    const sim = simulate({ ...mortgage, variable: true }, 'ANN');
    const resets = sim.ev.filter((e) => e.kind === 'RR');
    expect(resets.length).toBe(24);
    expect(resets[0].rateBefore).toBeCloseTo(0.05, 10);
    expect(resets[0].rateAfter).toBeCloseTo(0.0525, 10);
    expect(resets[0].payAfter).toBeGreaterThan(resets[0].payBefore);
    // Events are in time order.
    for (let i = 1; i < sim.ev.length; i++) expect(sim.ev[i].t).toBeGreaterThanOrEqual(sim.ev[i - 1].t);
  });

  it('fortnightly repayments run every 14 days', () => {
    const sim = simulate({ ...mortgage, freq: 'F', years: 2 }, 'ANN');
    const pays = sim.ev.filter((e) => e.kind === 'PAY');
    expect(pays).toHaveLength(52);
    expect(pays[1].date.getTime() - pays[0].date.getTime()).toBe(14 * 86400000);
  });
});
