// The Advanced page pipeline: every engine type evaluates from its spec
// defaults, scenarios reach the engine, and the matrix is consistent.
import { beforeAll, describe, expect, it } from 'vitest';

import { engine } from '../src/lib/engine';
import { TYPE_DESCRIPTIONS } from '../src/lib/advanced/types';
import { buildMatrix, run, scenarioJson } from '../src/lib/advanced/run';
import { loadTestEngine } from './engine';

beforeAll(loadTestEngine);

const defaults = (type: string): Record<string, string> =>
  Object.fromEntries(engine.paramSpecs(type).map((s) => [s.key, s.value]));

describe('Advanced', () => {
  it('describes every engine type', () => {
    for (const t of engine.contractTypes()) expect(TYPE_DESCRIPTIONS[t.acronym], t.acronym).toBeDefined();
  });

  it('evaluates every engine type from its spec defaults', () => {
    for (const t of engine.contractTypes()) {
      const r = run(t.acronym, defaults(t.acronym), null);
      expect(r.error, t.acronym).toBe('');
      expect(r.report.valid, t.acronym).toBe(true);
    }
  });

  it('evaluates PAM from its spec defaults', () => {
    const r = run('PAM', defaults('PAM'), null);
    expect(r.error).toBe('');
    expect(r.report.valid).toBe(true);
    const types = r.result!.events.map((e) => e.eventType);
    expect(types[0]).toBe('IED');
    expect(types).toContain('MD');
  });

  it('reports engine errors instead of throwing', () => {
    const v = defaults('PAM');
    v.notionalPrincipal = '';
    const r = run('PAM', v, null);
    expect(r.result === null || r.report.valid === false || r.error !== '').toBe(true);
  });

  it('builds scenario JSON only when there are entries', () => {
    expect(scenarioJson([], [])).toBeNull();
    const s = JSON.parse(
      scenarioJson(
        [{ id: 0, code: 'REF', time: '2014-01-01', value: '0.04' }],
        [{ id: 1, eventType: 'PP', time: '2014-06-01', payoff: '100' }],
      )!,
    );
    expect(s.rates).toEqual({ REF: { '2014-01-01T00:00:00': 0.04 } });
    expect(s.observedEvents).toEqual([{ eventType: 'PP', time: '2014-06-01T00:00:00', payoff: '100' }]);
  });

  it('marks contractType applicable and PAM notional required', () => {
    const attrs = engine.attributeMeta();
    const m = buildMatrix(engine.applicabilityMatrix(), attrs);
    const pam = m.rows.find((r) => r.acronym === 'PAM')!;
    const at = (id: string) => pam.cells[attrs.findIndex((a) => a.identifier === id)];
    expect(at('contractType')).toBe('applicable');
    expect(['base', 'required']).toContain(at('notionalPrincipal'));
    expect(m.rows.every((r) => r.cells.length === attrs.length)).toBe(true);
  });
});
