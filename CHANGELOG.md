# Changelog

All notable changes to this project are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html) (0.x:
minor versions may break the API).

## [Unreleased]

Milestone v0.8, ACTUS Explorer (#14), first part.

### Added

- `explorer/`: the new ACTUS Explorer, a static Svelte single-page app over
  `actus-wasm`. It ports the v3 design prototype: a product gallery and the
  ACTUS taxonomy map; loans (mortgage, bullet, equal principal) with a
  timeline, chart and story view, terms you can change, fixed or variable
  rates and a rate-shock comparison; and engine-backed savings (UMP), shares
  (STK), interest rate swap (SWAPS), currency forward (FXOUT), share option
  (OPTNS) and loan guarantee (CEG) products. Each event shows its cashflow,
  state before and after, and the payoff and state transition functions
  with the engine's numbers. Every screen, terms included, is a shareable
  URL. Unit tests run the adapters against the engine in three timezones;
  Playwright covers every screen.
- Every contract type the engine implements is now explorable (31, up
  from 9): 22 new engine-backed products, from a negative amortisation loan
  (NAM), step-rate mortgage (ANX), graduated-payment loan (NAX), step-up
  business loan (LAX) and call money (CLM), through cash (CSH), a perpetual
  bond (PBN), gold (COM), callable bonds (BNDCP) and bonds with warrants
  (BNDWR), to a plain vanilla swap (SWPPV), index future (FUTUR), interest
  rate cap and floor (CAPFL), barrier note (BCS), total return swap
  (TRSWP), credit default swap (CDSWP), credit-linked note (CLNTE),
  collateral (CEC), variation margin (MAR), repo (REP), and the
  non-standard SAFE and convertible note (ECN). Each is narrated event by
  event with the engine's numbers, and a test checks that every engine
  type has a live product that evaluates across its whole range of terms.
- The Advanced page keeps the previous Explorer's features: every engine
  type's parameter form with validation, a risk-factor scenario editor,
  timeline, calendar, cashflow and table views, the engine JSON, and the
  applicability matrix.
- CI builds, tests and end-to-end tests the Explorer; Cloudflare Workers
  Builds deploys it from `main` to Workers static assets.
- `actus-wasm`: evaluated events also carry `feeAccrued`,
  `nextPrincipalRedemptionPayment`, `interestCalculationBaseAmount`,
  `notionalScalingMultiplier` and `interestScalingMultiplier`.
- `actus-model`: `AttributeInfo` carries the attribute's JSON `identifier`.
- The Explorer offers every engine type: the Advanced page describes BNDCP,
  PBN, ANX, NAX, BNDWR, CLNTE, REP and TRSWP, and SAFE and ECN in their own
  Non-standard group (labelled as not ACTUS, with `CNV`, `LIQ` and `DIS` in
  the scenario editor and delivered shares next to the payoff); the
  taxonomy map adds ANX, NAX, REP (was `REPO`) and the non-standard family.
- BNDCP, bond with a call or put option, as a preview engine (tier C,
  SI-051). The dictionary v1.4 taxonomy lists `convertibleNote` (`BNDCP`)
  without a status, terms, matrix, techspec section or testbed; the
  generator now admits it as a `Preview` contract type
  (`ContractType::Bndcp`) with preview applicability tables in
  `actus_model::interpreted`. The engine wraps a PAM, LAM, LAX, NAM or ANN
  bond (`contractStructure`, role `UDL`): an exercise (`exerciseDate`, or
  an observed `XD`) inside the European, Bermudan or American window ends
  the bond with `XD` and an `STD` redemption of `OPS1 x Nt` plus accrued
  interest after `settlementPeriod`; without one the stream is the bond's.
  The WASM forms and the Explorer offer it.
- Four more preview engines from the taxonomy (tier C, step 1 of #72), all
  admitted through the generator's `PREVIEW_IDENTIFIERS` allow-list (now
  also for the `Planned` status) with tables in `actus_model::interpreted`:
  - PBN, perpetual bond (SI-052): a PAM without maturity whose coupons run
    to the termination date or the open schedule end; no principal is
    repaid by schedule.
  - ANX and NAX, exotic annuity and exotic negative amortizer (SI-053): the
    LAX array schedules with the ANN or NAM redemption row
    (`lax::evaluate_array`). ANX re-dimensions its level payment per
    segment and after rate resets unless `ARPRNXT` fixes it; NAX pays fixed
    amounts net of interest. Both require `maturityDate`.
  - BNDWR, bond with warrant (SI-054): a bond (`FIL`) plus cash-settled
    OPTNS warrants (`SEL`) scaled by their quantity; the bond runs on after
    exercise.
  BNDCP and BCS accept PBN, ANX and NAX bonds and legs, so a callable
  perpetual is a BNDCP over a PBN. The WASM forms, the Explorer, the
  property tests and the fuzz seeds cover all four.
- CLNTE, credit-linked note, as a preview engine (tier C, SI-055; step 2 of
  #72). A note (`UDL`, any bond type) on reference entities (`COVE`): the
  first qualifying credit event after issue cuts the note with `XD` and an
  `STD` repaying `(1 - CECV) x Nt`; the accrued coupon is forfeited.
- REP, repurchase agreement, as a preview engine (tier C, SI-056): a cash
  leg (a PAM paying the repo interest at the repurchase) against collateral
  (`COVI`), with optional two-way margining on the MAR schedule terms
  (`MR` settles `CECV x cash owed - collateral value` beyond the minimum
  transfer; the margin held returns at maturity).
- TRSWP, total return swap, as a preview engine (tier C, SI-057): a funding
  leg (`FIL`, any bond type, no principal exchange) against the growth of a
  total return index (`UDL`) on the funding leg's interest dates, gross or
  netted (`deliverySettlement = S`).
- Non-standard vocabulary (C1 of #72, SI-058): crate-local extension files
  for instruments, terms and events ACTUS does not define
  (`extensions/contract-types.json`, `extensions/terms.json`,
  `extensions/non-standard-event-types.json`). The generator appends them
  after the dictionary and lists them in `ContractType::NON_STANDARD`,
  `attribute::NON_STANDARD` (outside `attribute::ALL`) and
  `EventType::NON_STANDARD`, each with `is_standard()`; their types are
  named `(Non-standard)` and grouped apart in the Explorer.
- Non-cash event legs (C3 of #72, SI-058): `ContractEvent::delivery`
  (`Delivery { asset, quantity }`, role-signed), on the WASM event DTO as
  `deliveredAsset` / `deliveredQuantity` and shown by the Explorer. OPTNS
  and FUTUR now settle `deliverySettlement = D` physically: `STD` delivers
  the underlying against the strike or futures price, where it used to
  report an invalid transition.
- SAFE, simple agreement for future equity, and ECN, equity-convertible
  note, as non-standard engines (tier C, SI-059 and SI-060; step 3 of
  #72), with the terms `valuationCap`, `discountRate`, `capitalization`
  and `postMoney`. The SAFE investment, and the ECN loan with its accrued
  interest, convert at the first observed `CNV` (a priced round) into
  shares at the lower of the cap price and the discounted round price, pay
  the better of cash and conversion at a `LIQ`, or are returned at a
  `DIS`. The WASM forms, the Explorer, the property tests and the fuzz
  seeds cover both.

### Changed

- `ContractEvent` has a new public field, `delivery` (C3 of #72): code that
  builds events with struct literals must set it (`None` for cash-only
  events). `ContractTerms::presence` lists 119 attributes (the four
  non-standard terms added).

- One composition module for the composed types (C2 of #72):
  `composition.rs` builds the child registries (`registry` over
  `FIXED_INCOME_CHILDREN` or `LEG_TYPES`), finds children by
  reference role (`leg`, `embedded`), evaluates them (`evaluate_child`),
  orients swap legs (`swap_leg_role`) and cuts a bond at an exercise or
  credit event (`cut_events`). SWAPS, SWPPV, CAPFL, CEC, CEG, BCS, BNDCP
  and BNDWR use it in place of five private registries and their own leg
  lookups; behaviour is unchanged (testbeds and oracles green).
  `credit_event_trigger` takes an optional lower bound.

### Fixed

- Interest is correctly rounded (#79): every accrual `Y(s, t) × rate ×
  amount` (interest, fees, penalties, accrued interest at `IED` and at a
  progressed status date, credit enhancement exposure) multiplies first
  and divides by the day count basis last, so the only rounding is the
  final one to `Decimal`'s 28 significant digits. Before, the year fraction
  was rounded first and the notional scaled its error: a 500 000 × 8 %
  A365 quarter paid `9863.013698630136986301369850` instead of
  `…369863`. `AA` periods spanning a leap year and a common year are now
  one ratio over 365 × 366 instead of a sum of two rounded quotients.
  Values move only in their last digits (at most 5e-24 relative in the
  snapshot; no event, date or state change), and a payoff's decimal string
  can carry fewer trailing zeros (`25.00` where it was `25.0000`). An
  accrual whose exact product would overflow `Decimal` still rounds the
  fraction first.

### Removed

- `actus-web` (the `microsoft-webui` and axum Explorer), replaced by
  `explorer/` (#24). The workspace no longer depends on `microsoft-webui`,
  axum or tokio.

## [0.4.0] - 2026-12-11

Milestone v0.4, Verification depth (#11). Every type with an official
testbed now has a second, independent opinion: the fixed-income oracle or
a sibling oracle, each gated against the engine on a pinned corpus slice.
The oracles found the engine divergences fixed below (SI-040 to SI-050).

### Added

- Verification tiers (#19). `verification.toml` records each contract
  type's evidence (A: testbed and oracle, B: testbed, C: preview), checked
  by `actus-conformance/tests/verification.rs`; the README status table is
  generated by `cargo run -p actus-conformance --bin report -- --tiers`.
- Property tests per contract type (`actus-testgen/tests/type_properties.rs`):
  idempotent re-evaluation and monotone event dates over every type, loan
  notional conservation (the principal events sum to the notional), and
  the parities cap minus floor equals the swap leg (CAPFL) and call minus
  put equals the forward (OPTNS against FUTUR).
- Mutation testing with `cargo-mutants` (`.cargo/mutants.toml`) on the day
  counts, schedules, state and the PAM/LAM/NAM/ANN engines, run weekly and
  on demand (`.github/workflows/mutants.yml`). Every surviving mutant is
  killed by a test (`actus-engine/tests/loan_boundaries.rs` and unit tests
  in `daycount.rs` and `schedule.rs`) or excluded as equivalent with its
  reason.
- Sibling oracles (#11). `actus-conformance::sibling_oracle` reimplements
  CSH, STK, SWPPV and SWAPS from the techspec on `i128` fixed point without
  engine code (SWAPS legs run through the fixed-income oracle). Each
  reproduces its official testbed. `sibling_corpus::generate` draws one pinned
  384-case slice per type, gated against the engine under the oracle's
  derived bound (`tests/differential_siblings.rs`).
- Sibling oracles for COM, FXOUT, CAPFL, OPTNS and FUTUR (#11), each
  reproducing its official testbed and gated against the engine on its own
  pinned 384-case slice. CAPFL evaluates its underlying with the
  fixed-income oracle.
- A LAX sibling oracle (#11): array principal schedules with `INC`/`DEC`
  segments, maturity inference, array interest and rate schedules,
  reproducing all 18 LAX testbed cases and gated on its own pinned
  384-case slice.
- A CLM sibling oracle (#11): capitalization, resets, the maturity or the
  observed call with its notice period, reproducing all 15 CLM testbed
  cases and gated on its own pinned 384-case slice.
- A UMP sibling oracle (#11): observed redemptions, increases and interest
  payments, capitalization and resets to the termination or the horizon,
  reproducing all 9 UMP testbed cases and gated on its own pinned 384-case
  slice.
- CEG and CEC sibling oracles (#11): covered contracts evaluated by the
  fixed-income oracle with every exposure basis, coverage, purchase, fees,
  collateral and credit events, reproducing 13 of 14 CEG cases (guarantee14
  is a documented testbed defect) and all 15 CEC cases, each gated on its
  own pinned 384-case slice. Every testbed type now has an oracle.
- The fixed-income oracle matures an ANN without `maturityDate` at its
  `amortizationDate` (the lifetime `min(MD, AMD, ...)`), so the SWAPS
  oracle reproduces all 11 SWAPS testbed cases; a third of the SWAPS slice's
  ANN legs take that shape (slice re-pinned).
- `actus_conformance::oracle_covered_types()`: the types any oracle covers.
  CSH, STK, COM, FXOUT, SWPPV, SWAPS, CAPFL, OPTNS, FUTUR, LAX, CLM, UMP, CEG
  and CEC move to verification tier A; BCS, CDSWP and MAR enter the tier table as tier C
  (#11).
- `docs/differential-testing.md`: a "Sibling oracles" section with the
  per-type error bound, corpus coverage and exclusions.
- `docs/spec-interpretations.md`: SI-040 to SI-045 (CSH analysis dates
  before the status date, the SWPPV and SWAPS purchase window, SWAPS single
  settlement merging, SWPPV interest elements at the initial exchange,
  OPTNS and FUTUR terminations, CAPFL strikes); SI-046 and SI-047 (LAX
  cycle arrays of another length, the end of an array schedule); SI-048
  (CLM `IED`, `IPCI` stub, fixed first reset); SI-049 (UMP fixed first
  reset and end of month convention); SI-050 (CEG nominal fee accrual).

### Fixed

- Found by the sibling oracles (#11):
  - CSH reported `AD` events before its status date (SI-040).
  - STK observed a dividend on the shifted date under a calculate-shift
    convention (`CSF`, `CSMF`, `CSP`, `CSMP`); it now observes the unshifted
    date (techspec section 3.4).
  - SWPPV emitted interest and reset events on the unshifted date under a
    calculate-shift convention, and emitted an interest event for a schedule
    element at `IED` that the business day shift moved (SI-043).
  - SWPPV and SWAPS reported events at the purchase date that precede `PRD`
    in the sequence (SI-041).
  - SWAPS under `deliverySettlement = S` merged congruent `RR`, `RRF`,
    `IPCI` and `PRF` leg events; it now nets `IED`, `IP`, `PR` and `MD`
    only (SI-042).
  - OPTNS and FUTUR ignored `terminationDate`; `TD` now pays `sgn x PTD`
    and ends the stream (SI-044).
  - An OPTNS collar (`CP`) struck its put leg at `optionStrike1`; it now
    uses `optionStrike2`.
  - A zero settlement period in months or years (`P0M`, `P0Y`) added one
    period in OPTNS, FUTUR, FXOUT, CEG and CEC.
  - CAPFL completed a one-sided cap or floor with the underlying's own
    strike; the capped run now takes the CAPFL strikes only (SI-045).
  - LAX reused the last cycle for anchors beyond a shorter cycle array; it
    now applies the first cycle to every segment, as the techspec states
    (SI-046).
  - LAX kept array schedule elements past the maturity and left the last
    element unshifted: an element at an inferred maturity became a `PR`
    on the shifted date, and a last anchor before the maturity was not
    shifted (SI-047).
  - CLM shifted `IED` under a business day convention, ignored a long last
    stub of the `IPCI` cycle, and fixed every reset after `t0` at `RRNXT`
    instead of the first one (SI-048).
  - UMP rolled its `IPCI` and `RR` series under `SD` whatever the end of
    month convention, and ignored `RRNXT` instead of fixing the first reset
    after `t0` (SI-049).
  - CEG charged a nominal fee on the notional re-aggregated at the fee date
    instead of the notional of its period, and accrued the first fee from
    a shifted anchor; CDSWP premiums follow (SI-050).

## [0.3.0] - 2026-12-11

Milestone v0.3, Spec completeness (#10). The first tagged release: everything
since the crates were imported from `onboarding-os`. Highlights:

- Engines for all 21 ACTUS dictionary v1.4 contract types. BCS, CDSWP and
  MAR are preview readings (no techspec section or testbed; SI-030 to
  SI-033).
- 276/277 official testbed cases pass; the one failure (CEG guarantee14) is
  a documented testbed defect.
- The loan family covers observed events, prepayment and penalties,
  scaling, fees, rate reset caps and floors, contract performance,
  progressed contracts and the techspec's default cycle anchors, each
  differentially tested against the independent oracle in its own pinned
  corpus slice.
- Every spec reading is recorded in `docs/spec-interpretations.md`
  (SI-001 to SI-038); module docs are short and link to it.

### Added

- Engines for 18 of the 21 ACTUS dictionary v1.4 contract types: PAM, LAM,
  LAX, NAM, ANN, CLM, UMP, CSH, STK, COM, FXOUT, SWPPV, SWAPS, CAPFL, OPTNS,
  FUTUR, CEG and CEC. BCS, CDSWP and MAR followed as preview engines (see
  the end of this list).
- `actus-wasm`: wasm-bindgen bindings for validation, evaluation and
  applicability metadata, tested natively and in a real wasm runtime.
- `actus-web`: the ACTUS Explorer web visualizer (issue #1), with client unit
  tests run in three timezones.
- LAX is gated against the LAM testbed and the LAM oracle.
- `EngineRegistry::with_all_engines()`; `actus_engine::evaluate()` uses it.
- A byte-for-byte behaviour snapshot
  (`cargo run -p actus-conformance --example snapshot`) for proving that
  refactors change nothing.
- A guard against duplicated engine code
  (`crates/actus-engine/tests/no_duplicated_code.rs`).
- CI: a 95 % line coverage floor (`scripts/coverage.sh`), a codegen drift
  check, `cargo-deny` (licences, advisories, bans, sources) and a job that
  builds and tests on the declared MSRV.
- `rust-version = "1.88"` in the workspace manifest.
- Fuzzing.
  - `fuzz/`: cargo-fuzz targets `json_raw` and `terms_structured`, with a
    nightly CI job.
  - `crates/actus-testgen`: a structure-aware generator of extreme but
    well-formed terms for all 21 engine types, with seed contracts in
    `seeds/*.json`.
  - A stable "never panic, bounded time" property test
    (`tests/never_panics.rs`).
  - A contract-role-sign property test (`tests/properties.rs`).
- `EngineError::Arithmetic` for decimal overflow and division by zero.
- `docs/spec-interpretations.md` (SI-001 to SI-015).
- The v1.0 roadmap (`ROADMAP.md`), plus `CONTRIBUTING.md` and `SECURITY.md`.
- The 11 remaining official testbeds of the pinned `actus-tests` commit
  (STK, COM, FXOUT, SWPPV, CAPFL, OPTNS, FUTUR, CEG, UMP, LAX and the ANN
  case `ad0`; 123 cases), with every file's SHA-256 and git blob recorded
  and checked in CI (`scripts/check-vendored-testbeds.sh`). The conformance
  loader, the `report` binary and the behaviour snapshot cover all 19
  testbeds, and each new testbed has a gate that pins its exact passing
  cases.
- `EventType` gains the testbed-attested extensions `PI`, `IPFX` and `IPFL`,
  generated from `crates/actus-model/extensions/event-types.json`, with
  `EventType::DICTIONARY`, `EventType::EXTENSIONS` and `is_dictionary()`
  (SI-005).
- `RiskFactorProvider::analysis_horizon()` (default `None`), with
  `StateProvider::with_analysis_horizon` and
  `ObservedRiskFactors::with_analysis_horizon`. The conformance harness sets
  it from each case's `to`. Open schedules roll up to it, or ten years past
  the status date without one.
- `ContractTerms::market_object_code_of_dividends`
  (`marketObjectCodeOfDividends`), and the aliases
  `cycleAnchorDateOfDividendPayment` and `cycleOfDividendPayment` (vendor
  README known quirk 9).
- `actus_engine::sort_events_of` and `event::sequence_rank_for`: the
  per-contract-type event order `EngineRegistry` uses. OPTNS and FUTUR keep
  the dictionary rank of `XD`.
- `ContractTerms::nominal_interest_rate2` (`nominalInterestRate2`, `IPNR2`).
- Observed events in the loan family (SI-012). PAM, LAM, NAM, ANN and LAX
  replay observed analysis dates (`AD`) and principal prepayments (`PP`,
  unless `prepaymentEffect = N`) through the shared event loop. CLM
  replays `AD`, and UMP replays `AD`, `PP` and principal increases (`PI`).
  The conformance loader supplies ad0's missing analysis date, so ad0 passes
  (#50, #2, #51).
- Prepayment penalties (SI-013). PAM, LAM, NAM, ANN and LAX emit a `PY`
  penalty payment with each replayed prepayment when `penaltyType` is `A`
  (fixed `penaltyRate`), `R` (relative to the outstanding notional) or `I`
  (rate differential against the rate reset market object) (#3).
- `prepaymentEffect = A` (SI-014). After an observed prepayment, LAM, NAM
  and LAX scale the remaining redemptions by the notional ratio, and ANN
  recalculates its annuity, so the maturity holds. `M` keeps the
  redemption amount and shortens the amortisation, as before (#64).
- Contract performance in the loan family (SI-015). PAM, LAM, NAM, ANN,
  LAX and UMP react to observed credit events that name their
  `contractID`.
  - Each change of performance (`PF`, `DL`, `DQ`, `DF`) is a `CE` event:
    the payoff is zero and the accrual folds into `IPAC`.
  - `gracePeriod` escalates a delayed contract to `DQ`, and
    `delinquencyPeriod` escalates a delayed or delinquent one to `DF`. Both
    run from the non-performing date.
  - `DL` and `DQ` leave the payoffs unchanged.
  - `DF` stops the schedule at the `CE`, whose state holds the exposure at
    default.
  - A contract whose terms are already `DF` reports no events (#4).
- `ContractPerformance` implements `Default` (`PF`).
- Differential feature slices (#10). The oracle models `SC` scaling,
  observed `PP` with `PY` penalties, `PRD`/`TD`, progressed contracts
  (`IED` < `SD`), the `AA`, `30E360ISDA` and `28E336` day counts and the
  `NTIED`/`NTL` interest calculation bases. `corpus::generate_feature`
  draws one 384-case slice per feature (PAM, LAM, NAM and ANN; LAM, NAM and
  ANN for the base), each gated against the engine under its own pinned
  hash (`tests/differential_features.rs`), also comparing `NSC`, `ISC` and
  `IPCB`. The 2048-case corpus and its hash are unchanged. A seventh slice
  gates fees (`FP`, `Feac`), also comparing `FEAC`.
- PAM and ANN schedule the `SC` series and start their scaling multipliers
  from `SCNT`/`SCIP`; PAM used `SCCDD`, an index level, as the multiplier.
  NAM and ANN lower the notional by the unscaled net redemption (SI-016).
- `30E360ISDA` counts a month-end start date as day 30 in every month, not
  only in February (SI-019).
- PAM, LAM, NAM, ANN and LAX charge fees (SI-021). They schedule the
  `FP` series `S(FEANX, FECL, MD)`, accrue `Feac` in every transition on
  `FEB = N` (`Y × Nt × FER`) or `FEB = A` (the elapsed share of `FER`),
  pay `sgn × FER` or the accrued fee at `FP` and reset it there. A carried
  `FEAC` starts the accrual. The shared fixed-income loop holds the
  machinery (`fixed_income::Fees`); before, the fee terms were ignored.
- `docs/spec-interpretations.md`: SI-016 to SI-021 (scaling, elements
  calculated at the maturity, progressed contracts, day counts, interest
  calculation bases, fees).
- Preview (tier C) engines for the last three dictionary types, so every
  one of the 21 has an engine. None has a techspec section or testbed;
  each is a documented reading with hand-computed unit tests:
  - BCS (SI-030): boundary monitoring events `BDM` on the underlying, a
    `BDC` at the first crossing, and the knock-in or knock-out switch
    between the `FIL` and `SEL` legs, whose events pass through a
    `PRD`/`TD`/`MD` window.
  - CDSWP (SI-031): the CEG credit-event protection (`XD`, `STD` net of the
    accrued premium) with the fee schedule as the premium the protection
    buyer pays (`FP`).
  - MAR (SI-032): initial and variation margin calls (`MR`) on the observed
    value of the covered contracts, past a minimum transfer amount, on the
    boundary monitoring schedule; `MD` returns the collateral.
- `ContractTerms` gains the dictionary boundary terms `boundaryValue`,
  `boundaryDirection`, `boundaryEffect`, `boundaryLegInitiallyActive`,
  `boundaryMonitoringAnchorDate`, `boundaryMonitoringCycle` and
  `boundaryMonitoringEndDate`, with the enums `BoundaryDirection`,
  `BoundaryEffect` and `BoundaryLeg` (breaking for struct literals).
- `actus_model::interpreted::tables`: the applicability the engines read,
  with preview tables for CDSWP and MAR, whose dictionary matrix is empty
  (SI-033). The WASM validator and the Explorer forms use it.
- BCS keeps the dictionary rank of `XD` in `sequence_rank_for`, like OPTNS
  and FUTUR.
- The Explorer, the WASM default terms and the test generator cover BCS,
  CDSWP and MAR, with hand-written seeds in
  `crates/actus-testgen/seeds/{bcs,cdswp,mar}.json`.

### Changed

- `ContractState` gains the states `contract_performance` (`PRF`) and
  `non_performing_date` (`NPD`), initialised from the terms (breaking for
  struct literals). The wasm `EventDto` carries them as
  `contractPerformance` and `nonPerformingDate` (#4).

- `ObservedEvent` gains a `payoff` field, the observed amount (breaking for
  struct literals; use `ObservedEvent::new(..).with_payoff(..)`). The
  conformance `eventsObserved` times are kept as given rather than
  normalised.
- UMP reads an observed `PI` as a principal increase, not an interest
  payment (#51).
- Licensed under MIT (root `LICENSE`).
- Shared fixed-income helpers and the fixed-income event loop moved into
  `actus-engine::fixed_income`.
- LAM and NAM share one event skeleton (`actus-engine::amortizer`), and
  LAM, LAX and NAM share the `SC` state transition
  (`fixed_income::apply_scaling_index_fixing`).
- Internal crates are declared once in `[workspace.dependencies]` with a
  version next to the path.
- tokio updated to 1.53.3 (RUSTSEC-2026-0386).
- All engine arithmetic is checked (`actus-engine/src/num.rs`), and
  `clippy::arithmetic_side_effects` is denied in `actus-engine`. Some
  `pub fn`s in `actus_engine::common` (`initial_base_amount`,
  `apply_principal_redemption`) now return `Result`.
- One contract role sign function, `common::contract_role_sign`, for every
  engine (SI-003, #38).
- `ContractReference::object` is an `Option<ReferenceObject>`: an embedded
  contract, a contract identifier (`CID`) or a market object code (`MOC`),
  chosen by `referenceType`. Use `embedded_contract()`,
  `contract_identifier()` and `market_object_code()`.
- `ContractTerms::array_fixed_variable` is an `Option<Vec<ArrayFixVar>>`,
  as the dictionary's `Enum[]` type requires (#44). RUSTSEC-2026-0543 (chrono
  unmaintained) is ignored with a reason in `deny.toml`; see #32.
- Every remaining `unwrap`, `expect` and `panic!` outside tests in
  `actus-engine`, `actus-model` and `actus-wasm` carries an
  `// INVARIANT:` comment, and `tests/invariant_comments.rs` keeps it that
  way. `actus_web::serve` returns an error instead of panicking when the
  built assets are missing.
- Module docs are short (purpose, techspec section, invariants, links) and
  carry no change history (#21). The spec readings they held moved to
  `docs/spec-interpretations.md`: new entries SI-022 to SI-029 (schedules,
  business day shifts, same-timestamp order, reporting windows, maturity
  inference, the amortizer `PR` rows, the `IP` series next to `IPCI`, the
  ANN annuity) and SI-034 to SI-036 (CLM, CEC, SWAPS), and additions to
  SI-003, SI-006 to SI-011 and SI-017. The oracle's error bound, its scope
  and the corpus coverage moved to `docs/differential-testing.md`, and the
  WASM JSON shapes to the functions they describe. The NAM and SWPPV module
  docs no longer describe superseded behaviour (an uncapped NAM redemption,
  a synthetic two-PAM SWPPV degenerate mode).
- `actus_engine::evaluate`, `EngineRegistry`, the `actus-wasm` JSON entry
  points (`evaluate_json`, `evaluate_json_with_risk`, `validate_json`,
  `applicability_json`, `evaluate_terms`) and `ContractTerms` parsing carry
  runnable doctests on a minimal PAM.
- `crates/actus-engine/tests/module_doc_length.rs` fails when a module doc
  under any crate's `src/` (outside `generated/`) exceeds 40 lines.

### Fixed

- Three engine defects found by the first differential run (#10):
  intermediate `IPCI` transitions under `SC*` conventions calculated on the
  unshifted date, which also broke the `IP`/`IPCI` deduplication; a shifted
  `IPCI` double-counted the accrued interest; and PAM, LAM and NAM reported
  schedule elements shifted before `IED`, which ANN already hid (SI-023,
  SI-025).

- ACTUS Explorer default terms validate and evaluate for all 18 engine
  types (#42). LAX, UMP, STK, COM, FXOUT, SWPPV, CAPFL, OPTNS, FUTUR and
  CEG get authored forms; CAPFL, OPTNS, FUTUR and CEG build their
  `contractStructure` (underlying or covered contract) from the form, and
  LAX uses the dictionary's `array*` schedule attributes.
- Terms the official testbeds use and the model rejected: the calendar
  spelling `NOCALENDAR`, one-element array attributes written as bare
  scalars, `arrayFixedVariable` arrays (#44), and `contractStructure`
  references to a contract identifier or a market object.
- `actus_engine::evaluate()` used an empty registry and always returned
  `UnsupportedContractType`.
- Reachable panics on untrusted input in the engine, model and wasm crates
  now return errors.
- NAM schedules the `SC` scaling index series and re-fixes the notional
  and interest scaling multipliers from `index(marketObjectCodeOfScalingIndex,
  t) / scalingIndexAtContractDealDate`, as LAM does. A missing observation is
  `RiskFactorMissing` (#6).
- A carried `accruedInterest` is role-signed in PAM, LAM and LAX (#27).
- PAM no longer reports events that precede the purchase at its date (#28).
- PAM, LAM, NAM, ANN and LAX evaluate progressed terms (a `statusDate`
  after `IED` with the original cycle anchors) instead of failing with
  `InvalidDayCountRange`: schedule slots before the status date are skipped
  (#7).
- LAM caps the `PR` payoff at the remaining notional, as LAX, NAM and ANN
  do, so a carried `nextPrincipalRedemptionPayment` above the outstanding
  notional no longer over-redeems (#8).
- Variable rate resets in PAM, LAM, LAX, NAM, ANN, CLM and UMP apply
  `lifeCap`, `lifeFloor`, `periodCap` and `periodFloor` per the techspec
  `RR` transition; they were silently ignored (#43, SI-011).
- CAPFL evaluates its capped run with the strikes as the underlying's
  `lifeCap`/`lifeFloor`, as the techspec CAPFL schedule states. It no
  longer rejects a non-positive `rateMultiplier`, it respects period bounds
  on the underlying, and it no longer clamps the initial `IPNR`/`RRNXT`
  (#43).
- Null elements in decimal array attributes are rejected instead of being
  dropped (#26).
- Calendar events were invisible in browsers outside UTC, plus two other view
  bugs found by the new client tests.
- Extreme terms panicked (aborting the WASM Explorer) on decimal overflow or
  division by zero in every engine (#34).
- LAM/ANN/LAX without `maturityDate` and with `nextPrincipalRedemptionPayment
  = 0` divided by zero (#35).
- UMP and CLM did not role-sign a carried `accruedInterest` (#36).
- LAX `INC` segments redeemed principal instead of increasing it. They now
  emit `PD` events (#37, SI-002).
- LAX passes its official testbed (18/18, was 3/18).
  - Without `maturityDate`, the maturity is inferred from the array principal
    schedule; it used to require the scalar redemption terms.
  - An array anchor attribute without its cycle array schedules one event per
    anchor; such arrays used to be dropped.
  - `INC` segments emit `PI` instead of `PD` (SI-006, superseding SI-002).
  - `arrayFixedVariable` is applied per rate segment, and an `F` segment
    emits `RRF` instead of `RR` (#44).
- STK (10/10, was 0/10) and COM (4/4, was 0/4) pass their official testbeds
  (SI-007).
  - Positions carry no notional state.
  - `quantity` defaults to 1.
  - `purchaseDate` and `priceAtPurchaseDate` are optional.
  - STK dividends are observed on `marketObjectCodeOfDividends`, else on
    `CID-DV`, and are business-day shifted.
  - An open dividend schedule rolls to the analysis horizon instead of
    paying only its anchor.
- OPTNS (23/23, was 0/23) and FUTUR (14/14, was 0/14) pass their official
  testbeds (SI-008).
  - Both emit `PRD`, `MD`, `XD` and a settlement `STD` at the exercise date
    plus `settlementPeriod`. They used to emit a single `MD` payoff.
  - Payoffs are per unit; `notionalPrincipal` is no longer required.
  - The underlying is read from the `contractStructure` `UDL`/`MOC`
    reference.
  - FUTUR's `deliverySettlement` was inverted: `S` is cash settlement.
- FXOUT (12/12, was 1/12), SWPPV (14/14, was 0/14) and CAPFL (4/4, was
  0/4) pass their official testbeds (SI-009).
  - FXOUT delivers two gross `MD` legs, or under `deliverySettlement = S`
    pays one net `STD` after `settlementPeriod`.
  - SWPPV without a `contractStructure` runs its own state machine, emitting
    `IPFX`/`IPFL` under `D`, and accepts the roles `RF`/`PF`.
  - CAPFL no longer appends an `MD` and reports zero states.
  - FXOUT and SWPPV pay `TD` unsigned.
  - Settlement periods with a stub suffix (`P5DL0`) parse.
- CEG (13/14, was 0/14) and UMP (9/9, was 1/9) pass their official
  testbeds (SI-010).
  - CEG emits `PRD` and reports the covered notional on `PRD`, `FP` and `XD`.
  - CEG triggers on credit events against contract-identifier references
    and uses its own `notionalPrincipal` as the exposure when set.
  - CEG settles the exposure plus the accrued fee.
  - UMP capitalises scheduled interest (`IPCI`) and rolls its schedule to
    the analysis horizon.
  - guarantee14 (a truncated expected payoff) and the ANN case `ad0` (an
    `AD` event no input produces) are documented as known quirks 10 and 11
    and stay off their gates. The report is 275/277 contracts.
- A CAPFL seller (`SEL`), and other roles in several engines, had the wrong
  role sign (#38).
- STK, UMP and CLM silently cut schedules after 20,000 rolls (#39).
- CEC reported `contractStatus` "active" after its maturity or settlement
  (#40).
- The WASM scenario silently dropped a credit event's `contractId`, so
  CEG/CEC never triggered through the JSON API (#41).
- Unset cycle anchors now take the techspec default `IED + cycle` (SI-037).
  PAM, LAM, NAM, ANN and LAX default `IPANX`, `PRANX`, `RRANX`, `SCANX` and
  `IPCBANX`: a PAM with `cycleOfInterestPayment` but no anchor lost its
  interest, and the amortizers failed with "missing required attribute:
  cycleAnchorDateOfPrincipalRedemption". UMP and the degenerate SWPPV roll
  from `IED + cycle` instead of `IED`, and the SWPPV honours an `RRCL`
  without `RRANX`. CEG and CDSWP default `FEANX` to `PRD + FECL`. A
  differential slice of 384 cases that omit anchors pins the defaults
  against the oracle.
- A cycle anchor at or past its schedule end (explicit, or a default
  `IED + cycle` beyond maturity) no longer reports events after `MD`.
  `S(s, c, T)` with `s >= T` is now the schedule end `T` alone (SI-038):
  a PAM whose interest cycle outlasts the contract pays its interest at
  `MD` instead of a zero `IP` after it, and `PR`, `RR`, `SC`, `IPCB`, CLM
  `IPCI`, STK dividends and CEG fees past maturity are no longer
  scheduled. The default-anchor differential slice now covers such
  anchors.
