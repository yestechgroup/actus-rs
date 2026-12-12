// Number and date formatting, as in the prototype.
export const MON = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

/** Whole dollars: `$1,234`. */
export const f0 = (v: number): string => `${v < 0 ? '−' : ''}$${Math.round(Math.abs(v)).toLocaleString('en-US')}`;
/** Dollars and cents: `$1,234.56`. */
export const f2 = (v: number): string =>
  `${v < 0 ? '−' : ''}$${Math.abs(v).toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;
/** Signed dollars and cents: `+$1.00` / `−$1.00`. */
export const sf2 = (v: number): string => (v < 0 ? '−' : '+') + f2(Math.abs(v));
/** Signed whole dollars. */
export const sf0 = (v: number): string => (v < 0 ? '−' : '+') + f0(Math.abs(v));
/** A rate fraction as a percentage: `0.05` → `5%`. */
export const pc = (v: number): string => `${Math.round(v * 10000) / 100}%`;
/** A percentage number as a percentage: `5` → `5%`. */
export const pcs = (v: number): string => pc(v / 100);
export const yrs = (v: number): string => `${v}${v === 1 ? ' year' : ' years'}`;
export const eur = (v: number): string => `€${Math.round(v).toLocaleString('en-US')}`;

export const fd = (d: Date): string => `${d.getUTCDate()} ${MON[d.getUTCMonth()]} ${d.getUTCFullYear()}`;
export const fds = (d: Date): string => `${d.getUTCDate()} ${MON[d.getUTCMonth()]}`;
export const ord = (n: number): string => {
  const s = ['th', 'st', 'nd', 'rd'];
  const v = n % 100;
  return n + (s[(v - 20) % 10] || s[v] || s[0]);
};
export const cap = (s: string): string => s.charAt(0).toUpperCase() + s.slice(1);

/** All products start on this date. */
export const D0 = Date.UTC(2027, 0, 1);
export const START_YEAR = 2027;

export const addM = (m: number): Date => {
  const d = new Date(D0);
  d.setUTCMonth(d.getUTCMonth() + m);
  return d;
};
export const addD = (d: Date, n: number): Date => {
  const x = new Date(d.getTime());
  x.setUTCDate(x.getUTCDate() + n);
  return x;
};

/** Years since the start date, by calendar: whole months are exact, so a
 * payment on an anniversary lands on a whole year. */
export const yearsSince = (d: Date): number => {
  const months = (d.getUTCFullYear() - START_YEAR) * 12 + d.getUTCMonth();
  const dim = new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 0)).getUTCDate();
  return (months + (d.getUTCDate() - 1) / dim) / 12;
};

/** 30E/360 year fraction (the day count every Explorer product uses). */
export const yf30E360 = (a: Date, b: Date): number => {
  const d1 = Math.min(a.getUTCDate(), 30);
  const d2 = Math.min(b.getUTCDate(), 30);
  return (
    (360 * (b.getUTCFullYear() - a.getUTCFullYear()) + 30 * (b.getUTCMonth() - a.getUTCMonth()) + (d2 - d1)) / 360
  );
};
