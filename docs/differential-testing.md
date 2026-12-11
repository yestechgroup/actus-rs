# Differential testing

The differential gates (`crates/actus-conformance/tests/differential.rs` and
`tests/differential_features.rs`) evaluate a pinned randomized corpus of
PAM, LAM, NAM and ANN contracts twice: once with the engine, once with an
independent oracle (`actus_conformance::oracle`), and compare the two event
by event. This page records how the oracle stays independent, the error
bound behind the comparison tolerance, and what the corpus covers.

Spec readings that both sides implement are in
[`spec-interpretations.md`](spec-interpretations.md); the oracle module docs
list the entries.

## Independence

The oracle implements the state transition functions, payoff functions and
schedule utilities directly from the specification text. It shares nothing
with `crates/actus-engine`: no helper functions, no schedule, day count or
state code, no `actus_engine` imports. The only shared vocabulary is the
`actus-model` type layer (`ContractTerms`, `Cycle`, the dictionary enums and
the dictionary event sequence of `EventType::priority`), because both sides
must consume the same terms and the same dictionary data to be comparable.

## Numerical regime and error bound

The engine evaluates in variable-scale `rust_decimal` arithmetic. The oracle
uses two's-complement fixed point on `i128` with truncating division:

- money (payoffs, `NT`, `IPAC`, `PDIED`, `PRNXT`, `FEAC`): scale 1e-9 (nano
  currency units, `MONEY_DIGITS = 9`);
- interest rates (`IPNR`, observations, `RRMLT`, `RRSP`, `RRNXT`): scale
  1e-18 (`RATE_DIGITS = 18`);
- year fractions: scale 1e-18 (`YEAR_DIGITS = 18`).

Every rescale, product and quotient truncates toward zero, so each operation
loses at most one unit in the last place of its result scale.

**Absolute error.** A single event chain performs at most four truncating
money-scale operations: the year fraction, the accrual product, the state
update, and one more for the events that use a scaling multiplier, the
`PPEF = A` redemption ratio or a fee accrual (`FEB = N` accrual piece or
`FEB = A` share). The corpus bounds contracts at 46 monthly periods with a
0.2 rate cap, so the interest-on-interest compounding of state error grows
by at most the product of the per-period growth factors `1 + r x Y`:
`(1 + 0.2 x 31/360)^46 < 2.2 < 3` across the longest four-year chain. The
scaling multipliers are at most about 1.4. A contract carries at most about
200 events: monthly cycles produce up to two events per period plus resets,
fixings and boundary events (96), the `SC` series at most one per month
(46), observed prepayments, penalties, `PRD`/`TD` and `IPCB` fixings a few
more, and the `FP` series at most one per month (48). The accumulated
absolute error therefore stays below

    200 x 4 x 1e-9 x 3 x 1.4 = 3.4e-6

currency units. The gate's absolute floor is `1e-5`, above that bound and
six orders of magnitude below any formula-level error.

**Relative error.** The annuity amount function adds only rate-scale
truncations (the growth factors `G_k` and their inverses at scale 1e-18), a
relative error around `m x 1e-18` with at most 36 remaining payments. The
`AA` year fraction sums at most five per-year pieces, each truncated at the
1e-18 year scale, which adds nothing measurable; `30E360ISDA` and `28E336`
are exact day counts like `30E360`. Relative to the compared magnitude the
oracle error is at most about `1e-15` (a 1e-18 year-fraction or rate ulp
amplified by the at most four-year accrual window), and the engine's 96-bit
decimal error is below `1e-25`. A relative term of `1e-8` sits more than six
orders of magnitude above that noise while staying far below the smallest
meaningful divergence (a single miscounted day is `2.7e-3` relative).

**Comparison.** Per numeric quantity (payoffs and the compared states):

    |engine - oracle| <= 1e-5 + 1e-8 x max(|engine|, |oracle|)

Event types and times compare exactly. Nothing is tolerated away: the gates
carry no divergence list.

## Oracle scope

Covered: the fixed-income event set of PAM, LAM, NAM and ANN (`IED`, `PR`,
`PRF` for ANN without the `PRNXT` attribute, `IP`, `IPCI`, `IPCB` under
`NTL`, `RR` with the `RRPF`/`RRPC` period and `RRLF`/`RRLC` life bounds,
`RRF`, `SC`, `FP`, `PRD`, `TD`, the observed `PP` with its `PY` penalty, and
`MD`), with role signs; the section 3 schedule (stubs, `EOMC`, `BDC`, the
`NC`/`MF` calendars); the `A365`, `A360`, `AA`, `30E360`, `30E360ISDA` and
`28E336` day counts; the `NT`, `NTIED` and `NTL` interest calculation bases;
the scaling multipliers `NSC`/`ISC`; the fee accrual `Feac` (`FEB` `A` and
`N`, carried `FEAC`); progressed contracts (`IED` < `SD`); the LAM and NAM
redemption rows; the `prepaymentEffect` readings; and the ANN annuity amount
function over the `PRF` fixing series.

Not covered: observed analysis dates (`AD`) and credit events (`CE`); LAM and
NAM maturity inference and the LAM `PRNXT` default (the maturity and
redemption attributes are required); NAM without `PRNXT`; the ANN
amortization date `AMD` together with a maturity (an ANN without `MD`
matures at `AMD`, the end of its lifetime `min(MD, AMD, ...)`, as the SWAPS
testbed legs swaps04 to swaps08 do); zero-coupon terms (`IPNR` absent); `fixingDays`; settlement
currency conversion.

## Corpus

`actus_conformance::corpus` generates the cases from a single `u64` seed
(splitmix64, no external RNG). The same seed always produces the same cases,
and the gates pin each list by its hash.

**Base corpus.** 2048 cases, 512 per type, `corpus::generate`:

- fixed and floating rates (`RR` market observations with multiplier and
  spread, plus `RRNXT` fixed resets);
- with and without capitalization (`IPCED` on PAM and NAM);
- `RPA` and `RPL` contract roles;
- `EOM` and `SD` end-of-month conventions;
- `NC` and `MF` calendars with the business day conventions `NOS`, `SCF`,
  `SCMF`, `CSF`, `CSMF`, `SCP` and `SCMP`;
- day counts `A365`, `A360` and `30E360`;
- long (`0`) and short (`1`) last stubs on all cycles;
- `PDIED` premium or discount, and a carried `IPAC`, on a subset of cases.

Cases are generated valid, with attribute shapes mirroring the vendored
testbeds. PAM capitalization cases anchor the interest schedule on a day of
month at most 28, so `IPCED` is an exact roll of the interest cycle and the
two readings of the PAM `IP` anchor coincide (SI-028). The NAM shape places
the capitalization dates on redemption dates, a shape no official fixture
exercises (SI-028). About 60 % of the ANN cases carry `PRNXT` (a constant
payment, the ann01 shape) and the rest omit it (the ann09 and ann15 shape),
so the annuity amount function is gated through the `PRF` fixings (SI-029).

**Feature slices.** `corpus::generate_feature` draws one slice of
`FEATURE_CASES` cases per `corpus::Feature`, each on its own seeded stream
(the corpus seed mixed with a per-feature salt) and pinned by its own hash,
so the base corpus and its hash stay unchanged. Every slice case starts from
the base builders and then receives its feature; the variant docs of
`Feature` describe each draw. The base builders always set the cycle
anchors; the `DefaultAnchors` slice omits them, so both sides read
`IED + cycle` (SI-037).

**Exclusions.**

- zero-coupon terms (`IPNR` absent): every builder draws a rate, and the
  oracle's interest and reset series assume one;
- `fixingDays`: the engines do not read the attribute (resets observe at the
  reset date), so there is no behaviour to compare;
- scheduled optionality (`OPANX`/`OPCL`), observed analysis dates and credit
  events (`AD`, `CE`): prepayments enter as observed events only, as the
  engines replay them (SI-012); `AD` and `CE` are pinned by the engine tests
  and the ad0 testbed instead;
- LAM/NAM maturity inference, the LAM `PRNXT` default, NAM without `PRNXT`
  and the ANN amortization date `AD`: the builders always carry the maturity
  and the redemption attributes, and the `AD` balloon stays covered by the
  official ann12 fixture (SI-026).

## Sibling oracles

`actus_conformance::sibling_oracle` extends the scheme to CSH, STK, COM,
FXOUT, SWPPV, SWAPS, CAPFL, OPTNS, FUTUR, LAX, CLM, UMP, CEG and CEC (v0.4,
#11) under the same independence rules, reading the techspec section of each type and the
SI entries it cites. Each oracle first reproduces its official testbed
(`tests/differential_siblings.rs`), then is gated against the engine on its
own pinned slice of 384 cases (`actus_conformance::sibling_corpus`).

**Error bound.** The siblings use the fixed point scales above.

- CSH performs no arithmetic beyond the role sign: exact conversions of
  the terms.
- STK and COM multiply one per-unit amount by the quantity `QT`: one
  truncating product per payoff, within `1e-9`.
- SWPPV accrues each leg as `Y x r x NT` (three truncating operations), and
  an interest payment sums at most three accrual pieces, so a payoff stays
  within `9e-9`; the rates are affine maps of one observation. No state
  compounds: a swap's notional is constant.
- SWAPS re-uses the leg oracle and its bound; single settlement adds two
  leg values (exact).
- OPTNS and FUTUR subtract a strike or futures price from one observation
  (exact at two decimals) and apply the role sign.
- FXOUT multiplies the observed rate by `NT2`: one truncating product.
- CAPFL subtracts two fixed-income oracle runs of its underlying, within
  the sum of their errors.
- LAX accrues `Y x Ipnr x Nt` as the fixed-income oracle does; the
  notional moves only by exact two-decimal amounts, and a rate is an
  `ARRATE` value or one bounded affine map of an observation, so nothing
  compounds: an `IP` sums at most a few dozen accrual pieces of three
  truncations each, within `1e-7`.
- CLM capitalizes `Y x Ipnr x Nt` into the notional at every `IPCI`, so
  the truncation error compounds: each step adds at most `3e-9` and
  scales the carried error by `1 + Y x Ipnr`, which stays below `1.5` over
  a corpus lifetime of at most 600 days and 100 steps; the error stays
  within `1e-6`.
- UMP capitalizes the same way over a longer window: at most about 230
  steps over 1530 days, with a carried-error factor below `2`, so the
  error stays within `2e-6`; observed redemptions and increases move the
  notional by exact two-decimal amounts.
- CEG and CEC read the covered streams of the fixed-income oracle, whose
  states carry its own bound; on top, coverage and a nominal fee add a
  few truncations each (an `NI` projection one accrual), so a reported
  notional or settlement stays within the fixed-income bound plus `1e-8`.

Every sibling error therefore stays far below the `1e-5` absolute floor,
and the gates keep the fixed-income bound unchanged.

**Coverage.**

- CSH: every dictionary contract role and an unset one; zero to six
  observed analysis dates around the status date — before it, on it,
  after it, at `23:59:59`, repeated — and occasionally an observed event
  of another type, which the CSH schedule ignores.
- STK: every dictionary contract role and an unset one; the quantity
  absent or up to 1000 units; a purchase (`PRD`/`PPRD`, sometimes at
  `23:59:59`) and a termination (`TD`/`PTD`) alone, paired or absent;
  the dividend schedule with month and year cycles (both stubs, `EOM`
  and `SD` on month-end anchors) or the anchor alone, the `NC` and `MF`
  calendars with every business day convention; the dividend per unit
  from `marketObjectCodeOfDividends`, the techspec `CID-DV` series, the
  fixed `DVNP`, or nothing; the analysis horizon on or off the cycle.
- SWPPV: the roles `RF`, `PF`, `RFL`, `PFL` and unset; `DS` `D`, `S` and
  unset; the six day counts, both end-of-month conventions, every
  business day convention on the `MF` calendar; the interest schedule
  anchored at `IED`, after it or absent (`IED + IPCL`), with month and
  year cycles and both stubs; floating resets with and without a cycle,
  with `RRMLT`/`RRSP`, or none; a purchase and a termination, a third of
  them on an interest date.
- SWAPS: PAM, LAM, NAM and ANN legs from the fixed-income builders on
  shared dates, fixed or floating each (the second leg on its own rate
  series), a third of the ANN legs maturing at `amortizationDate`
  without `maturityDate`; the roles `RFL`, `PFL` and unset; `DS` `D`,
  `S` and unset; a parent purchase or termination, a third of them on a
  first-leg interest date.
- COM: every role, the quantity absent or set, a purchase and a
  termination before, at or after the status date (some at
  `23:59:59`), and a unit, `marketValueObserved` and dividend terms the
  COM schedule ignores.
- OPTNS and FUTUR: every role; calls, puts and collars (`CP` with
  `OPS2`) or a futures price; the underlying by `contractStructure` or
  `marketObjectCode`; settlement periods of days (with a stub suffix),
  weeks and months, zero included; every business day convention;
  maturities at month ends and `23:59:59`; an exercise already recorded
  at the status date (`exerciseDate`/`exerciseAmount`) or ahead of it;
  a purchase and a termination before the maturity.
- FXOUT: every role, four second currencies, `DS` `D`, `S` and unset,
  settlement periods as for OPTNS, a purchase and a termination before
  the maturity, the status date at the maturity, and the fx rate
  observed at the maturity or earlier.
- CAPFL: PAM, LAM, NAM and ANN underlyings from the fixed-income
  builders (fixed or floating), a cap, a floor or both, a quarter of the
  underlyings carrying strikes of their own (SI-045).
- LAX: every role; one to four principal segments, `INC` or `DEC` (the
  last mostly `DEC`), with month, year and two-week cycles and both
  stubs, a cycle array of the anchors' length, of one cycle, of one
  cycle fewer, or none (anchors alone), segment ends on or off the cycle
  grid; `ARPRNXT` per segment or as one value; a given maturity or one
  inferred from the schedule; interest on its own array schedule, on the
  principal one, or on the principal dates (SI-006); array resets with
  `F` and `V` segments, `RRMLT`, period and life bounds; a premium at
  `IED`, a termination; the `NC` and `MF` calendars with every business
  day convention.
- CLM: every role; a maturity or an observed exercise notice with a
  notice period of zero, days, weeks or months; capitalization cycles of
  days, weeks and months with both stubs, anchored at `IED` or later, or
  none; resets with and without a cycle or an anchor, `RRMLT`, `RRSP`,
  period and life bounds, a fixed first reset (`RRNXT`); a third of the
  contracts progressed, half of those with a carried `IPAC`; observed
  analysis dates; the `NC` and `MF` calendars with every business day
  convention.
- UMP: every role; a termination (`TD`/`PTD`), sometimes past the analysis
  horizon, or the horizon alone; capitalization and reset cycles of days,
  weeks and months under `SD` and `EOM`, anchored at `IED + cycle` or
  later; resets with `RRMLT`, `RRSP`, period and life bounds and a fixed
  first reset (`RRNXT`); zero to five observed `PR`, `PI`, `IP` and `AD`
  events, a constant `PRNXT` or none; progressed contracts with a carried
  `IPAC`.
- CEG and CEC: `BUY` and `SEL`; one or two covered PAM, LAM, NAM or ANN
  contracts from the fixed-income builders (each with its own rate series
  and a market value series), or for CEG identifier references with a
  notional; `NO`, `NI` and `MV` exposures, coverage or none, a maturity or
  the covered one, every covered credit event type; up to three credit
  events on a covered or another contract, in the covered performance or
  another, some after the maturity, a non-covered default stopping its
  covered contract (SI-015); settlement periods of days, weeks and months;
  every calendar and business day convention. CEG adds a purchase and `A`
  or `N` fees on monthly to semi-annual or two-week cycles with both
  stubs, anchored at `FEANX` or `PRD + FECL`; CEC one or two collateral
  positions with value series.

**Exclusions.**

The scope limits of each oracle: STK carries no `initialExchangeDate`
and no observed termination price; SWPPV is never progressed, always
carries `IPNR2`, `IPCL` and, when floating, `RRANX`, and an anchor-alone
reset sits on a business day (a single schedule time is not shifted);
the SWAPS legs stay inside the fixed-income corpus shapes (an ANN leg
carries `amortizationDate` only without `maturityDate`). COM, OPTNS, FUTUR
and FXOUT carry no `initialExchangeDate` (an engine extension); OPTNS and
FUTUR are
European and cash-settled; an exercise recorded before the status date
always carries its amount; FXOUT terminates only before its maturity;
CAPFL carries no `PRD`/`TD` and its underlying shares its status date. LAX starts before its initial exchange,
always carries `ARPRNXT`, and has no fees, scaling, prepayments, `PRD`,
scalar interest or reset schedules, or base other than `NT`; its anchors
fall on days 1 to 28 of a month. CLM carries no fees, `PRD` or `TD`,
and always has a maturity or an observed notice. UMP carries no fees,
business day convention (the engine shifts no UMP date, SI-049),
prepayments or credit events. CEG and CEC carry no observed analysis
dates, `FEAC` or `TD`, no credit event at or before the status date, and
no fee anchor before the purchase (SI-050); `NI` covered contracts are
never shifted, and CEC covered contracts are `RPA`.
