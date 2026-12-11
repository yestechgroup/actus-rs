// Application state: the current view, product, terms and playback, kept
// in the URL hash so every screen (terms included) is a shareable link.
import { PRODUCTS, productById, type LoanTerms, type LoanType, type Product } from './catalog';
import { simulate, nearest, type LoanSim } from './loans';
import { FAM, type Family, type FamTerms, type Narr } from './families';

export type View = 'discover' | 'intro' | 'explore' | 'fam' | 'advanced' | 'notfound';
export type Dir = 'A' | 'B' | 'C';

type Terms = Record<string, number | string | boolean>;

export const app = $state({
  view: 'discover' as View,
  pid: 'mortgage',
  terms: { ...PRODUCTS[0].terms } as Terms,
  type: 'ANN' as string,
  idx: 0,
  playing: false,
  speed: 1,
  techOpen: false,
  dir: 'A' as Dir,
  narr: true,
  selType: null as string | null,
  advancedType: 'PAM',
  scrollMap: 0,
});

export const product = (): Product => productById(app.pid) ?? PRODUCTS[0];

// ---- engine results, memoised by terms ----

const cache = new Map<string, unknown>();
function memo<T>(key: string, make: () => T): T {
  if (!cache.has(key)) {
    if (cache.size > 60) cache.clear();
    cache.set(key, make());
  }
  return cache.get(key) as T;
}

export function loanSim(t: Terms, type: string): LoanSim {
  return memo(JSON.stringify(['loan', t, type]), () => simulate(t as unknown as LoanTerms, type as LoanType));
}

export function narrator(p: Product, narr: boolean): Narr {
  return {
    narr,
    W: narr ? p.who! : 'You',
    w: narr ? p.who! : 'you',
    vb: (a, b) => (narr ? a : b),
    Poss: narr ? p.poss! : 'Your',
  };
}

export function famFor(p: Product, t: Terms, narr: boolean): Family {
  return memo(JSON.stringify(['fam', p.id, t, narr]), () => {
    const g = FAM[p.fam!](t as FamTerms, narrator(p, narr));
    g.ev.sort((a, b) => a.t - b.t);
    return g;
  });
}

/** The events of whatever the current screen steps through. */
export function currentEvents(): { t: number }[] {
  const p = product();
  if (p.fam) return famFor(p, app.terms, app.narr).ev;
  return loanSim(app.terms, app.type).ev;
}

export function isChanged(): boolean {
  const p = product();
  return app.type !== p.type || JSON.stringify(app.terms) !== JSON.stringify(p.terms);
}

// ---- playback ----

let timer: ReturnType<typeof setInterval> | null = null;
let acc = 0;

export function stop(): void {
  if (timer) clearInterval(timer);
  timer = null;
  app.playing = false;
}

export function step(d: number): void {
  stop();
  const L = currentEvents().length;
  app.idx = Math.max(0, Math.min(L - 1, app.idx + d));
}

export function go(i: number): void {
  stop();
  app.idx = i;
}

export function togglePlay(): void {
  if (app.playing) {
    stop();
    return;
  }
  const L = currentEvents().length;
  if (app.idx >= L - 1) app.idx = 0;
  acc = 0;
  app.playing = true;
  timer = setInterval(() => {
    const ev = currentEvents();
    // About one event a tick at 1×, faster on long schedules.
    const ppy = product().fam ? ev.length / Math.max(4, Math.min(20, ev.length / 10)) : loanSim(app.terms, app.type).ppy;
    acc += ppy * app.speed * 0.06;
    const st = Math.floor(acc);
    if (!st) return;
    acc -= st;
    const ni = Math.min(ev.length - 1, app.idx + st);
    app.idx = ni;
    if (ni >= ev.length - 1) stop();
  }, 60);
}

/** Changes terms (and loan type), keeping the playhead near the same date. */
export function change(terms: Terms, type: string = app.type): void {
  const ev = currentEvents();
  const cur = ev[Math.min(app.idx, ev.length - 1)];
  const p = product();
  const next = p.fam ? famFor(p, terms, app.narr).ev : loanSim(terms, type).ev;
  app.terms = terms;
  app.type = type;
  app.idx = nearest(next, cur ? cur.t : 0);
}

export function setTerm(k: string, v: number | string | boolean): void {
  change({ ...app.terms, [k]: v });
}

export function reset(): void {
  const p = product();
  change({ ...p.terms! }, p.type);
}

export function open(id: string): void {
  const p = productById(id);
  if (!p?.live) return;
  stop();
  app.pid = id;
  app.terms = { ...p.terms! };
  app.type = p.type;
  app.techOpen = false;
  if (p.fam) {
    app.idx = 0;
    app.view = 'fam';
  } else {
    app.idx = Math.min(3, loanSim(app.terms, app.type).ev.length - 1);
    app.view = 'intro';
  }
  scrollTop();
}

export function goHome(): void {
  stop();
  app.view = 'discover';
  scrollTop();
}

export function goMap(code?: string): void {
  stop();
  if (code !== undefined) app.selType = code;
  app.view = 'discover';
  app.scrollMap += 1;
}

export function scrollTop(): void {
  if (typeof window !== 'undefined') window.scrollTo(0, 0);
}

// ---- URL hash routing and permalinks ----

/** The hash for the current state. */
export function toHash(): string {
  const p = product();
  const q = new URLSearchParams();
  const encodeTerms = () => {
    for (const [k, v] of Object.entries(app.terms)) {
      if (p.terms && p.terms[k] === v) continue;
      q.set(k, typeof v === 'boolean' ? (v ? '1' : '0') : String(v));
    }
    if (app.type !== p.type) q.set('type', app.type);
    if (!app.narr) q.set('as', 'you');
  };
  let path = '/';
  switch (app.view) {
    case 'discover':
      path = app.selType ? `/map/${app.selType}` : '/';
      break;
    case 'intro':
      path = `/p/${p.id}`;
      encodeTerms();
      break;
    case 'explore':
      path = `/p/${p.id}/lifecycle`;
      encodeTerms();
      if (app.dir !== 'A') q.set('view', { B: 'chart', C: 'story' }[app.dir]);
      break;
    case 'fam':
      path = `/p/${p.id}`;
      encodeTerms();
      break;
    case 'advanced':
      path = `/advanced/${app.advancedType}`;
      break;
    case 'notfound':
      path = '/not-found';
      break;
  }
  const qs = q.toString();
  return `#${path}${qs ? `?${qs}` : ''}`;
}

/** Applies a hash to the state. Returns false for an unknown route. */
export function fromHash(hash: string): boolean {
  const raw = hash.replace(/^#/, '') || '/';
  const [path, qs = ''] = raw.split('?');
  const q = new URLSearchParams(qs);
  const parts = path.split('/').filter(Boolean);
  stop();
  if (parts.length === 0) {
    app.view = 'discover';
    app.selType = null;
    return true;
  }
  if (parts[0] === 'map') {
    app.view = 'discover';
    app.selType = parts[1] ?? null;
    app.scrollMap += 1;
    return true;
  }
  if (parts[0] === 'advanced') {
    app.view = 'advanced';
    if (parts[1]) app.advancedType = parts[1].toUpperCase();
    return true;
  }
  if (parts[0] === 'p' && parts[1]) {
    const p = productById(parts[1]);
    if (!p?.live) {
      app.view = 'notfound';
      return false;
    }
    const terms: Terms = { ...p.terms! };
    for (const [k, v] of q) {
      if (!(k in terms)) continue;
      const base = terms[k];
      if (typeof base === 'number') {
        const n = Number(v);
        if (Number.isFinite(n)) terms[k] = n;
      } else if (typeof base === 'boolean') terms[k] = v === '1' || v === 'true';
      else terms[k] = v;
    }
    const type = !p.fam && ['ANN', 'LAM', 'PAM'].includes(q.get('type') ?? '') ? q.get('type')! : p.type;
    app.pid = p.id;
    app.terms = terms;
    app.type = type;
    app.narr = q.get('as') !== 'you';
    app.techOpen = false;
    if (p.fam) {
      app.view = 'fam';
      app.idx = 0;
    } else if (parts[2] === 'lifecycle') {
      app.view = 'explore';
      app.dir = ({ chart: 'B', story: 'C' } as Record<string, Dir>)[q.get('view') ?? ''] ?? 'A';
      app.idx = 1;
    } else {
      app.view = 'intro';
      app.idx = 1;
    }
    return true;
  }
  app.view = 'notfound';
  return false;
}
