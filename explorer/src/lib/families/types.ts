import type { EventDto, Scenario, Terms } from '../engine';

/** Cashflow component of an event: principal/payout (p), interest/fees
 * (i) or purchase/sale (k). Positive is received, negative paid. */
export interface Comp {
  label: string;
  v: number;
  tone: 'p' | 'i' | 'k';
}

export interface StateRow {
  label: string;
  before: string;
  after: string;
  fw?: number;
}

/** One ACTUS mechanic: the payoff function, the number it gave, and the
 * state transition it applied. */
export interface Mech {
  code: string;
  name: string;
  pof: string;
  calc: string;
  stf: string;
}

export interface FamEvent {
  t: number;
  date: Date;
  codes: string[];
  comps: Comp[];
  lineVal?: number;
  title: string;
  lead: string;
  cause: string;
  state: StateRow[];
  mech: Mech[];
  jump?: string | null;
  /** The engine events behind this step (empty for a term such as CDD). */
  raw: EventDto[];
}

export interface Stat {
  label: string;
  raw: number;
  fmt: (v: number) => string;
  fmtD?: (v: number) => string;
}

export interface Slider {
  k: string;
  label: string;
  min: number;
  max: number;
  step: number;
  fmt: (v: number) => string;
}

export interface Payoff {
  label: string;
  hint: string;
  lo: number;
  hi: number;
  step: number;
  /** Sampled payoff curve, evaluated by the engine. */
  xs: number[];
  ys: number[];
  f: (x: number) => number;
  at: number;
  be: number;
  xfmt: (v: number) => string;
  yfmt: (v: number) => string;
  k: string;
  sliderLabel: string;
}

export interface Family {
  ev: FamEvent[];
  maxT: number;
  role: string;
  path: string[];
  story: string;
  note: string;
  legend: { label: string; sw: string }[];
  stats: Stat[];
  line?: { label: string; fmt: (v: number) => string; ref?: number; refLabel?: string };
  sliders: Slider[];
  segs?: { k: string; label: string; opts: [string, string][] }[];
  payoff?: Payoff;
  /** What was sent to the engine, for the JSON view. */
  terms: Terms;
  scenario?: Scenario;
}

/** Narration context: character or second person. */
export interface Narr {
  narr: boolean;
  W: string;
  w: string;
  vb: (third: string, second: string) => string;
  Poss: string;
}

export type FamTerms = Record<string, number | string | boolean>;

export const V = (n: string): string => `var(--color-${n})`;
export const TXT = 'var(--color-text)';
export const INT = V('neutral-500');
export const PRI = V('accent-600');
export const SW: Record<Comp['tone'], string> = { p: PRI, i: INT, k: TXT };

export const ENGINE_LABEL = 'actus-wasm (actus-rs engine)';

/** What an inspector panel shows for the selected event. */
export interface InsView {
  codesLabel: string;
  date: string;
  title: string;
  lead: string;
  noCash: boolean;
  hasCash: boolean;
  cashTitle: string;
  cashRows: { label: string; value: string; sw: string }[];
  totalLabel: string;
  total: string;
  state: StateRow[];
  cause: string;
  mech: Mech[];
  meta: { k: string; v: string }[];
  /** Split bar of the cashflow (loans only). */
  iPct?: number;
  pPct?: number;
  oPct?: number;
  /** Before/after balance bars (loans only). */
  showBal?: boolean;
  bPct?: number;
  aPct?: number;
  dPct?: number;
  balNote?: string;
}
