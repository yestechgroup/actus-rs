# Changelog

All notable changes to this project are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
will follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html) once it
publishes its first release. Until then everything is under `Unreleased`.

## [Unreleased]

Everything since the crates were imported from `onboarding-os`.

### Added

- Engines for 18 of the 21 ACTUS dictionary v1.4 contract types: PAM, LAM,
  LAX, NAM, ANN, CLM, UMP, CSH, STK, COM, FXOUT, SWPPV, SWAPS, CAPFL, OPTNS,
  FUTUR, CEG and CEC. BCS, CDSWP and MAR have no engine yet.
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
    well-formed terms for all 18 engine types, with seed contracts in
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
  `IPCB`. The 2048-case corpus and its hash are unchanged. Fees stay
  excluded: the fixed-income engines have no `FP` event.
- PAM and ANN schedule the `SC` series and start their scaling multipliers
  from `SCNT`/`SCIP`; PAM used `SCCDD`, an index level, as the multiplier.
  NAM and ANN lower the notional by the unscaled net redemption (SI-016).
- `30E360ISDA` counts a month-end start date as day 30 in every month, not
  only in February (SI-019).
- `docs/spec-interpretations.md`: SI-016 to SI-020 (scaling, elements
  calculated at the maturity, progressed contracts, day counts, interest
  calculation bases).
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
- The fixed-income oracle matures an ANN without `maturityDate` at its
  `amortizationDate` (the lifetime `min(MD, AMD, ...)`), so the SWAPS
  oracle reproduces all 11 SWAPS testbed cases; a third of the SWAPS slice's
  ANN legs take that shape (slice re-pinned).
- `actus_conformance::oracle_covered_types()`: the types any oracle covers.
  CSH, STK, COM, FXOUT, SWPPV, SWAPS, CAPFL, OPTNS and FUTUR move to
  verification tier A.
- `docs/spec-interpretations.md`: SI-040 to SI-045 (CSH analysis dates
  before the status date, the SWPPV and SWAPS purchase window, SWAPS single
  settlement merging, SWPPV interest elements at the initial exchange,
  OPTNS and FUTUR terminations, CAPFL strikes).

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

### Fixed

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
