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
amortization date `AD` (the maturity attribute is required and dimensions
the annuity); zero-coupon terms (`IPNR` absent); `fixingDays`; settlement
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
