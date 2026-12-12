// Small helpers shared by the family adapters: the common contract header,
// a covered loan for credit products, an illustrative market path, and the
// grouping of same-day engine events into one explorer step.
import { parseTs, ts, type EventDto, type Terms } from '../engine';
import { addD, addM, yearsSince } from '../format';
import type { Mech } from './types';

/** Every product starts on the Explorer's start date. */
export const START = (): Date => addM(0);

/** The fields every contract shares: type, id, role, currency and the
 * deal and status dates (the status date is the day before the start, so
 * the first day's events are reported). */
export function header(contractType: string, id: string, role: string, extra: Terms = {}): Terms {
  const start = START();
  return {
    contractType,
    contractID: id,
    contractRole: role,
    currency: 'USD',
    contractDealDate: ts(start),
    statusDate: ts(addD(start, -1)),
    ...extra,
  };
}

/** A bullet loan (PAM) from the start date, as a leg or covered contract. */
export function pamLeg(id: string, opts: { notional: number; rate: number; months: number; cycle: number; role?: string; extra?: Terms }): Terms {
  return {
    ...header('PAM', id, opts.role ?? 'RPA'),
    dayCountConvention: '30E360',
    initialExchangeDate: ts(START()),
    maturityDate: ts(addM(opts.months)),
    notionalPrincipal: String(opts.notional),
    nominalInterestRate: String(opts.rate),
    cycleOfInterestPayment: `P${opts.cycle}ML0`,
    cycleAnchorDateOfInterestPayment: ts(addM(opts.cycle)),
    ...opts.extra,
  };
}

/** An illustrative market path: a trend with two cycles, starting at
 * `level` and drifting by `trend`% a year. `phase` shifts the cycles so
 * different products do not share one shape. */
export const marketPath = (level: number, trend: number, tt: number, phase = 0): number => {
  const wave = (x: number) => 1 + 0.06 * Math.sin(x * 2.4 + phase) + 0.025 * Math.sin(x * 6.7 + phase * 2);
  return (level * (1 + trend / 100) ** tt * wave(tt)) / wave(0);
};

/** Engine events grouped by date, in order. */
export function byDate(events: EventDto[]): { date: Date; t: number; events: EventDto[] }[] {
  const out: { date: Date; t: number; events: EventDto[] }[] = [];
  for (const e of events) {
    const last = out[out.length - 1];
    if (last && last.events[0].eventDate === e.eventDate) last.events.push(e);
    else {
      const date = parseTs(e.eventDate);
      out.push({ date, t: yearsSince(date), events: [e] });
    }
  }
  return out;
}

/** The first event of a type in a group. */
export const pick = (g: EventDto[], type: string): EventDto | undefined => g.find((e) => e.eventType === type);

export const mech = (code: string, name: string, pof: string, calc: string, stf: string): Mech => ({ code, name, pof, calc, stf });

/** A step for a contract term rather than an event (no payoff evaluated). */
export const termMech = (code: string, name: string): Mech => mech(code, `${name} (a term, not an event)`, '—', 'No payoff is evaluated', '—');
