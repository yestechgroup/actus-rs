// The actus-rs engine, compiled to WebAssembly (crates/actus-wasm). Every
// figure in the Explorer comes from these calls: the UI builds ACTUS terms
// (and, where a product depends on the market, a risk factor scenario),
// evaluates them here, and narrates the events that come back.
import init, * as wasm from 'actus-wasm';

/** One evaluated event: payoff plus the post-event contract state. */
export interface EventDto {
  eventDate: string;
  eventType: string;
  payoff: string;
  currency: string | null;
  notionalPrincipal: string;
  nominalInterestRate: string;
  accruedInterest: string;
  contractPerformance: string;
  nonPerformingDate: string | null;
  feeAccrued?: string;
  nextPrincipalRedemptionPayment?: string;
  interestCalculationBaseAmount?: string;
  notionalScalingMultiplier?: string;
  interestScalingMultiplier?: string;
  /** The asset a non-cash leg delivers (SI-058), e.g. a SAFE's shares; absent for cash-only events. */
  deliveredAsset?: string;
  /** The role-signed delivered quantity (positive: received); absent for cash-only events. */
  deliveredQuantity?: string;
}

export interface EvaluationResult {
  events: EventDto[];
  contractStatus: string;
}

/** ACTUS contract terms, keyed by dictionary identifier. */
export type Terms = Record<string, unknown>;

/** Risk factor scenario, as `evaluate_with_risk` reads it. */
export interface Scenario {
  rates?: Record<string, Record<string, number>>;
  fxRates?: Record<string, Record<string, number>>;
  unitPrices?: Record<string, Record<string, number>>;
  observedEvents?: { eventType: string; time: string; payoff: string }[];
  creditEvents?: { time: string; performance: string; contractId?: string }[];
}

let ready: Promise<void> | null = null;
let loaded = false;

/** Loads the engine once. Pass the module bytes outside the browser. */
export function loadEngine(input?: BufferSource): Promise<void> {
  if (loaded) return Promise.resolve();
  if (input) {
    wasm.initSync({ module: input });
    loaded = true;
    return Promise.resolve();
  }
  ready ??= init().then(() => {
    loaded = true;
  });
  return ready;
}

export function engineLoaded(): boolean {
  return loaded;
}

function hasEntries(scenario: Scenario | undefined): boolean {
  return !!scenario && Object.values(scenario).some((v) => (Array.isArray(v) ? v.length : v && Object.keys(v).length));
}

/** Evaluates terms (and an optional scenario). Throws the engine's message. */
export function evaluate(terms: Terms, scenario?: Scenario): EvaluationResult {
  const json = JSON.stringify(terms);
  const raw = hasEntries(scenario)
    ? wasm.evaluate_with_risk(json, JSON.stringify(scenario))
    : wasm.evaluate(json);
  return JSON.parse(raw) as EvaluationResult;
}

export const engine = {
  contractTypes: (): { acronym: string; identifier: string; name: string; category: string | null }[] =>
    JSON.parse(wasm.contract_types()),
  applicabilityMatrix: (): ApplicabilityEntry[] => JSON.parse(wasm.applicability_matrix()),
  attributeMeta: (): AttributeMeta[] => JSON.parse(wasm.attribute_meta()),
  paramSpecs: (contractType: string): ParamSpec[] => JSON.parse(wasm.contract_param_specs(contractType)),
  buildTerms: (contractType: string, values: Record<string, string>): string =>
    wasm.build_terms_json(contractType, JSON.stringify(values)),
  validate: (termsJson: string): string => wasm.validate(termsJson),
  evaluateRaw: (termsJson: string, scenarioJson: string | null): string =>
    scenarioJson === null ? wasm.evaluate(termsJson) : wasm.evaluate_with_risk(termsJson, scenarioJson),
};

export interface ApplicabilityEntry {
  acronym: string;
  required: string[];
  baseRequired: string[];
  applicable: string[];
}

export interface AttributeMeta {
  acronym: string;
  identifier: string;
  name: string;
  description: string;
  dataType: string | null;
}

export interface OptionChoice {
  value: string;
  label: string;
}

export interface ParamSpec {
  key: string;
  label: string;
  kind: 'number' | 'date' | 'select' | 'text';
  value: string;
  step?: string | null;
  options?: OptionChoice[] | null;
}

// ---- small helpers shared by the product adapters ----

/** `YYYY-MM-DD` → ACTUS timestamp. */
export const ts = (d: Date): string => `${d.toISOString().slice(0, 10)}T00:00:00`;

/** ACTUS timestamp → UTC date. */
export const parseTs = (s: string): Date => new Date(`${s.slice(0, 19)}Z`);

export const num = (s: string | undefined | null): number => (s == null || s === '' ? 0 : Number(s));
