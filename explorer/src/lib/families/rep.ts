// Repo: REP, a cash loan secured by a bond. The cash lender buys the bond
// and sells it back at a set price; every month the bond is revalued and
// margin moves (MR) to keep the collateral at the agreed ratio. At maturity
// the cash comes back with the repo interest and the margin is returned.
import { evaluate, num, ts, type Terms } from '../engine';
import { taxPath } from '../catalog';
import { addM, f0, f2, pcs, sf0, sf2 } from '../format';
import { byDate, header, marketPath, mech, pick, START } from './kit';
import { INT, PRI, type FamEvent, type FamTerms, type Family, type Narr } from './types';

const BOND = 'UST-2035';

export function rep(t: FamTerms, c: Narr): Family {
  const cash = Number(t.cash);
  const rate = Number(t.rate);
  const months = Number(t.months);
  const haircut = Number(t.haircut);
  const vol = Number(t.vol);
  const ratio = 1 + haircut / 100;
  const mta = Math.round(cash * 0.0025);
  const terms: Terms = {
    ...header('REP', 'explorer-repo', 'RPA'),
    dayCountConvention: '30E360',
    notionalPrincipal: String(cash),
    nominalInterestRate: String(rate / 100),
    initialExchangeDate: ts(START()),
    maturityDate: ts(addM(months)),
    coverageOfCreditEnhancement: String(ratio),
    boundaryValue: String(mta),
    boundaryMonitoringAnchorDate: ts(addM(1)),
    boundaryMonitoringCycle: 'P1ML0',
    contractStructure: [{ object: { marketObjectCode: BOND }, referenceRole: 'COVI', referenceType: 'MOC' }],
  };
  const bondValue = (k: number) => cash * ratio * (1 + (vol / 100) * (marketPath(1, 0, k / 12, 2.1) - 1) / 0.06);
  const series: Record<string, number> = {};
  for (let k = 0; k < months; k++) series[ts(addM(k))] = k === 0 ? cash * ratio : bondValue(k);
  const scenario = { unitPrices: { [BOND]: series } };
  const events = evaluate(terms, scenario).events;
  const ev: FamEvent[] = [];
  let margin = 0;
  let calls = 0;
  let peak = 0;
  let interest = 0;
  let cum = 0;
  for (const g of byDate(events)) {
    const codes = g.events.map((e) => e.eventType);
    const ied = pick(g.events, 'IED');
    const mr = pick(g.events, 'MR');
    const ip = pick(g.events, 'IP');
    const md = pick(g.events, 'MD');
    const sum = g.events.reduce((a, e) => a + num(e.payoff), 0);
    cum += sum;
    const v = series[g.events[0].eventDate.slice(0, 19)];
    if (ied) {
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Cash lent', v: num(ied.payoff), tone: 'p' }], lineVal: 0, title: 'Repo starts',
        lead: `${c.W} ${c.vb('pays', 'pay')} ${f0(cash)} to Meridian Bank and ${c.vb('receives', 'receive')} government bonds worth ${f0(cash * ratio)} as collateral, a ${pcs(haircut)} haircut. Meridian agrees to buy them back in ${months} months.`,
        cause: 'The initial exchange (IED) pays the purchase price. Economically a repo is a secured loan: the bond is collateral, and the repurchase price includes the interest.',
        state: [{ label: 'Cash lent', before: '$0', after: f0(cash), fw: 600 }, { label: 'Bond value', before: '—', after: f0(cash * ratio) }],
        mech: [mech('IED', 'Initial Exchange (cash leg)', 'R(CNTRL) · (−1) · NT', `= −1 · ${f0(cash)} = ${sf2(num(ied.payoff))}`, 'Nt ← NT · Ipnr ← IPNR')], raw: g.events });
      continue;
    }
    const mrV = mr ? num(mr.payoff) : 0;
    const before = margin;
    if (mr) margin = md ? 0 : num(mr.notionalPrincipal);
    peak = Math.max(peak, Math.abs(margin));
    if (md || ip) {
      const ipV = ip ? num(ip.payoff) : 0;
      const mdV = md ? num(md.payoff) : 0;
      interest += ipV;
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: 'Cash returned', v: mdV, tone: 'p' }, { label: 'Repo interest', v: ipV, tone: 'i' }, ...(mr ? [{ label: mrV >= 0 ? 'Margin received' : 'Margin returned', v: mrV, tone: 'k' as const }] : [])], lineVal: 0, title: 'Bonds bought back', jump: 'Repurchase',
        lead: `Meridian buys the bonds back for ${f0(mdV + ipV)}: the ${f0(cash)} plus ${f0(ipV)} of repo interest.${mr ? ` The ${f0(Math.abs(mrV))} of margin ${mrV < 0 ? `${c.w} held is returned` : 'outstanding is settled'}.` : ''} Net, ${c.w} ${c.vb('earns', 'earn')} ${f0(cum)}.`,
        cause: 'At maturity the repurchase price is paid: the cash leg’s interest (IP) and principal (MD). A final margin payment (MR) returns whatever margin is held.',
        state: [{ label: 'Cash lent', before: f0(cash), after: '$0', fw: 600 }, { label: 'Margin held', before: sf0(before), after: '$0' }],
        mech: [mech('IP', 'Interest Payment', 'Isc · Nt · Ipnr · Y(IED, MD)', `= ${f0(cash)} · ${pcs(rate)} · Y = ${sf2(ipV)}`, 'Ipac ← 0'), mech('MD', 'Maturity', 'R(CNTRL) · Nt', `= ${sf2(mdV)}`, 'Nt ← 0 · contract ends'), ...(mr ? [mech('MR', 'Margin (return)', '−margin held', `= ${sf2(mrV)}`, 'Margin ← 0')] : [])], raw: g.events });
      continue;
    }
    if (mr) {
      calls += 1;
      ev.push({ t: g.t, date: g.date, codes, comps: [{ label: mrV >= 0 ? 'Margin received' : 'Margin returned', v: mrV, tone: 'k' }], lineVal: margin, title: `Margin call ${calls}`, jump: calls === 1 ? 'First margin call' : null,
        lead: `The bonds are revalued at ${f0(v ?? 0)}. With interest accruing, the collateral must now be worth ${f0((v ?? 0) + margin)}, ${ratio.toFixed(2)} times the ${f0(((v ?? 0) + margin) / ratio)} owed. ${mrV >= 0 ? `Meridian posts ${f0(mrV)} of cash margin to make up the difference.` : `That is more than needed, so ${c.w} ${c.vb('returns', 'return')} ${f0(-mrV)} of margin.`}`,
        cause: `The monthly revaluation found the collateral short of (or above) ${ratio.toFixed(2)} × the cash owed plus interest by at least ${f0(mta)}, so a margin payment (MR) restores it.`,
        state: [{ label: 'Bond value (observed)', before: '—', after: f0(v ?? 0), fw: 600 }, { label: 'Margin held', before: sf0(before), after: sf0(margin), fw: 600 }],
        mech: [mech('MR', 'Margin', 'CECV · (|Nt| + |Ipac|) − V(t) − margin held', `= ${sf2(mrV)}`, `Margin ← ${f2(margin)}`)], raw: g.events });
    }
  }
  return {
    ev, maxT: months / 12 + 0.02, role: c.narr ? `${c.Poss} side (lends the cash)` : 'your side (lend the cash)', path: taxPath('REP'), terms, scenario,
    story: `${c.W} ${c.vb('has', 'have')} ${f0(cash)} to invest safely for ${months} months. In a repo ${c.w} ${c.vb('buys', 'buy')} government bonds from Meridian Bank and ${c.vb('sells', 'sell')} them back at a price that includes ${pcs(rate)} a year.`,
    note: 'A repurchase agreement uses ACTUS type REP: a cash loan secured by a security, with margin called whenever the security’s observed value moves. The bond prices here are illustrative.',
    legend: [{ label: 'Cash', sw: PRI }, { label: 'Interest', sw: INT }],
    stats: [
      { label: 'Cash lent', raw: cash, fmt: f0 },
      { label: 'Repo interest', raw: interest, fmt: f0 },
      { label: 'Margin calls', raw: calls, fmt: (v) => String(v) },
      { label: 'Most margin held', raw: peak, fmt: f0 },
    ],
    line: { label: 'Margin held', fmt: sf0 },
    sliders: [
      { k: 'cash', label: 'Cash lent', min: 1000000, max: 100000000, step: 1000000, fmt: f0 },
      { k: 'rate', label: 'Repo rate', min: 0.5, max: 10, step: 0.05, fmt: pcs },
      { k: 'months', label: 'Term', min: 2, max: 24, step: 1, fmt: (v) => `${v} months` },
      { k: 'haircut', label: 'Haircut', min: 0, max: 10, step: 0.5, fmt: pcs },
      { k: 'vol', label: 'Bond price swings', min: 0.5, max: 8, step: 0.5, fmt: (v) => `about ${v}%` },
    ],
  };
}
