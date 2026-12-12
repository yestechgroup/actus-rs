// The Advanced page's evaluation pipeline: form values → terms → validation
// → engine evaluation (with an optional risk-factor scenario), plus the
// applicability matrix. Pure functions over the engine, so they are tested
// without a browser.
import { engine, type ApplicabilityEntry, type AttributeMeta, type EvaluationResult } from '../engine';
import type { ValidationReport } from './view';

export interface RateObservation {
  id: number;
  code: string;
  /** `YYYY-MM-DD` */
  time: string;
  value: string;
}

export interface ObservedEventInput {
  id: number;
  eventType: string;
  /** `YYYY-MM-DD` */
  time: string;
  payoff: string;
}

/** The scenario JSON for the engine, or null when there is nothing in it. */
export function scenarioJson(rates: RateObservation[], events: ObservedEventInput[]): string | null {
  if (!rates.length && !events.length) return null;
  const scenario: Record<string, unknown> = {};
  if (rates.length) {
    const series: Record<string, Record<string, number>> = {};
    for (const r of rates) {
      (series[r.code] ??= {})[`${r.time}T00:00:00`] = Number(r.value);
    }
    scenario.rates = series;
  }
  if (events.length) {
    scenario.observedEvents = events.map((e) => ({ eventType: e.eventType, time: `${e.time}T00:00:00`, payoff: e.payoff }));
  }
  return JSON.stringify(scenario);
}

export interface Run {
  terms: string;
  reportRaw: string;
  report: ValidationReport;
  result: EvaluationResult | null;
  error: string;
  scenario: string | null;
}

const errorText = (e: unknown): string => (e instanceof Error ? e.message : String(e));

export function run(contractType: string, values: Record<string, string>, scenario: string | null): Run {
  let terms = '{}';
  try {
    terms = engine.buildTerms(contractType, values);
  } catch (e) {
    return { terms, reportRaw: '', report: { valid: false, errors: [], termStatus: {} }, result: null, error: errorText(e), scenario };
  }
  const reportRaw = engine.validate(terms);
  let report: ValidationReport;
  try {
    report = JSON.parse(reportRaw) as ValidationReport;
  } catch {
    report = { valid: true, errors: [], termStatus: {} };
  }
  try {
    const result = JSON.parse(engine.evaluateRaw(terms, scenario)) as EvaluationResult;
    return { terms, reportRaw, report, result, error: '', scenario };
  } catch (e) {
    // The engine rejects the contract (a missing attribute, an unobserved
    // risk factor…): show its message rather than failing silently.
    return { terms, reportRaw, report, result: null, error: errorText(e), scenario };
  }
}

export type Level = 'base' | 'required' | 'applicable' | 'none';

export interface Matrix {
  attributes: AttributeMeta[];
  rows: { acronym: string; cells: Level[] }[];
}

/** Which attributes each contract type requires or accepts. */
export function buildMatrix(entries: ApplicabilityEntry[], attributes: AttributeMeta[]): Matrix {
  return {
    attributes,
    rows: entries.map((e) => {
      const base = new Set(e.baseRequired);
      const req = new Set(e.required);
      const app = new Set(e.applicable);
      return {
        acronym: e.acronym,
        cells: attributes.map((a): Level =>
          a.identifier === 'contractType' ? 'applicable' : base.has(a.identifier) ? 'base' : req.has(a.identifier) ? 'required' : app.has(a.identifier) ? 'applicable' : 'none',
        ),
      };
    }),
  };
}

export function prettyJson(raw: string): string {
  try {
    return JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    return raw;
  }
}
