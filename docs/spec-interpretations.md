# Spec interpretations

Where the ACTUS specification is ambiguous, or its sources disagree, this
log records the reading the engine implements and the evidence behind it.

Each entry gives:
- the spec section;
- the possible readings;
- the chosen reading;
- the evidence.

Evidence comes from three sources:
- **Official testbeds** (`vendor/actus/tests`). Where they decide a
  question, the entry names the case that fails when the behaviour is flipped.
- **The techspec** (`vendor/actus/techspecs/actus-techspecs.tex`, cited by
  line).
- **The actus-core reference implementation.** It was read, not run. The copy
  is actus-core 1.0.1 as mirrored in `chainaim3003/ChainAimACTUSLocal` at
  commit `007979b9eede8a1a2b29baa9c5e8a9bdcf631b15`, under `actus-core/`;
  the official `actusfrf/actus-core` repository is not publicly reachable.

Entries are numbered `SI-001`, `SI-002`, and so on. Never renumber.

---

## SI-001: `PRD`/`TD` payoffs combine the role sign with a signed `Ipac`

**Section.** PAM functions table (techspec l. 941, l. 953); LAM, NAM, ANN
and LAX inherit it ("Same as PAM"); UMP uses the PAM functions.

**Question.** The payoffs are:

- `POF_PRD = X · R(CNTRL) · (−1) · (PPRD + Ipac(t⁻) + Y · Ipnr · Nt)`
- `POF_TD = X · R(CNTRL) · (PTD + Ipac(t⁻) + Y · Ipnr · Nt)`

`Ipac` and `Nt` are already role-signed states. For `RPL` the accrued part
therefore enters with the opposite sign to the price, and a `PRD`/`TD`
payoff is not the mirror image of the `RPA` one.

**Readings.**

1. Literal: the formula as written. For `RPL`, `PRD` pays `PPRD − |Ipac|`.
2. Mirror: apply `R(CNTRL)` to the unsigned accrual, so that `RPL` exactly
   negates `RPA`.

**Chosen.** Reading 1, the literal formula.

**Evidence.**
- *Flip experiment.* Switching LAM to reading 2 fails two official cases:
  - `lam04` (`RPL`, `TD`): payoff expected −2097.836901742, reading 2 gives
    −2102.163098258;
  - `lam21` (`RPL`, `PRD`): payoff expected 5194.5205479452, reading 2 gives
    5205.4794520548.
- *Reference.* actus-core computes the same literal formula.

**Consequence.** The role-symmetry property test
(`crates/actus-testgen/tests/properties.rs`) checks every payoff except
`PRD`/`TD`. For those it checks only the states, which do mirror.

---

## SI-002: LAX `INC` segments are principal increases, reported as `PD`

> **Superseded by SI-006.** `INC` elements are now reported as `PI`; the
> amounts below are unchanged.

**Section.** LAX schedule (techspec l. 1298, `PI` row) and LAX functions
table (l. 1402):

- `POF_PI = X · R(CNTRL) · (−1) · Nsc · Prnxt`
- `STF_PI`: `Nt⁺ = Nt⁻ + R(CNTRL) · Prnxt`, accrual and `Ipcb` as for `PR`.

**Question.** The techspec, and actus-core
(`ExoticLinearAmortizer.java` l. 128–135, `POF_PI_LAX`, `STF_PI_LAX`),
schedule a `PI` (principal increase) event for every element of an
`ARINCDEC = INC` segment. The v1.4 dictionary event vocabulary
(`actus-dictionary-event.json`), from which `actus-model` generates
`EventType`, has no `PI`. Its closest event is `PD` (principal drawing:
"drawing of principal amount").

Before this entry, the engine reported `INC` elements as `PR` and gave them
NAM-like economics: a net `Prnxt − Ipac` that *reduced* an `RPA` notional
and did not mirror under `RPL`.

**Readings.**

1. Add a non-dictionary `PI` event type.
2. Report the increase as the dictionary's `PD`.
3. Keep `PR` and fix only the amounts.

**Chosen.** Reading 2. The amounts and the direction follow the techspec
exactly; only the label maps to the dictionary vocabulary. Reading 3 would
report a principal *increase* as a *redemption*. Reading 1 would break the
rule that `EventType` covers the dictionary exactly. Switching to reading 1
later is a one-line change in `lax.rs` (`Kind::PrincipalDrawing`).

**Cap.** actus-core's `PI` functions keep the PR cap
`Prnxt − sgn · max(0, |Prnxt| − |Nt|)`, apparently copied from `PR`. The
techspec `PI` row has no cap, and the engine follows the techspec. The two
differ only when one drawing exceeds the outstanding notional.

**Evidence.** Techspec l. 1298 and l. 1402; actus-core as cited. No official
testbed covers LAX `INC` segments: the LAX gate replays the LAM cases, which
have no array terms.

---

## SI-003: one contract role sign function over the dictionary vocabulary

**Section.** "Contract Role Sign Convention" (techspec l. 533–591, table
`tbl:cntrl`).

**Question.** The techspec table lists:

| Sign | Roles |
|------|-------|
| −1 | `RPL`, `ST`, `SEL`, `PFL`, `GUA`, `UDLM` |
| +1 | `RPA`, `LG`, `BUY`, `RFL`, `COL`, `CNO`, `OBL`, `UDL`, `UDLP` |

The v1.4 dictionary role vocabulary differs: it has `RF` (receive fix) and
`PF` (pay fix), and no `LG`, `ST`, `GUA` or `OBL`.

Before this entry, the engines used four different mappings:
- the fixed-income helper signed only `RPL` as −1;
- UMP, STK, FXOUT, FUTUR and OPTNS signed `RF` (*receive* fix) as −1 and
  `PFL` as +1;
- CEC and CEG signed only `SEL` as −1.

As a result, a CAPFL sold by its creator (`SEL`) received the buyer's cash
flows.

**Readings.** For each dictionary role, the techspec sign. Two roles need a
choice:
- `RF`/`PF`: they could follow `RFL`/`PFL` (receive is a claim, pay is an
  obligation), or follow `LG`/`ST`;
- an unset role: +1, or an error.

**Chosen.** `common::contract_role_sign`, used by every engine:

| Sign | Roles |
|------|-------|
| −1 | `RPL`, `PFL`, `PF`, `SEL`, `UDLM` |
| +1 | `RPA`, `RFL`, `RF`, `BUY`, `COL`, `CNO`, `UDL`, `UDLP`, and an unset role |

SWAPS and SWPPV still accept only their leg roles `RFL`/`PFL`.

**Evidence.**
- *Techspec.* The table above.
- *Reference.* actus-core `ContractRoleConvention.roleSign` maps `RPA`, `BUY`,
  `RFL` and `RF` to +1, and `RPL`, `SEL`, `PFL` and `PF` to −1. It rejects
  the remaining roles; the engine uses the techspec signs for them instead.
- *Dictionary.* The descriptions of `RF` ("receives the fixed leg") and `PF`
  ("pays the fixed leg").
- *Snapshot.* No official testbed changes: they use `RPA`/`RPL`, `RFL`/`PFL`
  and `BUY`/`SEL` only where the old mappings already agreed.
- *Unset role.* +1 keeps every testbed that omits the role (for example the
  SWAPS legs) unchanged.
- *Orientation.* With `Nt = sgn · NT`, the PAM `IED` payoff is
  `−sgn · (NT + PDIED)` and the `IP` payoff `Ipac + Y · Ipnr · Nt`: a lender
  (`RPA`) pays out the principal and receives the interest (pam01, pam03).

---

## SI-004: a carried `accruedInterest` is role-signed

**Section.** PAM states table, `Ipac(t₀) = IPAC` (techspec l. 853), and
`STF_IED` (l. 889). LAM, NAM, ANN, LAX, CLM and UMP inherit both.

**Question.** The techspec sets the state to the attribute `IPAC` without
applying `R(CNTRL)`. Every other monetary state, `Nt` for one, is
role-signed.

**Readings.**

1. Unsigned: the text as written.
2. Role-signed: `Ipac = R(CNTRL) · IPAC`.

**Chosen.** Reading 2, for every engine. PAM, LAM, LAX, NAM and ANN already
did this (#27); CLM and UMP did not until this entry.

**Evidence.**
- *Testbeds.* `nam04` and `lam04`, both `RPL` with a carried
  `accruedInterest`, pin the signed state (#27).
- *Reference.* actus-core signs it in the initial states of every type
  concerned, `CallMoney` (l. 162) and `UndefinedMaturityProfile` (l. 159)
  included, and its `STF_IED_PAM`, which CLM and UMP use, keeps that signed
  state.
- *Property.* Without the sign, an `RPL` contract does not mirror its `RPA`
  twin.

---

## SI-005: testbed-attested event types outside the v1.4 dictionary

**Section.** Dictionary event vocabulary (`actus-dictionary-event.json`);
LAX schedule and functions (techspec l. 1298, l. 1402, the `PI` rows);
SWPPV schedule and functions (l. 2130, l. 2135, l. 2211, l. 2215, the
`IP^(fix)` and `IP^(var)` rows).

**Question.** `actus-model` generates `EventType` from the dictionary, and
a test requires it to cover the dictionary exactly. Three event types that
the techspec defines, and that the official testbeds expect, are not in the
dictionary:

| Token | Meaning | Techspec | Testbed |
|-------|---------|----------|---------|
| `PI` | LAX principal increase (`ARINCDEC = INC`) | l. 1298, l. 1402 | `actus-tests-lax.json`, 18 events (lax16–lax18) |
| `IPFX` | SWPPV fixed-leg interest, `DS = 'D'` | `IP^(fix)`, l. 2130, l. 2211 | `actus-tests-swppv.json`, 45 events (10 cases) |
| `IPFL` | SWPPV floating-leg interest, `DS = 'D'` | `IP^(var)`, l. 2135, l. 2215 | `actus-tests-swppv.json`, 45 events (10 cases) |

**Readings.**

1. Keep `EventType` to the dictionary; the testbeds that use these tokens
   cannot even be loaded.
2. Map each token to its nearest dictionary event (`PI` → `PD`, as SI-002
   did; `IPFX`/`IPFL` → `IP`).
3. Add the three tokens to `EventType`, kept apart from the dictionary
   vocabulary.

**Chosen.** Reading 3, through the generator rather than by hand:
- `crates/actus-model/extensions/event-types.json` lists each extension
  with its identifier, sequence, techspec lines and testbed files. It is
  crate data, not vendored data.
- The generator appends them to `EventType` with a "Testbed extension"
  doc comment. `EventType::DICTIONARY` is exactly the dictionary,
  `EventType::EXTENSIONS` exactly the extensions, and `ALL` both;
  `is_dictionary()` tells them apart. The generator rejects an extension
  that collides with a dictionary acronym or identifier.
- `tests/dictionary.rs` checks that `EXTENSIONS` equals the set of event
  types the vendored testbeds use minus the dictionary's. The vocabulary
  widens only by testbed evidence, and a testbed bump that drops or adds
  one fails the test.
- Sequences: `PI` takes `PR`'s 3 (it is the `INC` counterpart of `PR` in
  the LAX schedule; the testbed orders same-day `PI, IP`). `IPFX` and `IPFL`
  take `IP`'s 8; the testbed orders same-day `IPFX, IPFL, RR`, so an
  engine emits `IPFX` first and the stable sort keeps it there.

`EventType` stays exhaustive (the maintainers chose not to add
`#[non_exhaustive]` in this batch).

**Evidence.** The techspec rows above, and the testbed counts. Reading 1
makes 3 of 18 LAX cases and 10 of 14 SWPPV cases unloadable. Reading 2
would report a principal *increase* as a drawing and merge legs the
techspec keeps apart when `DS = 'D'`. Which engines emit the extensions is
decided per type (SI-002 for LAX `PI`; SWPPV in its own entry).

---

## SI-006: LAX `INC` segments are reported as `PI` (supersedes SI-002)

**Section.** As SI-002: LAX schedule (techspec l. 1298, `PI` row) and LAX
functions table (l. 1402).

**Question.** SI-002 reported the principal increase of an `ARINCDEC = INC`
segment as the dictionary's `PD`, because the dictionary has no `PI` and
no official testbed covered `INC` segments. Both premises changed:
SI-005 adds `PI` to `EventType` as a testbed extension, and the vendored
`actus-tests-lax.json` expects `PI` for every `INC` element (lax16 to
lax18, 18 events).

**Readings.**

1. Keep SI-002: report `PD`.
2. Report `PI`, as the techspec, actus-core and the testbed do.

**Chosen.** Reading 2. Only the label changes (`Kind::PrincipalIncrease`
in `lax.rs`). The amounts, the direction and the uncapped drawing are
SI-002's, and the testbed confirms them: lax16 pays −20 per `PI` and grows
the notional by 20. SI-002 stays in this file as the record of the earlier
reading.

**Related LAX readings settled by the same testbed.**

- `arrayFixedVariable` is selected per rate segment (#44). An `F` segment
  emits `RRF` and sets `ARRATE[i]` as the new rate (lax17: 0.06, 0.07,
  0.08). A `V` segment emits `RR` and adds `ARRATE[i]` to the observed rate
  (lax18).
- An array anchor attribute without its cycle array is one event per
  anchor (lax12 and lax14 for principal and interest, lax17 and lax18 for
  rate resets).
- Without `maturityDate`, `Md` is the first principal schedule element at
  which the notional, grown by the `INC` elements and reduced by the `DEC`
  elements, reaches zero. The last segment rolls its cycle
  `ceil(remaining / ARPRNXT)` times, as the LAM inference does. This
  matches every expected maturity in lax04 to lax18.
- Segment defaults. `ARPRNXT[i]` falls back to `PRNXT`, then to the LAM
  default (the notional over the schedule elements, SI-026), and
  `ARINCDEC[i]` defaults to `DEC`. A `DEC` element redeems like a LAM `PR`:
  capped at the remaining notional (SI-027), paying `sgn · Nsc · redemption`.
- The `IP` series runs on the array interest schedule (`ARIPANX`/`ARIPCL`)
  when present; else on the scalar `IPANX`/`IPCL` schedule with the `IPCI`
  series as in LAM; else on the principal schedule dates plus the maturity
  (the paper §7.4 alignment of interest with redemption). Without an array
  rate schedule, the `RR` series is the scalar one with LAM's `RRF`
  (SI-022). Everything else (`IED`, `MD`, `IPCB`, `SC`, `PRD`/`TD`, the
  same-timestamp order, progressed contracts) is LAM's.
- When the cycle array is shorter than the anchor array, the techspec
  reuses the first cycle; settled by SI-046 (the engine reused the last).

**Evidence.** `actus-tests-lax.json` at the pinned commit `f7a8064`: 18/18
cases pass. Techspec l. 1298 and l. 1402.

---

## SI-007: STK and COM positions: per-unit payoffs, no notional state, observed dividends

**Section.** STK schedule, states and functions (techspec l. 1955–2007);
COM (l. 2011–2040, "Same as STK"); the `tmax` analysis parameter (l. 384).

**Question.** The engine modelled both types as a share count times a
price: it required `quantity`, `purchaseDate` and `priceAtPurchaseDate`,
carried the position notional `sgn · QT · PPRD` as `notionalPrincipal`,
paid dividends as `sgn · QT · DVNP`, and without a termination date paid
only the dividend anchor. The vendored testbeds (`actus-tests-stk.json`,
`actus-tests-com.json`) disagree with each of these, and the techspec
partly agrees with the testbeds:

- The techspec STK states are only `Prf` and `Sd`; every testbed event
  reports `notionalPrincipal = 0`.
- STK payoffs are per unit: `POF_PRD = sgn · (−1) · PPRD`. No STK case
  sets `quantity` (stk01: `PPRD = 1100`, `PRD = −1100`). COM cases set it,
  and the testbed multiplies (com03: `QT = 3`, `PRD = −2100`, `TD = 2700`),
  although COM's functions are "Same as STK".
- stk08–stk10 and com02 have no `purchaseDate` and expect no `PRD`.
- The DV series is observed: `POF_DV = sgn · O(CID + "-DV", t)`. The
  testbed names the series in `marketObjectCodeOfDividends`, an attribute
  the dictionary lacks (stk06: `STK06_DV`, not `stk06-DV`).
- The DV series runs to `tmax`, which the testbed sets with `to` (stk06's
  last dividend is on its `to`, 2018-01-01). Dates are business-day
  shifted (stk09: 2017-01-01 is a Sunday, paid 2017-01-02 under `SCF`).

**Readings.**

1. Keep the quantity model.
2. Follow the testbeds for both types.

**Chosen.** Reading 2.
- No notional state: every STK and COM event reports `notionalPrincipal = 0`.
- Every payoff is `sgn · QT ·` the per-unit amount, with `QT` defaulting
  to 1. STK cases then pay per unit, and COM cases multiply, as both
  testbeds expect.
- `purchaseDate` and `priceAtPurchaseDate` are optional. Without a purchase
  or exchange date, the position was entered before the status date and
  emits no entry event. A purchase date without its price is still
  reported as missing.
- The dividend per unit is the observation of `marketObjectCodeOfDividends`,
  else of the techspec series `CID-DV`, else `nextDividendPaymentAmount`,
  else zero. The techspec's separate `DV(fix)` event at `DVANX` is not
  modelled: a fixed `DVNP` pays on every schedule date, as before.
- The open dividend schedule rolls up to and including the analysis horizon
  (`RiskFactorProvider::analysis_horizon`, the techspec's `tmax`), which the
  conformance harness sets from `to`. Without a horizon it rolls ten years
  past the status date (`common::OPEN_SCHEDULE_CAP_MONTHS`). With a
  termination date it stops strictly before `TD`, as before.
- Each dividend date is shifted by the business day convention and calendar.
  Without `DVCL` only the anchor pays. The ex-dividend date `DVEX` is not
  read: dividends are attributed to their schedule dates.
- **Entry.** The purchase price settles at `purchaseDate`, or at
  `initialExchangeDate` when that is set and coincides. When both are set
  and differ, `IED` is a zero-payoff agreement event and the price settles
  at `PRD`.
- **Sale.** `TD` pays `sgn · QT ·` the per-unit sale price and reports the
  terminated status. The price is the observation of `marketObjectCode` at
  `TD` (rate view, then index view), else `priceAtTerminationDate`, else
  `marketValueObserved`; with none, the attribute is reported missing.
- Events at or before the status date are not observed.

**Evidence.** STK 10/10 and COM 4/4 at the pinned commit `f7a8064`.
Flipping the notional state breaks every case. Requiring the quantity
breaks every STK case; ignoring it breaks com03 and com04.

---

## SI-008: OPTNS and FUTUR: the `PRD, MD, XD, STD` stream, per unit

**Section.** OPTNS schedule, states and functions (techspec l. 2395–2475);
FUTUR (l. 2476 onwards, the OPTNS machinery with `Xa = S − PFUT`).

**Question.** The engines paid a single `MD` of `sgn · NT · intrinsic`.
They required `notionalPrincipal` and read the underlying from
`marketObjectCode`, and FUTUR rejected `deliverySettlement = S` as
physical delivery. The vendored testbeds (`actus-tests-optns.json`,
`actus-tests-futur.json`) set none of `notionalPrincipal` or
`marketObjectCode`. They name the underlying in `contractStructure`
(`UDL`, `MOC`), set `deliverySettlement = S`, and expect four events. The
testbed also departs from the techspec in three places:

- **`XD` at maturity.** The techspec schedules `XD` from the `Xd` state, or
  from observed exercise events for non-European options. The testbed
  emits `XD` at the maturity of every European case (option01).
- **`STD` from the computed `XD`.** The techspec puts `STD` at
  `attr XD + STD`, undefined without the `XD` attribute. The testbed puts
  it at the computed `XD` plus `settlementPeriod`, business-day shifted
  (option06: 09-30 + 3 days = Saturday 10-03, shifted to Monday 10-05
  under `CSF`; option07: Friday 10-02 under `CSP`).
- **Signed `PRD`.** The techspec OPTNS `PRD` is `(−1) · PPRD`, unsigned.
  The testbed signs it (option04, `SEL`: `+10`).

**Readings.**

1. Keep the single `MD` payoff.
2. Follow the techspec rows literally.
3. Follow the testbeds.

**Chosen.** Reading 3, implemented once in `optns::evaluate_exercised`:
- `PRD` pays `−sgn · PPRD`; `MD` and `XD` at the maturity pay 0.
- `STD` at `XD + settlementPeriod`, shifted, pays `sgn · Xa`.
- The option `Xa` is the per-unit intrinsic value at `XD`. The future `Xa`
  is `S − PFUT`, which can be negative (future01: `−16.3`).
- An `exerciseDate` attribute is an exercise that already happened: its
  `exerciseAmount` is paid without an observation (option13/14,
  future13/14). Events at or before the status date are not reported.
- The underlying is the `UDL`/`MOC` reference, else `marketObjectCode`,
  observed through the index view first.
- The option `Xa` is `max(S − OPS1, 0)` for a call, `max(OPS1 − S, 0)` for
  a put and their sum for `CP`. Without an observation at `XD` the
  `exerciseAmount` attribute is used. `IED` is emitted only when
  `premiumDiscountAtIED` is set, paying `−sgn · PDIED`.
- Only European exercise is implemented; another `optionExerciseType`
  reports an invalid transition.
- Payoffs are per unit, and every event reports `notionalPrincipal = 0`.

**Event order.** The testbeds order the same-day events `MD, XD, STD`,
which is the dictionary order (19, 20, 21). `event::sequence_rank` ranks
`XD` just before `IP` for the CLM exercise notice. The new
`event::sequence_rank_for` keeps the dictionary rank of `XD` for OPTNS and
FUTUR, and `EngineRegistry` sorts with it. Every other type orders exactly
as before.

**Delivery settlement.** The dictionary defines `S` as cash settlement and
`D` as physical delivery; FUTUR had the two inverted. Only cash settlement
is implemented. `D` reports an invalid transition, and an unset value
settles in cash, although the dictionary's default is `D`, so that terms
without the attribute still evaluate.

**Evidence.** OPTNS 23/23 and FUTUR 14/14 at the pinned commit `f7a8064`.
The dictionary rank of `XD` is needed by every case with `XD` and `STD` at
the maturity, for example option02.

---

## SI-009: FXOUT, SWPPV and CAPFL: settlement modes, unsigned `TD`, no derived states

**Section.** FXOUT (techspec, schedule and functions); SWPPV (l. 2107–2240);
CAPFL. Also SI-005's open SWPPV question about which engines emit `IPFX`
and `IPFL`.

**Question.** The vendored testbeds (`actus-tests-fxout.json`,
`actus-tests-swppv.json`, `actus-tests-capfl.json`) disagree with the
engines, and in places with the techspec:

- **FXOUT** ignored `deliverySettlement` and always paid one net `MD`
  settlement observed at `MD`. It also reported `sgn · NT` as its notional
  state. The testbed expects:
  - two gross `MD` legs for `D` or an unset value (fxout01: `+2000` USD,
    `−1000` EUR);
  - for `S`, one `STD` at `MD + settlementPeriod` paying
    `sgn · (NT − O(CUR2/CUR, MD) · NT2)` (fxout11: observed on 01-10,
    paid on 01-15);
  - `notionalPrincipal = 0` throughout.

  The techspec names the delivered legs `STD(1)/STD(2)` at `MD`.
- **SWPPV** built two synthetic PAM legs and merged them, which netted the
  `IED` notional to 0 and paid one `IP`. It rejected the dictionary roles
  `RF`/`PF`, and `ContractTerms` had no `nominalInterestRate2`. The testbed
  expects:
  - `Nt = sgn · NT` from `IED`;
  - the floating rate starting at `IPNR2`;
  - `IPFX` paying `sgn · Y · IPNR · NT`, then `IPFL` paying
    `−sgn · Y · Ipnr · NT`, under `D`, and one net `IP` under `S`;
  - `MD` paying 0 with the rate kept, and `PRD` paying `−sgn · PPRD`;
  - accrued interest reported as the signed fixed-leg accrual.

  The techspec signs the legs twice (`sgn` times an already signed `Nt`),
  calls the maturity event `PR` and zeroes `Ipnr` at `PR`/`TD`.
- **`TD`** pays the unsigned `PTD` in both testbeds: fxout10 (`RPL`) pays
  `+100`, swppv13 (`PF`) pays `+400`. The techspec's `POF_TD` is
  `sgn · PTD`, and the STK testbed does sign it (SI-007).
- **CAPFL** appended a zero-payoff `MD` and copied the uncapped
  underlying's states. The techspec CAPFL schedule has no `MD`, and every
  testbed event reports zero states.
- **Settlement period.** The FXOUT and CEG testbeds write settlement
  periods with an ACTUS stub suffix (`P1DL0`, `P5DL0`), which the parser
  rejected.

**Readings.**

1. Keep the engines.
2. Follow the techspec rows literally.
3. Follow the testbeds.

**Chosen.** Reading 3.
- **FXOUT.**
  - `D` and an unset value deliver the two gross `MD` legs, each in its own
    currency.
  - `S` pays the net `STD` at the business-day-shifted `MD + STP`, at the
    rate observed at `MD`.
  - No notional state. `TD` pays the unsigned `PTD`.
- **SWPPV degenerate mode** (no `contractStructure`) is now the swap's own
  state machine, `swppv::evaluate_native`.
  - The interest dates are `S(IPANX, IPCL, MD)`; the resets are
    `S(RRANX, RRCL, MD)` without the maturity, or the anchor alone.
  - `IPFX` and `IPFL` are emitted under `D`, and one net `IP` under `S` or
    an unset value, so that existing unset terms keep their net payment.
  - `TD` pays the unsigned `PTD`. Events before `PRD` are evaluated but not
    reported.
  - `RF`/`PF` sign like `RFL`/`PFL`.
  - The composed mode (`contractStructure` legs) is unchanged.
- **Model.** `ContractTerms` gains the dictionary attribute
  `nominalInterestRate2` (`IPNR2`).
- **CAPFL** reports only the `IP` differences, with zero states. The last
  `IP` carries the matured status.
- **Settlement-period parser.** `add_period` accepts and ignores a trailing
  stub indicator (`L0`, `L1`, `S0`, `S1`).

**Evidence.** FXOUT 12/12, SWPPV 14/14 and CAPFL 4/4 at the pinned commit
`f7a8064`.

---

## SI-010: CEG coverage, identifier references and fee accrual; UMP capitalises

**Section.** CEG schedule, states and functions (`Nt`, `PRD`, `FP`, `XD`,
`STD`); UMP schedule (`IPCI = S(IPANX, IPCL, Md)`, `Md = tmax`).

**CEG question.** The engine had several gaps against the testbed
(`actus-tests-ceg.json`):
- It emitted no `PRD`.
- It matched credit events only through embedded contracts, so the testbed's
  `CID` references (guarantee01–08) never triggered.
- It could not value an identifier reference, which carries no contract to
  evaluate.
- It left coverage out of the `FP` states.
- It settled `Xa` without the fee accrued since the last `FP`.

The techspec's `Xa = CECV · Nt⁻` also applies coverage a second time,
because `Nt` already includes it. The testbed applies it once (guarantee06:
`700000` for `0.7` × 1M).

**CEG chosen.**
- **Exposure.** The exposure is the guarantee's own `notionalPrincipal` when
  set (the techspec `Nt` initialisation, the only exposure an identifier
  reference has). Otherwise it is the covered contracts' aggregate per
  `guaranteedExposure`, summed over every covered contract (guarantee09:
  5M + the LAM's 2M remaining).
- **Coverage.** The guaranteed notional `CECV · exposure` is reported on
  `PRD`, `FP` and `XD`, and settled once.
- **`PRD`.** It pays `−sgn · PPRD`.
- **Credit events.** They match covered references by
  `ContractReference::contract_identifier`, which covers both `CID` and
  `CNT`.
- **Notional-basis fees.** They are charged on the guaranteed notional.
- **`STD`.** It pays `sgn · (Xa + Feac)`.
  - For `FEB = A`, `Feac` is `FER · Y(t_prev, t) / Y(t_prev, t_prev + FECL)`.
    The period is one regular fee cycle even where a long stub ends the
    schedule (guarantee14: 80/92 × 10000).
  - For `FEB = N`, `Feac` is `FER · NT · Y(t_prev, t)`.
- **Fee series.** `FP` on `FEANX`/`FECL`. `FEB = N` (the default) pays
  `sgn · FER · NT · Y` over the period since the previous fee date (the
  anchor itself accrues zero); `FEB = A` pays `sgn · FER`. `NT` is
  re-aggregated from the covered contracts at every fee date, so an
  amortizing exposure pays declining fees; each period accrues on the
  notional of its previous fee date (SI-050).
- **After a trigger.** `XD` (zero payoff, the guaranteed notional as state)
  at the credit event and `STD` at the event plus `settlementPeriod`
  (default `P0D`), business-day shifted. Fees at or before the credit event
  remain; nothing follows the settlement. Without a trigger the fees run to
  maturity and a zero-payoff `MD` closes the stream.
- **Exposure from the covered streams.** `NI` is the notional plus the
  interest accrued since the covered contract's last event; `MV` its own
  market value observation.
- **guarantee14.** The testbed expects a truncated amount (vendor README
  known quirk 11), so the case stays off the gate.

**UMP question.** The engine paid scheduled interest as `IP` and generated
no schedule without a termination date. The techspec UMP interest schedule
is `IPCI` on `S(IPANX, IPCL, Md)` with `Md = tmax`. The testbed
(`actus-tests-ump.json`) capitalises (ump02: the notional grows from 1000
to 1009.88 over a year) and ends the series strictly before its `to`
(ump04: `to` 2018-01-01, last `IPCI` 2017-01-01).

**UMP chosen.**
- Scheduled interest is `IPCI`, which adds the accrual to the notional at a
  zero payoff.
- The scheduled series run strictly before the termination date, or else
  before the analysis horizon (`RiskFactorProvider::analysis_horizon`, else
  ten years past the status date).
- Observed `IP` and `PR` events are unchanged. The techspec also reads an
  observed `PI` as a principal increase; SI-012 adds its replay.
- An observed `PR` redeems the `PRNXT` state, held constant across
  redemptions and capped at the outstanding notional, after folding the
  period accrual into `IPAC`; it pays `sgn · Nsc · PRNXT`. An observed `IP`
  pays `Isc · (Ipac + Y · Ipnr · Nt)` (the PAM `IP` row) and resets `Ipac`.
  Rate resets follow the PAM `RR` row on the same window (with `RRF` and
  the end of month convention, SI-049).
- `TD` pays `sgn · (PTD + Ipac + Y · Ipnr · Nt)` (the PAM `TD` row), zeroes
  the notional states and reports the terminated status. Without `TD` the
  stream ends after the last event with the active status: a synthetic
  maturity would contradict the undefined maturity.
- Events at or before the status date, observed events at or before `IED`
  and events after `TD` are not observed (the CLM window, SI-034). `IED`
  pays `−sgn · NT`; `premiumDiscountAtIED` is not applicable to UMP.

**Evidence.** CEG 13/14 and UMP 9/9 at the pinned commit `f7a8064`. CEC
stays 15/15 under the shared credit event matching.


## SI-011: Rate reset caps and floors, and the CAPFL capped run

**Section.** PAM functions table, `RR` and `RRF` rows (techspec l. 986–1009);
LAM (l. 1236–1240), LAX (l. 1450–1454) and NAM/ANN (l. 1731–1736) repeat
the `RR` row; CLM and UMP inherit it ("Same as PAM"). PAM `IED` row
(l. 887). CAPFL schedule (l. 2335).

**Question.** The `RR` transition bounds the variable reset:
`Δr = min(max(O(RRMO, t)·RRMLT + RRSP − Ipnr⁻, RRPF), RRPC)` and
`Ipnr⁺ = min(max(Ipnr⁻ + Δr, RRLF), RRLC)`. No engine read the four
bounds (#43). Several details are open:
- whether `RRPF` is a signed bound on `Δr` or a magnitude (the dictionary
  calls it the "maximum negative rate change");
- whether the bounds also apply to the fixed reset `RRF` and to the
  initial `IPNR`;
- how CAPFL builds its capped run. The engine used to feed the underlying
  pre-clamped observations, inverting `obs·RRMLT + RRSP`. That rejected
  non-positive multipliers and ignored period bounds, and it also clamped
  the initial `IPNR` and `RRNXT` directly.

**Chosen.**
- **One transition.** `common::reset_rate` implements the `RR` row for
  PAM, LAM, LAX (including `ARFIXVAR = V` segments, with `ARRATE[i]` as the
  spread), NAM, ANN, CLM and UMP. An absent bound does not apply.
- **`RRPF` is signed.** It enters `max(Δr, RRPF)` as written, so a period
  floor of `-0.01` limits a decrease to one point. A positive `RRPF` would
  force every reset to rise; the formula has no `abs` or negation.
- **Only `RR` is bounded.** The `RRF` row is `Ipnr⁺ = RRNXT` and the `IED`
  row `Ipnr⁺ = IPNR`, both without bounds, so neither is clamped.
- **CAPFL.** The capped run is the underlying evaluated with `RRLC`/`RRLF`
  set to the strikes, and the uncapped run with both cleared, exactly as the
  CAPFL schedule row states. The strikes are the parent's `RRLC`/`RRLF`,
  falling back to the underlying's own when the parent carries none. The
  underlying's own `RR` transition applies them, after `RRMLT`/`RRSP` and together with any period bounds it
  carries. Consequently the initial `IPNR` and `RRNXT` are no longer
  clamped in the capped run.
- **SWPPV is unchanged.** Its `RR` row (l. 2223) has no bounds.

**Evidence.** No official testbed sets `RRLC`, `RRLF`, `RRPC` or `RRPF`
outside CAPFL. The four CAPFL cases start inside their band (`IPNR` 5 %
against a 7 % cap or a 2 % floor), so dropping the initial clamp changes no
testbed output: the snapshot is byte-identical before and after, and CAPFL
stays 4/4. The readings above therefore rest on the techspec rows cited.
`crates/actus-engine/tests/rate_reset_caps.rs` pins the transition for all
seven engines.


## SI-012: Observed `AD`, `PP` and `PI` events in the loan family

**Section.** PAM schedule (techspec l. 778–794): `t^AD` "with `t_i` a
custom input", and `t^PP = O^ev(CID, PP, t)` unless `PPEF = 'N'`. PAM
functions table, `AD` (l. 879) and `PP` (l. 903–912) rows; LAM `PP` row
(l. 1154–1164, adds `Ipcb = Nt` under `IPCB = NT`), repeated by NAM, ANN
and LAX; CLM and UMP `AD` "Same as PAM". UMP schedule `PR` row
(l. 1856): `t^PR = O^ev(CID, i, t0)` with `i ∈ {PR, PI}`.

**Question.** The engines received observed events
(`RiskFactorProvider::observed_events`) but only CSH, CLM (`XD`) and UMP
(`PR`, `IP`) read them (#50, #2, #51). Several details are open:
- what amount an observed `PP` or `PI` carries, and with which sign;
- whether a `PP` applies when `prepaymentEffect` is absent;
- where an analysis date at `23:59:59` sorts against the next day's events;
- what UMP's observed `PI` means.

**Chosen.**
- **Payoff.** `ObservedEvent::payoff` is the observed event's `f(e)`,
  unsigned (testbed field `value`, wasm `payoff`). The engines apply the
  contract role sign, as they do for the terms amounts.
- **One loop.** `fixed_income::evaluate_schedule` merges the observations
  into the PAM, LAM, NAM, ANN and LAX schedules at (time, dictionary
  sequence). Replayed events pass the same status date, purchase and
  termination filters as scheduled slots, and observations after the
  maturity are dropped.
- **`AD`.** The period accrual on the engine's accrual base (`Nt` for PAM,
  `Ipcb` for the amortisers) folds into `IPAC`. The payoff is zero. The
  same applies in CLM up to the maturity or call notice, and in UMP.
- **`PP`.** The accrual folds into `IPAC`, and `Nt` falls by `sgn × f(e)`,
  capped at the outstanding notional (as the redemptions are). Under
  `IPCB = NT`, `Ipcb` follows `Nt`. The payoff is `sgn × f(e)`, so a lender
  receives the prepayment. A `PP` applies unless `prepaymentEffect = N`:
  the techspec makes `t^PP` undefined only for `N`, and most terms leave
  the attribute out. Penalties (`PY`) follow in SI-013, and the `PRNXT`
  reduction under `PPEF = A` in SI-014.
- **UMP `PI`.** A principal increase, the token SI-005 attests for the LAX
  `INC` segments. The accrual folds into `IPAC`, `Nt` rises by
  `sgn × f(e)` and the payoff is `−sgn × f(e)`. Observed `IP` events keep
  paying out the accrual (SI-010), and observed `PR` events keep
  redeeming `PRNXT`.
- **Time.** An observation keeps its time as given. An analysis date at
  `23:59:59` sorts before the next day's `00:00` events and is reported at
  `23:59:59`. The day count normalises it, so it accrues up to midnight.
  The conformance comparator normalises reported times before matching,
  as it already does for expected ones.

**Evidence.** Testbed `ad0` (`ann01`) expects an `AD` at
`2013-03-31T23:59:59` with `accruedInterest` 28.4857…, the full March
accrual on `Nt` 4192.464…, ordered before the 2013-04-01 `PR` and `IP`.
Its `eventsObserved` is empty (vendor README known quirk 10), so the
harness supplies that one analysis date. With it, ad0 passes 1/1, and
flipping the order (normalising the reported time) fails it at event 5. No
testbed observes `PP` or `PI`;
`crates/actus-engine/tests/observed_events.rs` pins those rows by hand. CSH
stays 4/4, CLM 15/15 and UMP 9/9.

---

## SI-013: Penalty payments (`PY`) on observed prepayments

**Section.** PAM schedule `PY` row (techspec l. 793–794):
`t^PY = t^PP` unless `PYTP = 'O'`. PAM functions table, `PY` row
(l. 915–930): `POF_PY` is `X·sgn·PYRT` for `'A'`, `c·PYRT` for `'N'` and
`c·max(0, Ipnr⁻ − O^rf(RRMO, t))` for `'I'`, with
`c = X·sgn·Y(Sd⁻, t)·Nt⁻`; `STF_PY` accrues into `Ipac` and sets `Sd`.
LAM `STF_PY` (l. 1168–1180) accrues on `Ipcb`; NAM, ANN and LAX reuse
`POF_PY_PAM` and `STF_PY_LAM`. The dictionary sequence runs `PY` (6)
before `PP` (7).

**Question.** `penaltyType` and `penaltyRate` are applicable to PAM, LAM,
NAM, ANN and LAX, but no engine read them (#3). Open points:
- the techspec codes `O`/`A`/`N`/`I` differ from the dictionary's
  `N`/`A`/`R`/`I`;
- `c` multiplies the role sign into `Nt⁻`, which the engines already hold
  role-signed;
- what base a relative penalty applies to;
- what `prepaymentEffect = A` and `M` change.

**Chosen.**
- **Codes.** The dictionary tokens are the vocabulary (`PenaltyType`).
  Dictionary `N` (no penalty) is the techspec `'O'`, and dictionary `R`
  (relative) is the techspec `'N'`. Without `penaltyType`, or with `N`, no
  `PY` is scheduled. An absent `penaltyRate` is the dictionary default 0.
- **Schedule.** Each replayed `PP` (SI-012, so not under `PPEF = N`) brings
  one `PY` at the same time. By the sequence it applies first, so it sees
  `Nt⁻` and `Sd⁻` before the prepayment, and the `PP` then accrues nothing.
- **Payoff.** `A`: `sgn × PYRT`. `R`: `Y(Sd⁻, t) × Nt⁻ × PYRT`. `I`:
  `Y(Sd⁻, t) × Nt⁻ × max(0, Ipnr⁻ − O^rf(RRMO, t))`, observing the rate
  reset market object at the prepayment time. A missing `RRMO` or rate is
  an error. `Nt` is role-signed, so `c` takes no second sign. With `sgn`
  applied twice, a borrower (`RPL`) would receive its own penalty. Read
  this way, a lender receives the penalty and a borrower pays it, as with
  every other payoff over `Nt`.
- **Base.** The techspec base is the outstanding notional over the period
  since the last event, not the prepaid amount, and the engine follows the
  techspec.
- **State.** `STF_PY` is the `AD` transition: the period accrual on the
  engine's accrual base (`Nt` for PAM, `Ipcb` for the amortisers) joins
  `IPAC`. The engines track no fee accrual (`Feac`).
- **`prepaymentEffect`.** SI-014 covers what `A` and `M` change.

**Evidence.** No testbed sets `penaltyType`.
`crates/actus-engine/tests/observed_events.rs` pins the three payoffs and
both role signs. It also pins the `PY`-before-`PP` order, the absence of
`PY` without a penalty or under `PPEF = N`, and that UMP, which does not
carry the terms, emits none. The testbed counts are unchanged.

---

## SI-014: `prepaymentEffect = A` reduces the remaining redemptions

**Section.** Dictionary `prepaymentEffect` (`PPEF`): `A` "Prepayment is
allowed and reduces the redemption amount for the remaining period up to
maturity", `M` "Prepayment is allowed and reduces the maturity". The
techspec's only `PP` transition is `STF_PP_LAM` (l. 1154–1164, repeated by
NAM, ANN and LAX), and it changes `Nt` and `Ipcb` but not `Prnxt`. The ANN
`PRF` and `RR` rows recalculate `Prnxt` with the annuity function.

**Question.** The engines treated `A` like `M`, so a prepayment always
shortened the amortisation (#64). The techspec does not say how `A` lowers
the redemptions.

**Chosen.**
- **`M` and an absent attribute.** No change: `Prnxt` holds, so the notional
  runs out earlier and the `MD` redeems what is left.
- **`A`, LAM and NAM.** After the `PP` transition, `Prnxt` scales by
  `|Nt⁺| / |Nt⁻|`. The redemption profile, including any balloon at `MD`,
  keeps its shape at the lower notional, and the maturity holds. For NAM,
  `Prnxt` is the total payment and scales in the same way, keeping its role
  sign.
- **`A`, LAX.** The engine keeps the product of the prepayment ratios and
  scales every later `ARPRNXT` redemption of a `DEC` segment by it. A
  carried `PRNXT` fallback scales in the state, as in LAM. `INC` drawings
  are not scaled.
- **`A`, ANN.** At the prepayment the annuity is recalculated over the
  remaining schedule, the same `A(s, T, n, a, r)` evaluation as at a `PRF`
  fixing. The payments are then level up to the unchanged maturity. This
  replaces a carried `PRNXT`, just as the next rate reset would. With no
  redemption left after the prepayment, nothing is recalculated.
- **Zero notional.** When nothing is outstanding before the prepayment,
  the ratio is 1.
- **PAM** has no redemption schedule. `A` and `M` do not change it.

**Evidence.** No testbed sets `prepaymentEffect = A` together with an
observed `PP`. `crates/actus-engine/tests/observed_events.rs` pins the
following:
- the LAM and LAX redemptions of 80 after a 200 prepayment on 1000, against
  100 under `M`, with `MD` at the original date;
- the scaled NAM payment;
- the level ANN payment (the last `IP` plus the `MD` equals the
  recalculated `Prnxt`);
- that a reducing prepayment at the maturity is not an error.

The testbed counts are unchanged.

---

## SI-015: Contract performance, credit events and default in the loan family

**Section.**
- PAM states table (techspec l. 871): `Prf(t0) = PRF`.
- PAM schedule `CE` row (l. 839): `t^CE = t(e^k) | Prf(t⁻) ≠ Prf(t⁺)`.
- PAM functions table `CE` row (l. 1026): `POF = 0.0`, `STF_AD_PAM`. LAM,
  NAM, ANN, LAX and UMP repeat it ("Same as PAM", `POF_CE_PAM`, which is 0).
- Revision history (l. 218): v1.0 "Removed default convention and updated
  POF accordingly". That is the former `D(Prf)` payoff factor, and its macro
  `\dfl` (l. 120) is no longer used.
- States dictionary `contractPerformance` (`PF`, `DL` "delayed according
  to the Grace Period", `DQ` "delinquent according to the Delinquency
  Period", `DF` "defaulted … according to Delinquency Period", `MA`, `TE`)
  and `nonPerformingDate` ("the date of the (uncovered) payment event
  responsible for the current value of the Contract Performance state").
- Terms `gracePeriod`, `delinquencyPeriod` and `delinquencyRate`.

**Question.** The loan family read none of these (#4). Only CEC and CEG
consumed observed credit events, to trigger their own payout, and the
covered contract never reacted. The techspec makes `Prf` a state and
reports its changes as `CE` events. It defines no transition that sets
`Prf`, and since v1.0 no payoff depends on it. Open points:
- which observations move `Prf`;
- what `GRP` and `DQP` do;
- whether a default changes the cash flows.

**Readings.**
1. Literal: `CE` events record the changes, and every payoff and later event
   stays as scheduled, even after `DF`.
2. Restore `D(Prf)`: payoffs are zero from `DF` on, the schedule continues
   and the states keep accruing.
3. Default is absorbing: the schedule stops at the `CE` to `DF`, and its
   state is the exposure at default.

**Chosen.** Reading 3, with escalation from the grace and delinquency
periods:

- **States.**
  - `ContractState::contract_performance` (`Prf`) starts from
    `contractPerformance`. The default is `PF`. `MA` and `TE` count as `PF`:
    the lifecycle stays with `ContractStatus`, which `MD` and `TD` drive.
  - `ContractState::non_performing_date` (`NPD`) starts from
    `nonPerformingDate`, and is kept only when `Prf` is not `PF`.
- **Observations.** An observed credit event applies when its
  `contract_id` equals the terms' `contractID` and it carries `PF`, `DL`,
  `DQ` or `DF`. An event without an identifier, or naming another
  contract, is ignored, as are `MA` and `TE`. Observations at or before
  the status date are history: the terms give the state at `t0`.
- **`CE` event.**
  - A `CE` is emitted only when `Prf` changes (`t^CE`). A repeated stage is
    no change.
  - The payoff is 0. The transition is the engine's `AD` transition: the
    period accrual on its accrual base joins `IPAC`, and `Sd = t`.
  - `Prf⁺` is the new stage. `NPD⁺` is `t` when the contract leaves `PF`,
    is kept from `DL` through `DQ` to `DF`, and is cleared on a cure to `PF`.
  - A `CE` keeps its time as given and joins the schedule like a replayed
    observation (SI-012). It sorts by the dictionary sequence (`CE` = 10:
    after `IP` and `PR`, before `MD`) and passes the same status date,
    purchase, termination and after-maturity filters.
- **Escalation.** Escalation runs from `NPD`:
  - a `DL` contract becomes `DQ` at `NPD + GRP`;
  - a `DL` or `DQ` contract becomes `DF` at `NPD + DQP`. A default wins a
    tie, and a `DL` contract without `GRP` defaults directly.
  - An escalation is a `CE` like an observed one. An observation earlier
    than the escalation changes the stage first. A cure cancels the
    escalation, and a new delay re-anchors `NPD`. An observation at the
    same time as an escalation applies first.
  - From an initial non-performing stage, escalation needs the
    `nonPerformingDate` term, and only escalations after `t0` take effect.
  - `GRP` and `DQP` are ISO periods (`PnD`, `PnW`, `PnM`, `PnY`), added as
    the CLM `xDayNotice` is (`common::add_period`).
- **Default.**
  - After the `CE` to `DF`, no later slot is applied or reported. That covers
    scheduled `IP`, `PR`, `RR`, `MD` and `TD`, same-time events later in the
    sequence, and later observations.
  - `Nt` and `IPAC` in the `DF` event's state are the outstanding principal
    and the accrued interest at default. Recovery and loss given default
    are left to the consumer.
  - A contract whose terms are `DF` at `t0` reports no events.
- **`DL` and `DQ`.** These stages leave the schedule and the payoffs
  unchanged. A payoff is the contractual obligation, which stays due, and
  every post-event state carries the stage and `NPD`. The `CE` only moves
  the accrual into `IPAC` earlier, which changes later payoffs by at most
  the decimal rounding of a split period.
- **`delinquencyRate`.** No techspec function uses it, so it stays unread.
- **Scope.** PAM, LAM, NAM, ANN and LAX go through
  `fixed_income::evaluate_schedule`, and UMP through its own loop. CLM and
  the other types carry `Prf` from the terms but do not react. CEC and CEG
  keep reading the same observations. When they evaluate a covered loan,
  its exposure at the trigger time is unchanged: the `CE`'s accrual equals
  the projected accrual (`credit_enhancement::covered_contract_value`).

**Evidence.**
- *Testbeds.* No testbed sets a non-`PF` `contractPerformance`, a grace or
  delinquency period or a non-performing date. Only CEC and CEG observe
  credit events. The reading is therefore a design decision, not a
  testbed-attested one.
- *Snapshot.* The behaviour snapshot is byte-identical once the two new
  state fields are stripped from its `Debug` output. The testbed counts are
  unchanged: CEC and CEG stay green, including their covered-loan
  exposures.
- *Techspec.* The techspec attests the `Prf` state, the `t^CE` rule and
  the zero-payoff `AD` transition.
- *Reference.* The actus-core mirror cited at the top could not be reached
  for this entry.
- *Choice of reading.* Reading 1 was rejected: it gives consumers no
  default-driven cash-flow change. Reading 2 was rejected because it
  reverses the v1.0 removal of `D(Prf)` and keeps accruing interest on a
  defaulted loan.
- *Tests.* `crates/actus-engine/tests/credit_performance.rs` pins:
  - the exposure at default for all six types, under both role signs;
  - unchanged `DL` and `DQ` payoffs;
  - the cure, the escalation, the cancelled escalation and the escalation
    from the terms;
  - the same-time order at an `IP` and at the maturity;
  - the ignored observations and the initial default.

  The unit tests in `performance.rs` pin the change list itself.

---

## SI-016: Scaling (`SC`) across PAM, LAM, NAM and ANN

**Section.**
- PAM schedule `SC` row (techspec l. 833–837):
  `t^SC = S(SCANX, SCCL, T^MD)` unless `SCEF = '000'`; LAM, NAM and ANN
  repeat it ("Same as PAM").
- PAM states table (l. 865–869): `Nsc(t0) = SCIXSD` if `SCEF = [x]N[x]`,
  `Isc(t0) = SCIXSD` if `SCEF = I[x][x]`, otherwise 1.
- PAM `SC` row (l. 1011–1029): `Nsc⁺ = (O(SCMO, t) − SCIED) / SCIED`, the
  same for `Isc`, in the directions `SCEF` names.
- NAM `PR` row (l. 1570–1576): `POF = Nsc (Prnxt − Ipac − Y·Ipnr·Ipcb)`,
  `Nt⁺ = Nt⁻ − (Prnxt − Ipac⁺)`. ANN reuses it.

**Question.** The engines scaled inconsistently. LAM, LAX and NAM (#66)
scheduled `SC`, started from the `SCNT`/`SCIP` terms and re-fixed to
`O(SCMO, t) / SCCDD`. PAM and ANN scheduled no `SC` at all. PAM also
started its multipliers from `SCCDD`, an index level, so a PAM with
`SCEF = IN0` and `SCCDD = 100` paid a hundred times its interest. NAM and
ANN lowered the notional by the scaled redemption. Open points:
- the techspec spells the `SC` update as a relative change but starts the
  states from an index level, and the dictionary has no `SCIXSD`;
- whether the NAM notional falls by the scaled or the unscaled amount.

**Chosen.**
- **Schedule.** PAM and ANN schedule the `SC` series like LAM and NAM:
  `S(SCANX, SCCL, MD)` without the maturity element, only when `SCEF`
  scales the notional or the interest.
- **Initial multipliers.** Every type starts from `SCNT` and `SCIP`
  (default 1). `SCCDD` is the reference index, not a multiplier.
- **Update.** `SC` accrues the period interest into `IPAC` and sets the
  named multipliers to `O(SCMO, t) / SCCDD`, the ratio lam25 and lam26 pin.
  The techspec's `(O − SCIED) / SCIED` is the same ratio minus one, which
  no fixture follows.
- **NAM and ANN `PR`.** The net redemption `Prnxt − Ipac⁺` is capped at the
  outstanding notional and lowers `Nt` unscaled, as `STF_PR_NAM` states;
  only the payoff carries `Nsc`. LAM already worked this way.

**Evidence.**
- *Testbeds.* Only lam25 and lam26 scale, and both stay green. No PAM,
  NAM or ANN testbed sets `scalingEffect`.
- *Snapshot.* Unchanged except that four zero `PR` payoffs of ann13 now
  print as `0` instead of `0.00000000000000000000000000` (the capped net
  redemption is multiplied by `Nsc = 1`). The values are equal.
- *Differential gate.* The scaling slice of the corpus (#10) compares all
  four types against the oracle's independent `SC` transition.
- *Tests.* `crates/actus-engine/tests/scaling.rs` pins the series for all
  four types, the PAM payoffs and initial multipliers, and the unscaled
  NAM/ANN notional reduction.

---

## SI-017: A schedule element calculated at the maturity belongs to `MD`

**Section.** LAM schedule `PR` row (techspec l. 1042–1045) and the `SC`
and `IPCB` rows: `S(s, CL, T^MD)`, which ends with `T^MD`; Business Day
Shift Convention (l. 474–497): under `SC*` conventions "calculation of the
event happens after the shift".

**Question.** The `PR`, `SC` and `IPCB` series end at the maturity, and
the maturity element itself is calculated by `MD`, not as a separate
redemption or fixing. Under `SCF`/`SCMF`, a cyclic roll that falls on a
non-business day can shift onto the maturity date: its emission and its
calculation time are then the maturity, though its unshifted date is not.
Is it still a separate event?

**Readings.**
1. Identify the maturity element by its unshifted date: the shifted roll
   stays a `PR` (or `SC`, `IPCB`) at the maturity, before `MD`.
2. Identify it by its calculation time: a roll calculated at the maturity
   is the maturity element, and `MD` calculates it.

**Chosen.** Reading 2, which the engines implement
(`fixed_income::fixing_schedule`). An element whose calculation time is the
maturity is dropped, so `MD` redeems what the roll would have redeemed.
Under `CS*` conventions the calculation stays on the unshifted date, so the
roll stays a separate event even when its emission shifts onto the
maturity. The `IP` series is not affected: it keeps its maturity element
(nam14, ann01). The `RR` series also ends before the maturity: neither the
reference nor the testbeds emit an `RR` at the maturity, so its terminal
element is not part of the series.

**Evidence.** No testbed shifts a roll onto its maturity. The progressed
slice of the differential corpus (#10) is the first to: in
`corpus-progressed-0253-lam` the 2033-01-29 (Saturday) redemption shifts
under `SCF` onto the 2033-01-31 maturity. The oracle implements reading 2
independently, from the calculation times it already derives.

---

## SI-018: Progressed contracts start from the terms as at the status date

**Section.** PAM states table (techspec l. 844–874): `Nt(t0) = sgn NT`
and `Ipnr(t0) = IPNR` unless `IED > t0`; `Ipac(t0)` is `IPAC` when
carried, else `Y(t⁻, t0) Nt(t0) Ipnr(t0)` with `t⁻` the last `IP` schedule
time before `t0`. LAM states table (l. 1080–1116): `Ipcb(t0)` is
`sgn NT` under `NT`, else `sgn IPCBA`; `Prnxt(t0) = PRNXT`.

**Question.** A contract whose `IED` precedes its status date is already
running at `t0`. The techspec gives the states at `t0` but not what
happens to the schedule elements before it, and the corpus excluded such
contracts until #10. Open points:
- which events before `t0` apply;
- which base the accrued interest at `t0` accrues on for the amortizers;
- where the fixed reset `RRF` falls.

**Chosen** (the engines' reading since #60, recorded here).
- **States at `t0`.** `Nt = sgn NT`, `Ipnr = IPNR`, `Prnxt` from the terms
  (role-signed for NAM and ANN, as at `IED`; the ANN annuity when `PRNXT`
  is absent, from the attribute values at `t0`), `Ipcb` as at `IED`, the
  scaling multipliers from `SCNT`/`SCIP`. `Ipac` is the carried `IPAC`,
  role-signed (SI-004), else the accrual on `Ipcb` since the last `IP`
  schedule calculation time before `t0`, else zero.
- **History.** Every schedule element calculated before `t0` is skipped,
  `IED` included: the terms already hold its effect. An element calculated
  at or after `t0` applies, and it is reported when it is also emitted at or
  after `t0`.
- **`RRF`.** The fixed reset is the first rate reset calculated after `t0`
  (the techspec `t^RRY = inf t > SD`); earlier resets are history.

**Evidence.**
- *Testbeds.* pam13, lam18, lam21 and ann23 start after their `IED` and
  pass.
- *Differential gate.* The progressed slice of the corpus (#10) moves the
  status date into the contract life on 384 PAM, LAM, NAM and ANN cases,
  half of them with a carried `IPAC`, and the oracle derives the states at
  `t0` independently from the states tables.

---

## SI-019: The `AA`, `30E360ISDA` and `28E336` day counts

**Section.** Year Fraction Convention (techspec l. 520–531) defines only the
interface `Y(s, t, DCC)`. The dictionary `dayCountConvention` describes the
conventions in one line each: `AA` "actual number of days per month and per
year", `30E360ISDA` "30 days per month and 360 days per year … (ISDA
method)", `28E336` "28 days per month and 336 days per year".

**Question.** The formulas are left to the market definitions. Open points:
- which actual/actual variant `AA` is;
- which day-of-month adjustments `30E360ISDA` applies. ISDA 2006 4.16(h)
  sets a day that is the last day of its month to 30 on both ends, except
  a February month end that is the termination date;
- how `28E336` treats days 29 to 31.

**Readings.**
1. `30E360ISDA` adjusts only February month ends (the engine's former
   reading). A 31st start then stays 31: Jan 31 to Feb 28 counts 29 days.
2. The ISDA rule: any month end counts as 30 on both ends.

**Chosen.**
- **`AA`** is actual/actual ISDA: the period is cut at each January 1, and
  every piece counts its actual days over the length of its own year (366
  in a leap year, else 365).
- **`30E360ISDA`** is reading 2. A date that is the last day of its month
  counts as day 30, on both ends and in every month. The termination-date
  exception is not applied: `Y(s, t)` carries no termination date, and the
  engines call it with the period ends only.
- **`28E336`** caps the day of month at 28 on both ends and counts
  `((y2 − y1)·12 + m2 − m1)·28 + d2 − d1` days over 336.

**Evidence.**
- *Testbeds.* `AA` is attested by pam03, pam13, lam19, lam20 and ann27,
  which all pass. No testbed uses `30E360ISDA` or `28E336`.
- *Differential gate.* The day count slice of the corpus (#10) exposed
  reading 1: `corpus-dcc-0040-pam` pays 29 days of interest from a
  2033-01-31 rate reset to the 2033-02-28 interest payment, where the
  oracle's independent ISDA rule counts 30. The engine now implements
  reading 2. The snapshot and the testbed counts are unchanged.
- *Tests.* `daycount::tests::thirty_e_360_isda_counts_a_31st_start_as_day_30`
  pins the rule. `tests/differential_features.rs` gates all three
  conventions against the oracle.

---

## SI-020: The `NTIED` and `NTL` interest calculation bases

**Section.** LAM states table `Ipcb` row (techspec l. 1113–1115); LAM
functions table: `IED` (l. 1123–1133), `PR` (l. 1134–1144), `PP`
(l. 1154–1164), `IPCI` (l. 1205–1216) and `IPCB` (l. 1219–1227) rows; LAM
schedule `IPCB` row (l. 1063–1067); NAM and ANN repeat them. Dictionary
`interestCalculationBase`: `NT` "notional outstanding", `NTIED` "notional
value at initial exchange", `NTL` "lagged notional outstanding".

**Question.** The techspec re-fixes `Ipcb` to the notional at `PR`, `PP`
and `IPCI` only under `NT`, and keeps it at `sgn IPCBA` otherwise. Under
that reading `NTIED` and `NTL` behave the same between `IPCB` fixings.
Open points:
- whether `NTIED` follows the redemptions;
- what an absent `IPCBA` means;
- what an `IPCB` fixing sets the base to.

**Chosen** (the engines' fixture-pinned reading, recorded here).
- **`NT`.** `Ipcb` is the notional: it is re-fixed at `IED`, `PR`, `PP` and
  `IPCI`.
- **`NTIED`.** `Ipcb` starts at `sgn IPCBA` (the notional when `IPCBA` is
  absent) and is re-fixed to the notional at every `PR` and `PP`, but not at
  `IPCI`.
- **`NTL`.** `Ipcb` starts at `sgn IPCBA` (the notional when absent) and
  changes only at the `IPCB` fixings, where it becomes the notional
  (`Ipcb⁺ = Nt⁻`). The fixings form `S(IPCBANX, IPCBCL, MD)` without the
  maturity element (SI-017).
- **ANN.** The annuity amount function grows the accrued interest on the
  notional, whichever base accrues the interest.
- **PAM** has no base: it accrues on the notional.

**Evidence.**
- *Testbeds.* lam18 (`NTIED`) expects the base to follow the redemptions,
  which the techspec `PR` row does not do. lam16, lam17 and nam15 (`NTL`)
  pin the lagged fixings. All pass.
- *Differential gate.* The interest calculation base slice of the corpus
  (#10) compares 384 LAM, NAM and ANN cases, including the `IPCB` state,
  against the oracle's independent reading of the rows above.

---

## SI-021: Fees (`FP`, `Feac`) in PAM, LAM, NAM, ANN and LAX

**Section.**
- PAM schedule `FP` row (techspec l. 796–800):
  `t^FP = S(s, FECL, T^MD)` with `s = FEANX`, else `IED + FECL`; undefined
  when `FER` is undefined or 0. LAM, NAM, ANN and LAX repeat it ("Same as
  PAM").
- PAM states table `Feac` row (l. 858–861): 0 without `FER`, else `FEAC`,
  else `Y(t^FP−, t0) Nt FER` (`FEB = 'N'`), else
  `Y(t^FP−, t0) / Y(t^FP−, t^FP+) FER`.
- The `Feac` line of every state transition (for example `PP`,
  l. 903–913): `Feac⁺ = Feac⁻ + Y(Sd⁻, t) Nt⁻ FER` if `FEB = 'N'`, else
  `Y(t^FP−, t) / Y(t^FP−, t^FP+) sgn FER`, with
  `t^FP− = sup t ∈ t^FP | t < t0` and `t^FP+ = inf t ∈ t^FP | t > t0`.
- PAM `FP` row (l. 931–940): the payoff is `sgn FER` (`'A'`) or
  `FER Y(Sd⁻, t) Nt⁻ + Feac⁻` (`'N'`); `Ipac` accrues and `Feac⁺ = 0`.
- `MD` pays `Nsc Nt + Isc Ipac + Feac` and zeroes `Feac`; `TD` zeroes it
  (l. 896–902, 953–961).
- The schedule function (l. 396–400): `S(s, ∅, T) = (s, T)`.
- Dictionary `feeBasis` has no default.

**Question.** The fixed-income engines read no fee term: they scheduled no
`FP` and never accrued `Feac` (only CEG charged fees, SI-010). Implementing
the rows leaves these points open:
- the `t^FP−`/`t^FP+` lines are written relative to `t0`, not to the event
  time `t`;
- what `t^FP−` is before the first `FP`, and what `Feac` becomes after the
  last one (no `t^FP+`);
- whether `t^FP−` includes an `FP` at the event time itself (an `IP` or
  `PR` on the same date follows the `FP`, sequence 2);
- the sign of a carried `FEAC` (an unsigned attribute) and of the `t0`
  formula for `FEB = A`, which omits `sgn`;
- the meaning of an absent `FEB`;
- the accrual base of the amortizers, whose interest accrues on `Ipcb`;
- whether anything accrues before `IED`, and whether the maturity element
  belongs to the `FP` series.

**Chosen.**
- **Schedule.** `FP` is `S(FEANX, FECL, MD)`, anchored at `IED + FECL`
  without `FEANX`, `(FEANX, MD)` without `FECL`, and undefined without
  either or when `FER` is absent or 0. The maturity element is kept: it
  pays before `MD` (sequence 2 < 19), so `MD` adds a `Feac` of zero unless
  the series is undefined. Elements before `IED` or after `MD` are dropped.
- **`t0` is `t`.** The accrual lines are read with the event time `t` in
  place of `t0`: anchored at `t0` the `FEB = A` share would freeze at its
  status-date value.
- **Fee period.** `t^FP−` is the last `FP` applied (else `IED`), so an event
  on an `FP` date after the `FP` sees a zero share; `t^FP+` is the first
  `FP` strictly after `t`. Without a next `FP`, or on a zero-length period,
  `Feac` keeps its value.
- **Signs.** `Feac` is role-signed throughout: a carried `FEAC` enters as
  `sgn FEAC`, as the engines carry `IPAC` (nam04), and the `FEB = A` share
  carries `sgn` at `t0` as in the transitions. `FEB = N` is signed through
  `Nt`.
- **Basis.** An absent `FEB` reads as `N`, the rate reading CEG already
  uses. Under `A` the first transition after `IED` replaces a carried
  `FEAC` with the share.
- **Accrual base.** `Nt`, for every type, as every row states, also when
  `Ipcb` accrues the interest.
- **Before `IED`.** Nothing accrues at or before `IED` (the `IED` row has
  no `Feac` line); `Feac` keeps its initial value until then.
- **Progressed contracts.** Without `FEAC`, `Feac(t0)` is the accrual
  since the last `FP` before `t0`, else since `IED`.
- **One place.** The shared fixed-income loop initialises and accrues
  `Feac` before every transition (`fixed_income::Fees`); each engine's `FP`
  arm only pays and resets it. `PRD` leaves the fee out of the price, as
  its row does.

**Evidence.**
- *Testbeds.* No PAM, LAM, NAM, ANN or LAX case sets a fee term (only CEG
  does), so every testbed is unaffected; the report stays at 276/277.
- *Snapshot.* Unchanged: no snapshot case of these types carries fees.
- *Tests.* `crates/actus-engine/tests/fees.rs` hand-computes the series,
  both bases, the role signs, a carried `FEAC`, the `MD` and `TD` rows and
  progressed contracts across all five types.
- *Differential gate.* The fee slice of the corpus (#10) compares 384 PAM,
  LAM, NAM and ANN cases, `Feac` included, against the oracle's independent
  reading of the rows above.

---

## SI-022: Schedule construction: the last stub, the fixed reset and the end of capitalization

**Section.** Schedule function (techspec section 3.1, `S(s, c, T)` and its
stub rule); PAM schedule `RR`, `RRF` and `IPCI` rows, repeated by LAM, NAM,
ANN and LAX; CLM `RR` "Same as PAM".

**Question.** Three details of the schedule rows are open:
- the section 3.1 stub rule says that, for a short last stub, "`t_n` is
  removed from the schedule". Read literally on the terminal date, it
  removes `T` itself and ends the contract before `MD`;
- which reset applies `RRNXT` as the fixed reset `RRF` (techspec
  `t^RRY = inf t > SD`), and what a reset anchor without a reset cycle
  produces;
- where the `IPCI` series ends when `IPCED` precedes the interest anchor.

**Chosen.**
- **Stubs.** The stub rule applies to the last cyclic roll. The schedule end
  `T` always terminates the schedule: a long stub (`0`) drops the last roll
  before `T`, a short stub (`1`) keeps it.
- **`RRF`.** With `RRNXT` set, the first rate reset point after the status
  date is a fixed reset `RRF` applying `RRNXT`; the remaining points are
  variable resets `RR` observing the market object with multiplier and
  spread. For the amortizers the reset points roll on the rate reset cycle
  as for PAM. A progressed contract skips earlier resets (SI-018).
- **Anchor only.** A reset anchor without a reset cycle is a single reset
  point, `S(s, ∅, T) = (s, T)` without the terminal element.
- **End of capitalization.** When `IPCED` precedes the interest anchor, the
  `IPCI` series is `IPCED` alone: the contract capitalizes once, at `IPCED`,
  and the `IP` series runs from the anchor.

**Evidence.**
- *Testbeds.* lam09 (long stub) and lam19 (short stub) pin the stub rule;
  lam14 (the first testbed exercise of `RRF` in LAM) and nam13 pin the fixed
  reset; clm15 pins the anchor-only reset series; lam22, nam19 and ann14
  capitalize at `IPCED` alone.
- *Differential gate.* The oracle (`crates/actus-conformance/src/oracle.rs`)
  implements the same readings independently, and the corpus draws both
  stubs on every cycle.

---

## SI-023: Business day shifts: calculation time versus emission time

**Section.** Business Day Shift Convention (techspec section 3.4,
l. 474–497): under `SC*` conventions "calculation of the event happens
after the shift"; under `CS*` conventions it happens on the unshifted date.

**Question.** The rule is stated once, for the schedule. Open points:
- whether it applies to every event kind, `IPCI` included;
- which date a rate observation reads under `SC*`;
- where the CLM terminal events calculate.

**Chosen.**
- **Uniform rule.** Every series, `IPCI` included, emits at the shifted date.
  `SC*` conventions calculate on the shifted date; `CS*` conventions
  calculate payoffs and accrual anchors on the unshifted date. The `IP`/
  `IPCI` schedule deduplication compares calculation times, so it holds
  under both families.
- **Rate observation.** A reset under `SC*` calculates on the shifted date
  but observes the market object at the unshifted roll date.
- **CLM terminal pair.** The terminal `IP`/`MD` pair of CLM calculates on
  the business-day-adjusted maturity and emits at the raw maturity date.
- **Maturity.** A roll whose calculation time is the maturity belongs to
  `MD` (SI-017).

**Evidence.**
- *Testbeds.* pam06 to pam11 pin the `CS*`/`SC*` split. clm10 pins the
  observation date (a reset calculated Friday 2015-08-14 from the Sunday
  roll 2015-08-16, with the value observed for 2015-08-16) and the terminal
  pair (accrual ends Friday 2015-09-18, events dated Sunday 2015-09-20).
- *Differential gate.* The corpus draws `NOS`, `SCF`, `SCMF`, `CSF`,
  `CSMF`, `SCP` and `SCMP` on the `NC` and `MF` calendars. The oracle
  applies the rule to every event kind; the uniform `IPCI` reading is what
  section 3.4 says, and the engine follows it.

---

## SI-024: Same-timestamp order and the accrual anchor

**Section.** Event sequence (dictionary `sequence`, `EventType::priority`);
the `Sd` line of every state transition; ANN `PRF` row.

**Question.** Several events can share a timestamp. Open points:
- which rate a same-date `IP` and `RR` pair accrues with;
- whether a `PR` accrues before the same-date `IP` pays;
- where the ANN principal fixing `PRF` (dictionary sequence 5) falls
  against a same-date rate reset.

**Chosen.**
- **Accrual anchor.** Every state transition accrues up to its calculation
  time and advances `Sd` to it. A same-date `IP` (sequence 8) before `RR`
  therefore accrues with the pre-reset rate, and the reset applies to the
  next period.
- **`PR` before `IP`.** Every transition accrues `Y · Ipnr · Ipcb` into
  `Ipac` first, `PR` included, although the techspec LAM `PR` row omits the
  accrual line. The `PR` post-state holds the period accrual, which the
  same-date `IP` then pays.
- **`PRF` after `RR`.** The ANN fixing sorts after the same-date `RR`/`RRF`
  (`event::sequence_rank`), so the recalculated payment uses the rate the
  reset has just set. This deviates from the dictionary sequence 5; every
  other kind keeps its dictionary rank (OPTNS, FUTUR and BCS also keep the
  dictionary rank of `XD`, SI-008, SI-030).

**Evidence.** pam21 to pam24 pin the pre-reset accrual. lam01 pins the `PR`
accrual (its `PR` post-state holds the accrual its `IP` pays). ann15 and
ann16 pin the `PRF` order: the fixing recalculates `PRNXT` from the reset
rate. The oracle implements the same order.

---

## SI-025: Events that apply but are not reported: before `IED`, around `PRD` and after `TD`

**Section.** PAM schedule and functions, `IED`, `PRD` and `TD` rows; LAM,
NAM, ANN and LAX "Same as PAM"; SWAPS parent `PRD`/`TD`.

**Question.** The techspec defines the events but not which of them a
consumer sees. Open points:
- a business day shift can move the emission of an anchor-date element
  before `IED` while its calculation stays on the schedule date;
- whether the events before a purchase, or at its date before `PRD` in the
  sequence, mutate the state;
- what `PRD` does with the accrued interest it pays into the price;
- what `TD` resets.

**Chosen.**
- **Before `IED`.** Events emitted before the initial exchange date mutate
  the state but are not reported, in every type of the fixed-income family.
- **Purchase.** Events before `PRD`, and at its date before it in the
  sequence, apply but are not reported; only `PRD` is. `PRD` pays the
  accrued interest as part of the price (SI-001) and keeps it in `Ipac`.
- **Termination.** `TD` zeroes `Nt`, `Ipac` and `Ipcb` and keeps `Ipnr`;
  nothing after it is reported. The techspec `TD` row also resets `Ipnr`,
  which the reference implementation does not do.
- **SWAPS.** A parent `PRD`/`TD` is an observation window around the leg
  streams: leg events before `PRD` or after `TD` are not observed, and the
  parent event is emitted once with the role-signed price and a zeroed
  state (SI-036).

**Evidence.** ann09 keeps the 2012-12-31 fixing out of the stream while its
effect on the state remains. lam02 applies the `PR`/`IP` at the purchase
date (the post-purchase `NT` reflects the redemption) and reports only
`PRD`. lam18 and lam21 keep the accrual in `IPAC` after `PRD`. pam12 and
pam20 hide the events before their purchase and keep `IPNR` after `TD`. swaps09 and swaps10 pin the parent window.

---

## SI-026: Maturity inference and the default redemption amount (LAM, NAM, ANN)

**Section.** LAM states table `Md` and `Prnxt` rows; NAM states table `Md`;
ANN states table `Md` ("Same as NAM") and `Prnxt`.

**Question.** Without `MD`, the techspec infers the maturity from a
year-fraction count formula, and without `PRNXT` it derives the LAM
payment. The reference implementation counts schedule elements instead.
The ANN `Prnxt(t0)` formula is left as a `todo` in the techspec.

**Chosen.**
- **LAM.** Maturity is the `ceil(NT / PRNXT)`-th element of the redemption
  schedule, the date the notional is fully redeemed. A missing `PRNXT`
  defaults to `NT` divided by the number of redemption schedule elements,
  the maturity element included.
- **NAM.** `n = ceil(NT / (PRNXT − NT · Y(t⁻, t⁻ + PRCL) · IPNR))`
  redemption periods amortize the notional: the denominator is the net
  principal portion of the first period payment, with the contract day
  count and the terms rate. Maturity is the `n`-th element of the
  redemption schedule (the anchor counts as the first), the anchor rolled
  `n − 1` times.
- **ANN.** With `MD` and the amortization date `AD` absent, the LAM element
  count `n = ceil(NT / PRNXT)` applies and maturity is the shifted `n`-th
  element of the redemption schedule. With `AD` set, the annuity is
  dimensioned to amortize at `AD` and the events are cut at `MD`; with
  `MD < AD` the contract matures early, paying the remaining notional as a
  balloon. Without `MD`, `AD` is the maturity. A missing `PRNXT` is the
  annuity amount (SI-029).
- **LAX** infers its maturity from the array schedule (SI-006).

**Evidence.** lam01 and lam05 pin the LAM maturity, lam27 and lam29 to lam31
the `PRNXT` default; the techspec's year-fraction formula diverges from them.
nam15 (2013-12-01) and nam19 (2014-08-01) pin the NAM count. ann11
(2013-09-01) and ann28 (2013-09-02, the `SCF` shift of the Saturday roll)
pin the ANN count: the NAM net count is indistinguishable on the fixtures,
but the shifted date needs the redemption schedule's own times. ann12 pins
the `AD` balloon. The corpus always carries `MD` and `PRNXT`, so the
differential gate does not cover inference.

---

## SI-027: The principal redemption and maturity rows of the amortizers

**Section.** LAM functions table `PR` row; NAM functions table `PR` and
`IPCI` rows (ANN reuses the NAM `PR` row); PAM `MD` row, repeated by LAM,
NAM and ANN.

**Question.** Open points:
- whether a LAM redemption can exceed the remaining notional;
- how the NAM net redemption `Prnxt − Ipac` signs under `RPL`, whether it is
  capped, and whether `Prnxt` is recalculated after a negative redemption
  or a capitalization;
- the shape of the `MD` payoff, which `docs/actus.md` section 7.1 prints as
  `Nsc − N + Isc Ipac + Feac`.

**Chosen.**
- **LAM `PR`.** `PRNXT` stays constant; the redemption is capped at `|Nt|`,
  so once the notional is exhausted the next `PR` pays zero. The payoff
  carries `Nsc`; the redemption itself is unscaled. LAM reports `PRNXT` in
  its unsigned attribute form; NAM and ANN report the role-signed state.
- **NAM and ANN `PR`.** The states carry the role sign (`Prnxt = sgn PRNXT`,
  `Ipac` accrued on the signed base), so an `RPL` contract mirrors its
  `RPA` twin. The payoff is `Nsc · (Prnxt − Ipac⁺)` and
  `Nt⁺ = Nt⁻ − (Prnxt − Ipac⁺)`, the net redemption capped at the
  outstanding notional (`common::apply_principal_redemption`). A negative
  net redemption grows the notional. `Prnxt` is never recalculated by `PR`
  or `IPCI` (ANN recalculates only at `PRF`, SI-029).
- **NAM `IPCI`.** As LAM: `Nt += Ipac`, `Ipac` resets, and under `NT` the
  base re-fixes to the capitalized notional. `PRNXT` stays the terms amount.
- **NAM initial accrual.** A carried `IPAC` is role-signed (SI-004); without
  one, an interest anchor before `IED` pre-accrues on the signed notional.
- **`MD`.** `Nsc · Nt + Isc · Ipac + Feac` over the signed notional state,
  as the LaTeX techspec writes it; the `docs/actus.md` print is a typo.

**Evidence.**
- lam25 pays a zero redemption once the notional is fully redeemed, and
  lam26 keeps paying the unscaled `PRNXT` with a scaled payoff while
  notional remains.
- nam02 and nam04 pin the role mirror. nam17 pays negative redemptions
  while the notional grows. nam19 and nam22 keep `PRNXT + IPAC` at the
  terms amount across the capitalization (nam19 capitalizes 236.46 into
  `NT = 5236.46`). ann13 pins the cap; no NAM fixture reaches it.
- The `MD` shape is what every testbed and the oracle implement.

---

## SI-028: The `IP` series next to the `IPCI` capitalization

**Section.** PAM schedule `IP` and `IPCI` rows (techspec section 7.1); NAM
and ANN schedule `IP` row, `(u, v)` with `v = S(PRANX, PRCL, MD)`.

**Question.** The techspec builds the PAM `IP` series from `IPED`-anchored
rolls, and the NAM/ANN `IP` series as `(u, v)` over the redemption schedule.
The official fixtures pin different machinery: nam19 emits no `IP` during
the capitalization phase, and ann01 pays interest exactly at the redemption
dates plus maturity.

**Readings.**
1. The techspec rows as written.
2. The fixture-pinned machinery: the `IP` series runs from the interest
   anchor `IPANX` to the maturity, keeps its maturity element (it pays the
   final accrual before `MD`), and the `IPCI` calculation dates are removed
   from it.

**Chosen.** Reading 2, in the engine and the oracle alike.

**Unpinned shape.** Where reading 2 places an `IPCI` date on a redemption
date (the corpus NAM shape: `IPANX = PRANX`, `IPCED` two cycles past the
anchor; no official fixture has it), the `PR` netting of `Ipac` and the
`IPCI` capitalization of the same accrual both apply. Reading 1 would pay an
`IP` at every redemption date and leave `IPCI` a no-op there. The testbeds
do not decide it.

**Evidence.**
- *Testbeds.* nam19 and ann01 as above; nam14, nam22 and ann14 pay the
  final accrual through the maturity `IP`.
- *Differential gate.* PAM capitalization cases anchor the interest
  schedule on a day of month at most 28, so `IPCED` is an exact roll of the
  interest cycle under either end-of-month convention and the two readings
  coincide for PAM. The NAM shape above is gated with both sides on
  reading 2.

---

## SI-029: The ANN annuity amount and the `PRF` fixings

**Section.** Annuity Amount Function (techspec, `A(s, T, n, a, r)`); ANN
states table (`Prnxt(t0)` is a `todo`); ANN schedule `PRF` row and the
`PRF`/`RR` functions rows.

**Question.** The annuity function is defined, but the states table does
not say how `Prnxt(t0)` uses it, which accrued term enters, which rate is
used when resets are scheduled, and when `PRF` fixings exist.

**Chosen.**
- **Amount.** At a recalculation time `s`, `PRNXT = NT(s) / Σ_i Q(u_i)⁻¹`
  over the remaining `PR` elements `u_1..u_m` after `s` (schedule
  `S(PRANX, PRCL, T*)`, `T* = AD` when set, else `MD`), with
  `Q(u_i) = Π_{j<i} (1 + r · Y(u_j, u_{j+1}))`. The chain starts one full
  cycle before `u_1` (floored at `IED`), so the first payment is discounted
  by one period of growth. The accrued-interest term is zero because the
  same-date `IP` pays the interest portion separately. The oracle computes
  the algebraically equivalent `A = (n + a) / (1 + Σ_{k<m} 1/G_k)`,
  `G_k = Π_{j≤k} g_j`, as the reference does, with the numerator
  `|NT + IPAC + grown|`, `grown` the accrual of the live state to the next
  redemption.
- **Rate.** The rate in effect at `s`, after the same-date `RR`/`RRF`
  (SI-024), applied flat to every remaining period: future resets are not
  anticipated.
- **Fixings.** `PRF` exists only when `PRNXT` is absent: one fixing one day
  before the first redemption emission, plus one at every rate reset date.
  With the attribute present the payment stays constant. A fixing before
  `IED` mutates the state without being reported (SI-025) and resolves
  `PRNXT` from the attribute notional and rate without growth; a fixing
  before `PRD` is suppressed like any earlier event. `PRF` pays zero and
  accrues like any other event.
- **Other rows.** `IED`, `IP`, `IPCI`, `IPCB`, `RR`, `RRF`, `SC`, `FP`,
  `PRD`, `TD` and `MD` follow the NAM/LAM rows, and `PR` the NAM row
  (SI-027).

**Evidence.**
- *Testbeds.* The closed form matches all 20 `PRNXT`-less fixtures: ann01
  fixes 434.866594118346; ann09's zero-length first period leaves the
  leading weight at 1 (400.071084163282); ann15 fixes 472.772962 at 8 % on
  2013-02-28 although the April reset is already scheduled. ann23 pins the
  first fixing (2013-01-31), ann15 and ann16 the fixings at resets, ann24
  and ann25 the re-dimensioning at each reset, ann09 the unreported fixing
  before `IED`, ann18 the suppression before `PRD`.
- *Differential gate.* About 40 % of the corpus ANN cases omit `PRNXT`, so
  the oracle's independent annuity function is gated through the `PRF`
  series. The `AD` balloon stays covered by ann12 only.
- *Property.* `crates/actus-engine/tests/properties.rs` checks
  `ann::annuity_amount` against the equal-period closed form.

---

## SI-030: BCS, a preview reading of the boundary controlled switch

**Status.** Preview, tier C: no techspec section, no testbed, no
independently read reference implementation. The behaviour is a reading
of the dictionary alone and may change when the standard defines the type.

**Missing spec.** The techspec (`vendor/actus/techspecs/actus-techspecs.tex`)
has no BCS section: no schedule, states or functions tables. The dictionary
v1.4 does define the type:
- Taxonomy `boundaryControlledSwitch`: "a derivative contract with
  subcontract legs which can be activated (knocked in) or extinguished
  (knocked out) when the underlying asset price reaches a specified
  value … with a single boundary". Coverage: single-boundary knock-in and
  knock-out barrier options, and bonus contracts.
- Terms (group "Boundary"): `boundaryValue` (BV), `boundaryDirection` (BDR:
  `INCR` triggers when the observed value is `>=` BV, `DECR` when it is
  `<=` BV), `boundaryEffect` (BEF: `INFIL`, `INSEL` knock a leg in, `OUT`
  knocks the active leg out; "monitoring of the boundary stops"),
  `boundaryLegInitiallyActive` (BLIA: `FIL`, `SEL`, `Null`, default "no
  active subcontract"), and the monitoring schedule `BMANX`, `BMCL`, `BMED`.
  The BCS matrix makes them applicable together with `marketObjectCode`,
  `contractStructure`, `purchaseDate`, `terminationDate` and `maturityDate`.
- Events: `BDM` (boundaryMonitor, "compare asset price with boundary
  value", sequence 22) and `BDC` (boundary, "underlying asset price crossed
  boundary", sequence 23).
- States: `boundaryLeg1ActiveFlag`, `boundaryLeg2ActiveFlag`,
  `boundaryCrossedFlag` (version history v1.4 items 2 to 5).

**Readings considered.**
1. *Crossing test.* (a) A level test at each monitoring time, as the BDR
   allowed-value descriptions state. (b) A motion test, a crossing between
   two consecutive observations from the other side. (a) is chosen: it is
   what the dictionary text says, and (b) needs an observation the
   contract does not carry before the first monitoring time.
2. *Missing observation.* (a) An error, as OPTNS raises for a missing
   underlying. (b) No crossing. (b) is chosen, as CEC and CEG treat an
   unobserved credit event: an unobserved boundary cannot be proven
   crossed. The step function of `RiskFactorProvider::index` applies, so
   an earlier observation still counts.
3. *Events at the crossing time.* A leg event at the crossing time goes
   (a) to the leg active before the crossing, or (b) to the one after it.
   (a) is chosen because every leg event type has a lower sequence number
   than `BDC` (23), so at that instant the leg's event happens before the
   boundary is crossed.
4. *Role sign.* (a) Override the leg roles, as SWAPS does, or (b) evaluate
   each leg under its own role and multiply by the parent sign. (b) is
   chosen: BCS legs are any contract type (options, bonds), and the
   dictionary gives no leg-role mapping for BCS.

**Chosen.** `crates/actus-engine/src/bcs.rs`:
- **Legs.** `FIL`/`SEL` references by role, else by array order. The second
  leg is optional unless the boundary terms activate it. Each leg runs
  through its own engine (every non-composed type) under its own role.
- **Monitoring.** `BDM` on `S(BMANX, BMCL, BMED)` (the end date included,
  business-day shifted), capped by `TD` and `MD`. The first crossing emits
  a `BDC` at that time and stops monitoring.
- **Switch.** BLIA's leg is active up to and including the crossing time,
  BEF's leg after it (`OUT`: none). The stream carries each leg's events
  while it is active; payoff, notional and accrued interest are multiplied
  by the parent role sign (`BUY` `+1`, `SEL` `-1`).
- **Window.** `PRD` pays `-sgn · PPRD` and hides earlier events (monitoring
  before the purchase still decides which leg the buyer acquires); `TD`
  pays `sgn · PTD` and hides later events; `MD` hides later events and
  closes with a zero payoff. `PRD`, `TD` and `MD` are optional for the
  engine although the matrix marks `PRD`, `PPRD` and `MD` base-required.
- **Order.** BCS keeps the dictionary rank of `XD` (20) in
  `event::sequence_rank_for`, like OPTNS and FUTUR, so an option leg's
  `MD, XD, STD` order survives the parent sort.
- **Unread.** The states are not added to `ContractState`: the active leg
  and the crossing are visible as the `BDC` event. `boundaryCrossedFlag`
  is not in the BCS matrix and is not modelled. `quantity`,
  `deliverySettlement` and `settlementPeriod` are applicable but unread.

**Evidence.**
- Dictionary text and version history as cited above.
- *Reference.* actus-core's `BoundaryControlledSwitch` was not read: the
  mirror cited at the top is actus-core 1.0.1, which predates v1.4. As far
  as it is known, it monitors the underlying, knocks child contracts in or
  out at a crossing and evaluates them as child contracts, which this
  reading follows; the dictionary event names `BDM`/`BDC` are used.
- *Tests.* Nine hand-computed unit tests in `bcs.rs`: no crossing, a step-up
  switch, knock-out, knock-in from no leg, the seller role with a
  purchase window, termination, the step function and missing
  observations, and the error paths. Seeds:
  `crates/actus-testgen/seeds/bcs.json` (including a knock-in call over an
  OPTNS leg).

## SI-031: CDSWP, a preview reading of the credit default swap

**Status.** Preview, tier C (see SI-030).

**Missing spec.** The taxonomy entry (`creditDefaultSwap`, family
"Combined", status "Implemented": "a payment is triggered if one or more
of the underlying counterparties defaults") is all the standard defines.
The techspec has no CDSWP section, the applicability matrix has no CDSWP
column (the generated tables are empty) and no dictionary term mentions
the type.

**Readings considered.**
1. *No engine*, recording a decision to defer. Rejected by the v0.3
   decision to implement the three remaining types.
2. *Protection leg only*: CEG with the swap's roles. Rejected: a CDS
   without its premium is a guarantee, which CEG already is.
3. *CEG protection plus a premium leg paid by the buyer.* Chosen: the
   smallest reading that is a CDS, built entirely from existing terms and
   the CEG machinery.

**Chosen.** `crates/actus-engine/src/cdswp.rs`:
- **Reference entities.** The covered references of `contractStructure`,
  read as CEG reads them (`ceg::covered_contracts`: `COVE`-tagged, else
  embedded `CNT`; `CID` references name a contract by identifier).
- **Protection.** `CECV · exposure`, with the exposure the swap's own
  `notionalPrincipal` when set, else the covered aggregate per
  `guaranteedExposure` (`ceg::exposure`, SI-010). `CECV` (default 1) is
  where a recovery convention goes (0.6 for a 40 % recovery). The first
  qualifying credit event (`credit_enhancement::credit_event_trigger`:
  covered identifier, performance equal to `CETC`, default `DF`, at or
  before maturity) emits `XD` (zero payoff, the signed protection as
  state) and `STD` at the event plus `settlementPeriod`, paying
  `sgn · (protection − accrued premium)`. The swap then terminates.
- **Premium.** The CEG fee schedule (`FEANX`, `FECL`, `FER`, `FEB`) is the
  premium. Each `FP` pays `−sgn · premium`: the protection buyer pays.
  This deliberately differs from CEG, whose testbed pays the fee to the
  `BUY` side. Premiums after the credit event are dropped; the premium
  accrued since the last premium date (`ceg::accrued_fee`) is netted into
  the settlement, as a CDS settles the accrued premium on default.
- **Without a credit event** the premiums run to maturity (`MD`, else the
  latest covered maturity) and a zero-payoff `MD` closes. `PRD` after the
  status date pays `−sgn · PPRD` (an upfront payment).
- **Roles.** `BUY` (protection buyer) `+1`, `SEL` (seller) `−1`.

**Evidence.** Taxonomy text only; the CEG reading (SI-010) is reused
unchanged. Nine hand-computed unit tests in `cdswp.rs` (premiums, default
net of the accrued premium, seller mirror, coverage, reference-entity
exposure, settlement delay, non-qualifying events, upfront payment,
errors) and the seeds `crates/actus-testgen/seeds/cdswp.json`.

## SI-032: MAR, a preview reading of margining

**Status.** Preview, tier C (see SI-030).

**Missing spec.** The taxonomy entry (`margining`, family "Credit
Enhancement": "traces the value changes and the different margin
categories like initial and variation margin"; coverage "margin contracts
as applied in central depositories for any underlying or portfolio") and
the event `MR` (marginCall, "scheduled margin call", sequence 15) are all
the standard defines. There is no techspec section, no applicability
column and no margining term.

**Readings considered.**
1. *Which value.* (a) The covered contracts' own cash-flow states (CEG
   `NO`/`NI`). (b) Their observed market values, as CEC values `MV`
   exposures and covering collateral. (b) is chosen: the taxonomy says
   MAR "traces the value changes", and margins follow market value.
2. *Which schedule.* No margining cycle term exists. Candidates: the fee
   cycle (`FEANX`/`FECL`), the optionality cycle (`OPANX`/`OPCL`) and the
   boundary monitoring cycle (`BMANX`/`BMCL`/`BMED`). The boundary terms
   are chosen: they are the only dictionary terms whose description is a
   periodic check of an observed market value ("how often the system
   checks … the market value of the underlying asset"); fees and
   optionality carry other meanings in other types.
3. *Which threshold.* `boundaryValue`, for the same reason, read as the
   minimum transfer amount; the alternative was no threshold at all.
4. *Which margin categories.* Initial margin as an independent amount
   (`notionalPrincipal` at `initialExchangeDate`), variation margin as the
   scaled change of value. Credit events and close-out are left to CEC and
   CEG, which already model them, to keep the reading small.

**Chosen.** `crates/actus-engine/src/mar.rs`:
- **Covered value.** `V(t) = Σ obs(rf, MOC_i, t)` over the covered
  references (`COVE`, else all): an embedded contract's
  `marketObjectCode`, or a `MOC` reference's code. A date with any value
  unobserved is skipped (as in SI-030).
- **Schedule.** `S(BMANX, BMCL, BMED)`, with `BMED` defaulting to and capped
  at the maturity (`maturityDate`, else the latest covered maturity);
  dates after the status date only.
- **Initial margin.** `MR` paying `sgn · NT` at `IED` (default `BMANX`). At
  or before the status date it is history: the balance starts at `NT`.
- **Variation margin.** The reference value starts at
  `marketValueObserved`, else at the first valuation. A call is
  `VM = CECV · (V(t) − V_ref)`. When `|VM| ≥ |BV|` and `VM ≠ 0`, `MR` pays
  `sgn · VM` and the reference resets to `V(t)`; below it nothing moves and
  moves accumulate. Calls are two-way.
- **Maturity.** `MD` returns the balance: `−sgn · balance`.
- **States and roles.** Every event's notional is the signed collateral
  balance. The secured party (`RPA`, `+1`) receives margin as the covered
  value rises; the poster (`RPL`, `−1`) mirrors it.

**Evidence.** Taxonomy and event dictionary text only. Eight hand-computed
unit tests in `mar.rs` (variation margin past the minimum transfer, the
poster mirror, the first-valuation reference with coverage, initial margin
as history, several covered values with the covered maturity, the
margining end date, missing terms, invalid references) and the seeds
`crates/actus-testgen/seeds/mar.json`.

## SI-033: Preview applicability tables for CDSWP and MAR

**Missing spec.** The applicability matrix has no CDSWP or MAR column, so
the generated `applicability::tables` are empty for both: every attribute
would be "not applicable", and no CDSWP or MAR terms could validate.

**Readings considered.** (a) Leave the tables empty and skip validation
for the two types. (b) Add the columns to the generated tables through a
codegen extension, like the event types of SI-005. (c) Keep the generated
tables as the dictionary's truth and add hand-written preview tables next
to them. (c) is chosen: (b) would make the generated code claim a
dictionary matrix that does not exist, and (a) would let the validator
accept any attribute.

**Chosen.** `crates/actus-model/src/interpreted.rs`: `interpreted::tables`
returns the generated table for every type except CDSWP and MAR, whose
tables list exactly the attributes their engines read (SI-031, SI-032)
plus the administrative identifiers. The required sets are what the
engines need to evaluate (`contractRole`, `contractStructure`,
`statusDate`, and for MAR the margining anchor and cycle). The WASM
validator (`dto::validate_terms`), the WASM forms (`specs::param_specs`)
and the Explorer use these tables; the applicability metadata and the
Explorer's matrix still show the dictionary, where both columns are
empty. BCS needs no preview table: the dictionary matrix covers it. No
new event type was needed: `BDM`, `BDC` and `MR` are in the v1.4 event
dictionary.

**Evidence.** `interpreted.rs` tests check that every other type keeps its
generated table and that the preview tables only list dictionary terms,
sorted, with required ⊆ applicable. `specs.rs` checks that the default
terms of all three types validate and evaluate to a non-empty stream.

---

## SI-034: CLM, call money: the observation window, resets and the call settlement

**Section.** CLM schedule, states and functions (techspec section 7.6 and the
LaTeX section "CLM: Call Money"); `RR` "Same as PAM".

**Question.** The CLM rows leave open:
- whether events at exactly the status date are observed, and what state a
  progressed contract starts from;
- what the `XD` post-state and the final `IP` carry when settlement lies
  `XDN` after the notice.

**Chosen.**
- **Schedule.** The `IPCI` series unrolls from `IPANX` (else `IED`) while
  the rolled date stays strictly before the terminal date (with the
  cycle's stub, SI-048). A single `IP` at
  the terminal date pays the residual accrual before `MD` repays the
  capitalized notional. The terminal date is `MD` when set; otherwise one
  observed `XD` (exercise notice) ends the rolling schedule and the
  settlement `STD` follows `XDN` later.
- **Window.** Events at or before the status date are not observed,
  including events at exactly `t0`. A progressed contract starts from the
  raw terms states (`sgn · NT`, `IPNR`, role-signed `IPAC`) without a
  progression accrual, unlike the loan family (SI-018), so dropped schedule
  points leave no trace.
- **Resets.** The `RR` series mirrors PAM (from `RRANX`, else `IED`; long
  last stub with the terminal element removed; anchor alone without a
  cycle, SI-022). Shifts follow SI-023.
- **Call settlement.** At a call the stream is `XD` (payoff 0), then the
  final `IP` and `STD` (principal repayment) at the settlement date. The
  accrual is frozen at the notice date; nothing accrues across the notice
  window. When notice and settlement share the date, the `XD` post-state
  carries the frozen accrual in `IPAC`. When settlement lies `XDN` later,
  the `XD` post-state reports `IPAC = 0` and the `IP` payoff carries the
  frozen accrual plus the pre-notice `IPAC`. `XD` sorts just before `IP`
  (`event::sequence_rank`, SI-008).

**Evidence.** `actus-tests-clm.json`, 15/15: clm01 drops the `IED`/`IPCI` at
`IED == t0` and clm04 the `IPCI` at `t0`; clm03 and clm04 start from the raw
terms states; clm15 has a single reset; clm10 pins the shifts; clm13 and
clm14 settle on the notice date; clm07 and clm08 settle `XDN` later.

---

## SI-035: CEC, collateral: exposure, exercise and settlement

**Section.** CEC states and functions (techspec section "CEC: Credit
Enhancement Collateral", `docs/actus.md` §7.18), attribute
`guaranteedExposure` (`CEGE`).

**Question.** The states table aggregates the covered exposure `n_i`, scales
it by the coverage `CECV` and caps it by the collateral value
`v_j = obs(rf, MOC_j, t)`. It leaves open where the cap applies, how the
covered contracts' roles combine with the parent's, and what a CEC without
a qualifying credit event emits.

**Chosen.**
- **References.** Covered contracts are the `COVE` references, the
  collateral the `COVI` references (a `COM` position with a market object
  code, for example). The per-contract exposure is `Nt` for `NO`,
  `Nt + Ipac` for `NI`, and the covered contract's own market value
  observation for `MV`.
- **Trigger.** An observed `CE` whose contract identifier names a covered
  contract, whose performance equals `creditEventTypeCovered` (default
  `DF`), at or before the CEC maturity (`MD`, else the latest covered
  maturity). Matching is shared with CEG (SI-010).
- **`XD`.** At the credit event time, zero payoff,
  `Nt = sgn · CECV · Σ n_i`, not capped by the collateral.
- **`STD`.** Pays `sgn · min(Σ v_j, Nt)`, capped by the collateral value,
  and zeroes the notional. It falls at the credit event time plus
  `settlementPeriod` (default `P0D`), business-day shifted.
- **No trigger.** A single zero-payoff `MD` at the maturity.
- **Roles.** Covered contracts are evaluated under their own roles; the
  parent sign (`SEL` `−1`, else `+1`, SI-003) applies after aggregation.

**Evidence.** `actus-tests-cec.json`, 15/15: collateral15 reports
`Nt = 3.5M` against a 100k collateral observation on `XD` and pays the 100k
on `STD`; collateral13 settles a Sunday (2020-09-20, `MF`/`CSF`) on Monday
2020-09-21; collateral01, 03, 04, 05, 07 and 12 emit only `MD` (no event,
an uncovered contract, an event after the covered maturity, another
performance state); collateral08 and 09 (`SEL`) report the negative of the
positive covered exposure.

---

## SI-036: SWAPS and composed SWPPV: leg roles, settlement modes and the parent window

**Section.** Contract Composition (techspec section 4), Child Contract
Observer (section 6, `U_ev`), SWAPS (section 7.13, the aggregate events
`z_m^τ`) and SWPPV (section 7.12) with Example 14; dictionary Table 1.

**Question.** The techspec composes the legs through the child observer but
leaves open which role each leg runs under, when congruent leg events merge
and what the merged states carry.

**Chosen.**
- **Legs.** The `FIL` and `SEL` references of `contractStructure`, matched
  by role, else by array order. Each leg runs through its own engine with
  the parent role propagated: `RFL` (and an unset role, `+1`) runs the first
  leg as `RPA` and the second as `RPL`; `PFL` (`−1`) flips them
  (Example 14: a `PFL` parent runs the first leg as `RPL`).
- **SWAPS `DS = D`** (cash, pay as you go): leg events pass through
  unmerged; congruent events (same time and type) stay separate rows, each
  with its leg's post-event state.
- **SWAPS `DS = S`** (single settlement): congruent events merge into one
  aggregate event. The payoff and the notional are the sums over the legs;
  `Ipnr` and `Ipac` collapse to the parent's own, unset and hence zero,
  values.
- **Composed SWPPV** always merges congruent events (net settlement, paper
  §7.12): congruent `IED`/`MD` legs net to zero for equal notionals, and the
  net `IP` is `R(CNTRL) · NT · (IPNR_fixed − IPNR_float) · Y`. The degenerate
  mode without `contractStructure` is SI-009.
- **Window.** The parent `PRD`/`TD` (SI-025).

**Evidence.** `actus-tests-swaps.json`: swaps01 to swaps10 (`D`), swaps11
(`S`), swaps09 and swaps10 (parent `PRD`/`TD`). The SWPPV testbed uses the
degenerate mode only (SI-009); the composed SWPPV is pinned by the unit
tests in `swppv.rs`, including the no-principal-exchange invariant.

---

## SI-037: Default cycle anchors (`IED + cycle`)

**Section.**
- PAM schedule rows `IP`, `IPCI`, `RR`, `RRF`, `SC` and `FP` (techspec
  l. 796–837): `s = XXANX`, else `IED + XXCL`; undefined only when both
  are undefined (`RR`/`RRF`: `IED + RRCL` whenever `RRANX` is undefined).
  The `IP` row starts at `IPCED` when it is set.
- LAM schedule rows `PR` and `IPCB` (l. 1041–1067), the `t^-` rules of the
  LAM `Md` and `Prnxt` states (l. 1083–1110) and the NAM `IP`/`Md` rows
  (l. 1506–1540): `IED + PRCL`, `IED + IPCBCL`, `IED + IPCL`. NAM, ANN and
  LAX repeat them ("Same as PAM/LAM").
- CLM, UMP and SWPPV (l. 1777–1783, 1859–1865, 2122–2143): `IPANX`, else
  `IED + IPCL`; `RRANX`, else `IED + RRCL`. CEG `FP` (l. 2551–2556):
  `FEANX`, else `PRD + FECL`.
- The PAM `PP` row defaults `OPANX` to `IED + OPCL` the same way.

**Question.** The engines applied only some of these defaults. PAM, LAM,
NAM, ANN and LAX defaulted `FEANX` alone: a PAM with `IPCL` but no `IPANX`
scheduled no `IP` and lost its interest, and the amortizers failed with
"missing required attribute: cycleAnchorDateOfPrincipalRedemption". UMP and
the degenerate SWPPV rolled from `IED` instead of `IED + cycle`, the
degenerate SWPPV ignored an `RRCL` without `RRANX` (it reset on the
interest dates), and CEG paid no fee without `FEANX`. Open points: what
`IED + cycle` means for a month-end `IED`, and whether a type's own
section or the fixtures win where they differ.

**Chosen.**
- **One rule.** An unset anchor whose cycle is set reads as the first roll
  `IED + cycle` under the contract's end-of-month convention (the shared
  `anchor_or_default`, as for `FEANX` in SI-021). The series then rolls
  from that date like an explicit anchor: from an `IED` of 31 January 2016
  under `EOMC = SD` a monthly series runs 29 February, 29 March, ...
- **Fixed-income family.** PAM, LAM, NAM, ANN and LAX write the defaults
  into `IPANX`, `PRANX`, `RRANX`, `SCANX` and `IPCBANX` before they
  evaluate, so every schedule row, the maturity inference (SI-026), the
  `Prnxt` default and the progressed `Ipac` (SI-018) read the same start.
  A progressed contract (`IED + cycle < SD`) keeps its schedule.
- **Own sections.** UMP (`IPCI`, `RR`) and the degenerate SWPPV (`IP`,
  `RR`) default to `IED + cycle`; CEG and CDSWP default `FEANX` to
  `PRD + FECL` when `PRD` is set, and pay no fee without `FEANX` and `PRD`.
- **CLM keeps `IED`.** The CLM `IPCI` series still starts at `IED`: the
  official clm12 reports an `IPCI` on its `IED`, which `IED + IPCL` would
  drop. The later elements coincide for the day-based cycles of the
  testbed.
- **Not applied.** `OPANX`: the engines schedule no optionality, so
  prepayments enter only as observed events (SI-012). A default that
  falls at or after maturity reads like an explicit anchor there
  (SI-038).
- **Validation.** The dictionary marks none of these anchors as required
  for the types that default them, so the applicability tables
  (`actus_model::interpreted`) and the WASM validator need no change.

**Evidence.** The techspec rows above. No official PAM, LAM,
NAM, ANN, UMP, SWPPV or CEG case omits an anchor whose cycle is set; the CLM
cases omit `IPANX` (clm01 to clm07, clm12) and `RRANX` (clm05). The snapshot
of every testbed case is byte-identical before and after. The engine tests
in `tests/default_anchors.rs` and the eighth differential slice
(`Feature::DefaultAnchors`) pin the defaults against the independent
oracle.

---

## SI-038: An anchor at or past the schedule end

**Section.** Schedule (techspec section 3.1, l. 392–436):
`S(s, c, T) = (s = t_1, ..., t_n = T)` for `s < T`, with `T` part of the
schedule (`B = T`, the default); `S(s, ∅, T) = (s, T)`. The rows
`S(s, XXCL, T^MD)` of PAM, LAM, NAM and ANN (and the rows that repeat them)
take `T` as the maturity, so their last element is the maturity.

**Question.** The definition leaves `s ≥ T` open. The engines returned the
single element `s`, so an anchor past maturity (explicit, or the default
`IED + cycle` of SI-037 with a cycle longer than the contract) reported an
`IP`, `PR`, `RR`, `SC`, `IPCB` or `FP` after `MD`. A PAM with a yearly
interest cycle and eight months to maturity paid its interest nowhere:
`IP` came after `MD` with payoff 0. CLM, STK and UMP series rolled the same
way, and CEG accrued a fee backwards from an anchor past maturity.

**Readings.**
1. `S(s, c, T) = ()` when `s > T`: no element, and the period interest
   folds into the `MD` payoff (`Isc · Ipac`).
2. `S(s, c, T) = (T)` when `s ≥ T`: the schedule end alone. `T` stays the
   last element of every schedule, so a row that keeps its maturity
   element (`IP`, `FP`) still pays at `MD`, and a row that drops it (`PR`,
   `RR`, `SC`, `IPCB`) schedules nothing.

**Chosen.** Reading 2, in `schedule::generate_schedule`, so every caller
inherits it. It already holds for `s = T`, and for the `IPCI` series the
fixtures pin it (an `IPCED` at or before `IPANX` leaves `IPCED` alone:
lam22, nam19, ann14, SI-022). The cash flows of both readings are equal.
- **Array schedules (LAX).** A segment shorter than its cycle is its
  anchor alone, as before; an anchor past the schedule end contributes
  nothing.
- **Open series** (`rolls_before`: CLM, UMP, STK): an anchor past the end
  yields no element.
- **CEG fees.** The single `MD` element accrues nothing (zero-length
  period).

**Evidence.** No official case places an anchor past its schedule end: the
snapshot of every testbed case is byte-identical, and the report stays at
276/277 contracts and 4267/4267 events. The engine tests in
`tests/default_anchors.rs` cover PAM, LAM, NAM, ANN, LAX (scalar and array),
CLM and the degenerate SWPPV; `ceg.rs` covers the fee. The default-anchor
differential slice places anchors at or past maturity on a third of its
cases, and the oracle implements reading 2 on its own.

---

## SI-040: CSH reports no analysis date before the status date

**Section.** CSH schedule (`AD` "Same as PAM", a custom input) and
functions table; "t0-Time" (techspec l. 302–305: events are derived for
`t > t0`, not for `s < t0`).

**Question.** The CSH engine replayed every observed `AD`, also those
before the status date. The loan family drops replayed events before
`t0` and keeps one at `t0` (SI-012: "replayed events pass the same status
date … filters as scheduled slots").

**Readings.**
1. Report every observed analysis date.
2. Drop those before `t0`; keep one at `t0`, as the loan family does.
3. Drop those at or before `t0` (the strict `t > t0` of the techspec).

**Chosen.** Reading 2. An analysis at the status date values the contract
as at its own terms, which is what the loan family reports there; one
before it describes a state the terms cannot derive.

**Evidence.** No testbed observes an `AD` before the status date (csh01 to
csh04 stay 4/4). The CSH sibling oracle
(`actus_conformance::sibling_oracle::csh`) implements reading 2 and its
corpus slice draws analysis dates before, at and after `t0`; 101 of its
384 cases disagreed with the engine before the fix
(`csh::tests::analysis_dates_before_the_status_date_are_not_reported`).

---

## SI-041: The purchase window of SWPPV and SWAPS

**Section.** SWPPV and SWAPS `PRD` rows (techspec l. 2186, l. 2283); event
sequence (l. 373; `PRD` is sequence 14, after `IP` 8 and `RR` 12).

**Question.** SWPPV and SWAPS report nothing before a purchase. At the
purchase timestamp itself, SWPPV reported every event and SWAPS every leg
event, so an interest payment due on the purchase date reached the buyer.
The loan family reports at the purchase date only `PRD` and the events that
follow it in the sequence (#28; the fixed-income oracle's `reported`).

**Readings.**
1. Report every event at the purchase time.
2. Report only `PRD` and the events ranked after it, as the loan family
   does: an `IP` (sequence 8) or `RR` (12) at the purchase time happens
   before the purchase and settles with the seller.

**Chosen.** Reading 2, for both types. The events before `PRD` still
apply to the states (SWPPV accrues through them).

**Evidence.** No testbed places a purchase on an interest date (swppv12 to
swppv14 and swaps09 purchase at `23:59:59`, between interest dates; all
stay green). The SWPPV and SWAPS sibling oracle slices draw a third of
their purchases on interest dates; the engine tests
`swppv::tests::events_at_the_purchase_time_before_prd_are_not_reported`
and `swaps::tests::leg_events_at_the_purchase_time_before_prd_are_not_observed`
pin the reading.

---

## SI-042: SWAPS single settlement merges `IED`, `IP`, `PR` and `MD` only

**Section.** SWAPS schedule, `k` row (techspec l. 2240–2262): congruent
events `x_t^k`, `y_s^l` merge into `z_tau^m` for `m = k = l ∈ {IED, IP,
PR}`; SWAPS functions table, `z_tau^m` row.

**Question.** Under `DS = S` the engine merged every pair of congruent leg
events: also same-day rate resets (`RR`, `RRF`), capitalizations (`IPCI`)
and annuity fixings (`PRF`), reporting the merged reset with the parent's
zero rate instead of either leg's new rate.

**Readings.**
1. Merge every congruent pair.
2. Merge only the techspec's `IED`, `IP` and `PR`.
3. Reading 2 plus the maturity `MD`.

**Chosen.** Reading 3. The fixed-income legs report their final principal
redemption as `MD` (the techspec's `PR` at maturity in older releases), and
swaps11 expects the two legs' `MD` merged (`-200` with a zero notional).
Every other congruent event stays a leg event with its leg's state. SWPPV's
composed mode shares the merge.

**Evidence.** swaps11 (the only `DS = S` case, fixed legs) stays green. The
SWAPS sibling oracle slice draws floating, capitalizing and annuity legs
under `DS = S` and exposed the merged resets, `RRF` and `IPCI` events
(`swaps::tests::single_settlement_keeps_congruent_resets_apart`).

---

## SI-043: The SWPPV interest element at `IED` is no event, shifted or not

**Section.** SWPPV schedule, `IP`, `IP(fix)` and `IP(var)` rows (techspec
l. 2121–2135): `S(s, IPCL, Md)` with `s = IPANX`; section 3.4 business day
shift.

**Question.** With `IPANX = IED` the first schedule element is the initial
exchange itself. SI-009 drops it (no interest has accrued; swppv12 expects
no `IP` at `IED`). When `IED` falls on a non-business day, an `SC*`
convention shifts the element and calculates it after the shift. The engine
then saw a calculation time after `IED` and emitted an interest payment for
the days between the exchange and the next business day.

**Readings.**
1. Keep the shifted element as an interest event when its calculation time
   follows `IED`.
2. Identify schedule elements by their unshifted dates (as the engine's
   `stub_series_unshifted` does for the `IP`/`IPCI` deduplication): the
   element at `IED` opens the first period and is never an event.

**Chosen.** Reading 2, also for the reset series (an element is in the
contract life by its unshifted date). The first interest period then
accrues from `IED` to the next element without a split.

**Evidence.** No testbed has a non-business-day `IED` with a shift
convention. The SWPPV sibling oracle slice has 12 such cases
(`swppv::tests::the_shifted_initial_exchange_element_is_no_interest_event`).

---

## SI-044: OPTNS and FUTUR terminate at `TD`

**Section.** OPTNS schedule (`TD` "Same as PAM") and functions
(`POF_TD = X · PTD`, `STF_TD` as STK; techspec l. 2395–2475); FUTUR
(`TD` "Same as PAM", `POF_TD` as OPTNS).

**Question.** Both techspec schedules have a `TD` event, but the engine
ignored `terminationDate`: a sold option still reported its maturity,
exercise and settlement. Two details are open:
- the sign of the payoff: the techspec row is unsigned (`PTD`), as the
  OPTNS `PRD` row is (`(−1) · PPRD`), which the testbed signs (SI-008); the
  FXOUT and SWPPV testbeds pay an unsigned `TD` (SI-009), the STK testbed a
  signed one (SI-007);
- which events a termination ends.

**Readings.**
1. Keep ignoring `TD`.
2. Pay the unsigned `PTD`, as FXOUT and SWPPV do.
3. Pay `sgn · PTD`, as the OPTNS/FUTUR `PRD` is signed (SI-008).

**Chosen.** Reading 3. `TD` pays `sgn · PTD`, reports the terminated
status, and ends the contract: events after it in time and dictionary
sequence (`MD`, `XD`, `STD` at the same time rank after `TD`) are not
reported, so a termination before the exercise settles nothing.

**Evidence.** No OPTNS or FUTUR testbed case sets `terminationDate`. The
OPTNS and FUTUR sibling oracle slices hold 61 and 65 terminations
(`optns::tests::a_termination_sells_the_option_and_ends_the_stream`). The
same slices found two plain bugs, fixed without a reading: a collar (`CP`)
put its leg at `OPS1` instead of `OPS2` (techspec OPTNS `XD` row), and a
zero settlement period in months or years (`P0M`) added one period.

---

## SI-045: CAPFL strikes come from the CAPFL terms only

**Section.** CAPFL schedule (techspec l. 2323–2340): the underlying is
evaluated "once without `RRLC`, `RRLF` defined and once with the attributes
defined", the second with `RRLC = RRLC` and `RRLF = RRLF` of the CAPFL.

**Question.** The engine took each strike from the CAPFL terms, else from
the underlying's own `lifeCap`/`lifeFloor`. A cap-only CAPFL on an
underlying that carries its own floor then also floored the capped run,
paying the floor's difference although the contract is a pure cap.

**Readings.**
1. Complete each missing strike from the underlying.
2. Set both strikes from the CAPFL terms, an unset one staying undefined.

**Chosen.** Reading 2, as the schedule row states. When the CAPFL sets
neither strike, which the techspec leaves meaningless, the engine still
uses the underlying's own pair (the previous behaviour), and without any
strike it reports an invalid transition.

**Evidence.** The four CAPFL testbed underlyings carry no strikes. The
CAPFL sibling oracle slice gives a quarter of its underlyings strikes of
their own; 11 of 384 cases disagreed before the fix
(`capfl::tests::the_underlying_strikes_do_not_complete_a_one_sided_parent`).

---

## SI-046: A LAX cycle array of another length repeats its first cycle

**Section.** LAX schedule (techspec l. 1278–1320, the `PR`, `PI`, `RR` and
`RRF` rows): `C = ARPRCL` if `|ARPRCL| = |ARPRANX|`, else `c_k = ARPRCL_1`
for every `k`.

**Question.** SI-006 left this open: the engine reused the *last* cycle for
the anchors beyond the cycle array, the techspec the *first* for every
segment. The `IP` row (`S~(ARIPANX, ARIPCL, Md)`) states no rule.

**Readings.**
1. Reuse the last cycle for the remaining anchors (the previous engine).
2. Apply the first cycle to every segment, as the techspec rows state.

**Chosen.** Reading 2, for the principal, interest and rate arrays alike
(`schedule::array_series`), and in the maturity inference.

**Evidence.** No LAX testbed case has arrays of different lengths. The LAX
sibling oracle slice gives a fifth of its arrays a single cycle or one
cycle fewer than anchors; 13 of 384 cases disagreed before the fix
(`schedule::tests::array_series_repeats_the_first_cycle_when_the_lengths_differ`,
`lax::tests::a_shorter_cycle_array_repeats_its_first_cycle`).

---

## SI-047: A LAX array schedule ends at its schedule end

**Section.** Array schedule (techspec section 3.2, `S~(s, c, T)`); LAX
schedule and states (`Md` row).

**Question.** An inner segment `S(s_i, c_i, s_{i+1} - c_i)` knows nothing
of `T`: with `Md` before the next anchor, its elements run past the
maturity. The engine kept them and left only the positionally last element
unshifted, so (a) a segment element at an inferred `Md` was shifted off it
and reported as a `PR` redeeming everything before an `MD` paying nothing,
and (b) a last anchor before `T` (no cycle array) or an inner element that
happened to end the list was not shifted.

**Readings.**
1. Keep the inner segments whole; leave the last element unshifted.
2. End the array schedule at `T`: drop the elements past it, leave `T`
   itself unshifted (it is the maturity, as in `S(s, c, T)`), and shift
   every other element under the business day convention.

**Chosen.** Reading 2. An element at `Md` belongs to `MD`, as the
maturity element of a LAM schedule does (SI-017). The segment end
`s_{i+1} - c_i` applies the end-of-month convention like a roll: under
`EOM` a month end of a month shorter than 31 days steps back to a month
end (the engine's `cycle_back`, kept).

**Evidence.** No LAX testbed case shifts (all use `SCF` on business days
or no convention). 7 of 384 LAX sibling oracle cases disagreed before
the fix (`schedule::tests::array_series_ends_at_its_schedule_end`).

---

## SI-048: CLM: the unshifted `IED`, the `IPCI` stub and the fixed first reset

**Section.** CLM schedule (techspec section "CLM: Call Money": `IED`, `RR`
and `RRF` "Same as PAM", `IPCI` `S(s, IPCL, Md)`); PAM schedule and
`RRF` row; schedule function `S` (section 3.1).

**Question.** SI-034 settled the CLM window and the call. The sibling
oracle slice found three CLM behaviours that differ from PAM, which the
CLM rows refer to:
- the engine shifted `IED` under a business day convention, which PAM
  does not (`IED` is a single date, not a schedule);
- the `IPCI` series rolled strictly before the terminal date without the
  stub correction of `S`, so a long last stub (`L0`) kept the overshot
  roll;
- with `RRNXT` set, every reset after `t0` became an `RRF` at `RRNXT`,
  where PAM fixes only the first.

**Readings.**
1. Keep the CLM behaviours as CLM-specific readings.
2. Follow PAM and the schedule function: `IED` unshifted and nothing
   reported before it (a preceding convention can move the `IPCI` at the
   `IED` anchor before the exchange); `IPCI` with its stub; only the first
   reset after `t0` fixed.

**Chosen.** Reading 2: the techspec defines none of these for CLM itself.
No testbed case is affected (no CLM case shifts its `IED`, uses a long
stub or sets `RRNXT`).

**Evidence.** The CLM sibling oracle slice: 48, 72 and 26 of 384 cases
disagreed before each fix
(`clm::tests::the_initial_exchange_is_not_shifted`,
`nothing_is_reported_before_the_initial_exchange`,
`a_long_stub_capitalization_series_extends_its_last_period`,
`only_the_first_reset_after_the_status_date_is_fixed`).

---

## SI-049: UMP: the fixed first reset and the end of month convention

**Section.** UMP schedule (techspec section "UMP: Undefined Maturity
Profile": `IPCI` `S(s, IPCL, Md)`, `RR` and `RRF` "Same as PAM"); PAM
`RRF` row; schedule function `S` (section 3.1); dictionary applicability
(`endOfMonthConvention` applies to UMP).

**Question.** SI-010 settled the UMP window, the capitalization and the
observed events. The sibling oracle slice found two departures from the
rows UMP refers to:
- the engine rolled both series under `SD` whatever the terms said, so a
  month-end anchor under `EOM` drifted to the 28th or 29th;
- `RRNXT` was ignored: every reset observed the market, where PAM fixes
  the first reset after `t0` at `RRNXT` (`RRF`).

**Readings.**
1. Keep `SD` and market-only resets as UMP simplifications.
2. Follow PAM and `S`: the series honour `endOfMonthConvention`, and the
   first reset after `t0` is an `RRF` at `RRNXT`.

**Chosen.** Reading 2: the techspec defers both rows to PAM. No testbed
case is affected (no UMP case sets `EOM` or `RRNXT`).

**Not settled.** The dictionary also applies `businessDayConvention` and
`calendar` to UMP; the engine does not shift UMP dates and the oracle slice
excludes conventions other than `NOS`.

**Evidence.** The UMP sibling oracle slice: 13 and 43 of 384 cases
disagreed before each fix
(`ump::tests::a_month_end_series_follows_the_end_of_month_convention`,
`the_first_reset_takes_the_next_reset_rate`).

---

## SI-050: CEG: the fee accrual of a nominal fee

**Section.** CEG schedule `FP` row and functions `FP`, `XD` and `STD`
(techspec section "CEG: Credit Enhancement Guarantee": the `FP` payoff
`Feac(t-) + Nt(t-) x Y(t-, t) x FER` for `FEB = N`, the `FP` transition
re-aggregating `Nt(t+)`); SI-010 (anchor accrues zero).

**Question.** SI-010 settled the fee series. The sibling oracle slice found
two places where the engine's `FEB = N` fee did not follow it:
- the fee accrued on the notional re-aggregated at the fee date, `Nt(t+)`,
  while the payoff row reads the notional of the period, `Nt(t-)`, and the
  engine's own settlement accrual already used the previous fee date's
  notional; a fee after a covered maturity paid nothing for its period;
- the first element accrued from the unshifted anchor to its shifted
  calculation date, so an anchor on a holiday paid a few days of fee.

**Readings.**
1. Charge each period on the notional at its end (`Nt(t+)`).
2. Charge it on the notional before the fee event (`Nt(t-)`, the notional
   aggregated at the previous fee date), and accrue nothing at the first
   element, shifted or not.

**Chosen.** Reading 2: the techspec payoff reads the pre-event state, the
settlement accrual and the fee agree, and SI-010 makes the anchor accrue
zero. CDSWP premiums, which reuse the CEG fee series (SI-031), follow. No
testbed case is affected (the only CEG fee case, guarantee14, is
`FEB = A`).

**Not settled.** A purchase between two fee dates would re-aggregate
`Nt` under the techspec; the fee keeps the previous fee date's notional,
and the oracle slice never places a fee anchor before the purchase.

**Evidence.** The CEG sibling oracle slice: 50 and 13 of 384 cases
disagreed before each fix
(`ceg::tests::a_nominal_fee_accrues_on_the_notional_of_its_period`,
`a_shifted_fee_anchor_pays_nothing`).

## SI-051: BNDCP, a preview reading of the bond with a call or put option

**Status.** Preview, tier C (see SI-030).

**Missing spec.** The dictionary v1.4 taxonomy lists `convertibleNote`
(acronym `BNDCP`, family Combined, class Asymmetric): "Bonds with a call or
put option. If option is exercised, underlying bond ceases to exist."
Coverage: "Callable and puttable bonds or loans." The entry has no
`status` (every other usable type is `Released` or `Implemented`), its name
("Convertible Note") does not match its description, and there is no
applicability matrix, no BNDCP term, no techspec section and no testbed.
Until this entry the generator skipped it, so `ContractType` had no variant.

**Readings considered.**
1. *Admit the type.* (a) Leave BNDCP out until the standard releases it.
   (b) Admit it as a `Preview` type through an explicit allow-list in the
   generator (`PREVIEW_IDENTIFIERS`). (b) is chosen: callable and puttable
   bonds are common, the description is precise enough to read, and the
   allow-list keeps every other status-less entry out.
2. *Shape.* (a) A flat PAM-like type with its own option terms. (b) A
   wrapper over a bond in `contractStructure`, as BCS, CEG and CDSWP wrap
   theirs. (b) is chosen: "the underlying bond ceases to exist" names a
   separate bond, any fixed-income type can be callable, and no new term is
   needed.
3. *Exercise decision.* (a) Model it: call when the market value exceeds
   the strike (issuer) or put when it falls below (holder). (b) Take it as
   input. (b) is chosen: the decision is a party's choice, the engine is
   pure and has no valuation model, and CLM already takes its call notice
   as an observed `XD`.
4. *Call versus put.* Who exercises does not change the cash flows of the
   holder or the issuer, only who decides. `optionType` is required and
   documents the right; `CP` is rejected because an observed `XD` does not
   say which right was used, and the two may have different strikes.

**Chosen.** `crates/actus-engine/src/bndcp.rs`:
- **Bond.** The `UDL` reference of `contractStructure`, else the first
  entry: a PAM, LAM, LAX, NAM, ANN, PBN, ANX or NAX (the last three since
  SI-052 and SI-053) evaluated by its own engine under its
  own role. Payoff, notional and accrued interest are multiplied by the
  parent role sign (SI-030 reading 4).
- **Terms.** `optionType` (`C`, `P`), `optionExerciseType`, `optionStrike1`
  (the redemption price per unit of outstanding notional, `1` = par, as a
  bond call price of 102 is `1.02`), `optionExerciseEndDate`,
  `exerciseDate`, `settlementPeriod`, and the `PRD`/`TD` window terms
  (`interpreted::BNDCP_*`).
- **Exercise.** The `exerciseDate` term, else the earliest observed `XD`.
  The window is after the bond's `IED`, before its `MD` and not after
  `optionExerciseEndDate`. `E` exercises exactly at `optionExerciseEndDate`
  (then required), `B` on the bond's interest payment dates, `A` at any
  time. An exercise outside the window is an invalid transition.
- **Effect.** The bond's events after `XD` are dropped. `XD` pays nothing
  and carries the bond state with the interest accrued from the bond's last
  event to `XD` (`credit_enhancement::projected_accrued`, the CEG reading of
  the covered accrual). `STD` at `XD` plus `settlementPeriod`, business-day
  shifted (`credit_enhancement::settlement_date`), pays
  `sgn · (OPS1 · Nt + Ipac)` and terminates. Accrued fees are not settled.
- **No exercise.** The stream is exactly the bond's (pinned by
  `bndcp::tests::unexercised_stream_is_the_bond`).
- **Past exercise.** An exercise at or before the status date is a recorded
  fact: the bond's later events are dropped and nothing is reported, and
  the window is not checked (the bond no longer reports its coupon dates).
- **Window.** `PRD` pays `-sgn · PPRD` and hides earlier events; `TD` pays
  `sgn · PTD` and hides later ones (SI-030).
- **Order.** BNDCP keeps the dictionary rank of `XD` (20) in
  `event::sequence_rank_for`, so a call on a coupon date pays the coupon
  first: `IP, XD, STD`.

**Evidence.**
- Dictionary taxonomy entry as cited above.
- *Tests.* Hand-computed unit tests in `bndcp.rs`: the unexercised bond,
  a par call on a coupon date, an American put at 102 mid-period
  (1M x 5% x 60/360 = 8,333.33 accrued, 1,028,333.33 settled five days
  later), the `exerciseDate` term, the issuer side, the window errors, the
  term errors, the purchase and termination window and a past exercise.
  Seeds: `crates/actus-testgen/seeds/bndcp.json`.

## SI-052: PBN, a preview reading of the perpetual bond

**Status.** Preview, tier C (see SI-030).

**Missing spec.** The dictionary v1.4 taxonomy lists `perpetualBonds`
(acronym `PBN`): "Bonds without any maturity date. Interest is paid into
eternity if is not terminated." Coverage: "Consoles, war loans." The entry
has no status, no applicability matrix, no techspec section and no testbed.

**Readings considered.**
1. *Admit the type.* As BNDCP (SI-051 reading 1): the generator's
   `PREVIEW_IDENTIFIERS` allow-list admits it as a `Preview` type.
2. *Shape.* (a) A new engine with its own schedule. (b) A PAM without a
   maturity. (b) is chosen: the description is a PAM whose `MD` never comes,
   and every PAM feature (rate resets, fees, scaling, `PRD`, `TD`) applies.
3. *Schedule end.* An endless schedule cannot be evaluated. (a) Require an
   analysis horizon. (b) Use the open schedule end of UMP: the analysis
   horizon, else the status date plus ten years. (b) is chosen for
   consistency with the other open-ended type.

**Chosen.** `crates/actus-engine/src/pbn.rs`:
- **Terms.** PAM's applicability without `maturityDate`
  (`interpreted::PBN_*`); `cycleOfInterestPayment` is required. A set
  `maturityDate` is rejected.
- **Coupons.** The PAM `IP` series from `IPANX` (default `IED + IPCL`) by
  `IPCL`, to `TD` if set, else to the open schedule end
  (`common::open_schedule_end`). No stub coupon is paid at the end.
- **Evaluation.** The PAM engine runs with a synthetic maturity: the last
  coupon date at or before the end, or with `TD` the first coupon date
  after `TD` (PAM then terminates at `TD` with `PTD` plus accrued interest,
  SI-001). The synthetic `MD` and any event after the end are dropped, so
  no scheduled principal is ever repaid.
- **Composition.** PBN is a bond leg of BNDCP and BNDWR, so a callable
  perpetual is a BNDCP over a PBN.

**Evidence.** Hand-computed unit tests in `pbn.rs` (coupons to a horizon,
a horizon on a coupon date, the ten-year default, `TD` with `PTD` 990,000,
`TD` on a coupon date, the issuer side, rejected terms) and
`bndcp::tests::callable_perpetual_over_a_pbn`. Property
`a_perpetual_bond_repays_no_principal_before_termination`. Seeds:
`crates/actus-testgen/seeds/pbn.json`.

## SI-053: ANX and NAX, preview readings of the exotic annuity and negative amortizer

**Status.** Preview, tier C (see SI-030).

**Missing spec.** The dictionary v1.4 taxonomy lists `exoticAnnuity` (`ANX`,
no status) and `exoticNegativeAmortizer` (`NAX`, status `Planned`):
"Exotic version of ANN [NAM]. However step ups with respect to (i)
Principal, (ii) Interest rates are possible. Highly flexible to match
totally irregular principal payments." Neither has a matrix, a techspec
section or a testbed. LAX is the exotic LAM, with the array schedules.

**Readings considered.**
1. *Admit the types.* The allow-list admits both; for NAX it admits the
   `Planned` status as well as a missing one.
2. *Shape.* The LAX array schedules (`ARPRANX`, `ARPRCL`, `ARPRNXT`,
   `ARINCDEC`, `ARIPANX`, `ARIPCL`, `ARRRANX`, `ARRRCL`, `ARRATE`,
   `ARFIXVAR`) with the redemption row of ANN or NAM in place of LAM's. The
   tables are LAX's (`interpreted::ANX_*`, `NAX_*`).
3. *Maturity.* ANN and NAM infer a missing `MD` from the payment. With
   step-ups that inference has no single answer, so the preview requires
   `maturityDate`.
4. *Annuity recalculation (ANX).* ANN re-dimensions its payment at rate
   resets with a `PRF` event. ANX re-dimensions at the first `PR` of each
   segment and after every rate reset (scalar or array), but emits no
   `PRF` event: the recalculated payment is carried in the `PRNXT` state.

**Chosen.** `crates/actus-engine/src/lax.rs` (`Redemption`,
`evaluate_array`), with thin `anx.rs` and `nax.rs`:
- **`PR`, NAX.** The payment is the segment's `ARPRNXT` (else `PRNXT`),
  never recalculated. The NAM row applies
  (`common::apply_principal_redemption`): the redemption is the payment net
  of accrued interest, so a payment below the interest grows the notional.
- **`PR`, ANX.** The payment is the segment's `ARPRNXT` when given, else the
  annuity `ann::level_payment(|Nt + Ipac|, Ipnr, remaining PR dates and MD)`,
  computed at the segment's first `PR` and after each rate reset, then the
  same NAM row.
- **`PI` (`INC` segments), `IP`, `RR`, `MD`.** LAX's, unchanged. LAX itself
  still runs the `Linear` mode, so its testbed and oracle stay green.

**Evidence.** Hand-computed unit tests in `anx.rs` (a single segment equals
ANN's 23,739.64, a rate step to 8% re-dimensions the payment, `ARPRNXT`
overrides, maturity required) and `nax.rs` (`PRNXT` 5,000 at 10% grows the
notional to 105,000, a payment step-up, required terms). Property
`a_single_segment_exotic_annuity_is_an_annuity`. Seeds:
`crates/actus-testgen/seeds/{anx,nax}.json`.

## SI-054: BNDWR, a preview reading of the bond with warrant

**Status.** Preview, tier C (see SI-030).

**Missing spec.** The dictionary v1.4 taxonomy lists `warrant` (acronym
`BNDWR`): "Bonds with a warrant. If option is exercised, underlying bond
continues to exist." Coverage: "Warrants." No status, matrix, techspec
section or testbed.

**Readings considered.**
1. *Shape.* (a) A flat bond type with option terms. (b) A package of a bond
   and option legs in `contractStructure`, as BCS. (b) is chosen: the bond
   and the warrant are separate contracts (warrants are often detached and
   traded), and each already has an engine.
2. *Quantity.* OPTNS pays per unit (SI-008). A warrant leg is scaled by its
   `quantity`, the number of warrants (default 1), so a package of a
   1,000,000 bond and 1,000 warrants reads naturally.
3. *Delivery.* Exercise into shares (physical delivery) needs a position
   in the underlying; OPTNS rejects `deliverySettlement = D`, and so does
   the warrant leg.

**Chosen.** `crates/actus-engine/src/bndwr.rs`:
- **Legs.** The `FIL` entry is the bond (else the first entry): a PAM, LAM,
  LAX, NAM, ANN, PBN, ANX or NAX. Every `SEL` entry is a warrant (else every
  other entry); at least one is required and each must be an OPTNS.
- **Stream.** The bond's events times the parent role sign, plus each
  warrant's events times the sign and its `quantity`. The warrant's
  exercise does not touch the bond.
- **Window.** `PRD` pays `-sgn · PPRD` and hides earlier events; `TD` pays
  `sgn · PTD` and hides later ones (SI-030, `composition::apply_window`).
- **Order.** BNDWR keeps the dictionary rank of `XD`.

**Evidence.** Hand-computed unit tests in `bndwr.rs` (spot 62 settles
1,000 x 12 = 12,000 while the bond runs on, a worthless warrant, the issuer
side, unmarked legs with two warrants, the purchase window, invalid
structures). Property `a_bond_with_warrant_is_its_bond_plus_scaled_warrants`.
Seeds: `crates/actus-testgen/seeds/bndwr.json`.

## SI-055: CLNTE, a preview reading of the credit-linked note

**Status.** Preview, tier C (see SI-030).

**Missing spec.** The dictionary v1.4 taxonomy lists `creditLinkedNote`
(acronym `CLNTE`, family Combined, class Asymmetric): "A credit linked note
is a security with an embedded CDSWP." No status, matrix, techspec section
or testbed.

**Readings considered.**
1. *Shape.* (a) A flat note type with CDS terms. (b) A note and reference
   entities in `contractStructure`, as BNDCP holds its bond and CDSWP its
   reference entities. (b) is chosen: the note is any fixed-income
   contract, and the credit trigger already exists for CEG, CEC and CDSWP.
2. *Who sells protection.* The holder of a credit-linked note is the
   protection seller: the note's coupon includes the premium, and a credit
   event costs the holder part of the principal. The holder (`RPA`) is `+1`.
3. *Loss.* (a) Settle the CDS separately, as CDSWP does (protection paid
   out, premium accrued). (b) Cut the note and repay the unprotected share.
   (b) is chosen: a funded CDS pays no separate protection; the investor
   simply loses `CECV x Nt`. The accrued coupon is forfeited (the usual
   term sheet; a reading that pays it would add `Ipac`, which `cut_events`
   also offers).

**Chosen.** `crates/actus-engine/src/clnte.rs`:
- **Note.** The `UDL` entry (else the first entry that is not `COVE`): a
  PAM, LAM, LAX, NAM, ANN, PBN, ANX or NAX evaluated by its own engine, its
  stream times the parent role sign.
- **Reference entities.** The `COVE` entries, at least one, matched by their
  contract identifier (`CNT` embedded or `CID`).
- **Trigger.** The earliest observed credit event on a reference entity with
  the `creditEventTypeCovered` performance (default `DF`), after the note's
  `IED` and before its maturity or termination
  (`credit_enhancement::credit_event_trigger`, which now takes the lower
  bound).
- **Effect.** The note's events after the trigger are dropped. `XD` pays
  nothing and carries the note state with the accrued interest; `STD`
  after `settlementPeriod` pays `sgn · (1 − CECV) · Nt`
  (`composition::cut_events`, shared with BNDCP). `CECV` defaults to 1 and
  must lie in [0, 1].
- **Past event.** A credit event at or before the status date drops the
  note's later events and reports nothing, as a past BNDCP exercise.
- **Window and order.** `PRD`/`TD` as SI-030; the dictionary rank of `XD`.

**Evidence.** Hand-computed unit tests in `clnte.rs` (no event is the note;
a default on 2027-03-01 with CECV 0.6 carries 1M x 6% x 60/360 = 10,000
accrued and recovers 400,000 ten days later; the issuer mirror;
non-qualifying events; the first event after issue; a past event; the
purchase window; invalid structures; an unmarked note). Property
`a_credit_linked_note_is_its_note_until_the_credit_event`. Seeds:
`crates/actus-testgen/seeds/clnte.json`.

## SI-056: REP, a preview reading of the repurchase agreement

**Status.** Preview, tier C (see SI-030).

**Missing spec.** The dictionary v1.4 taxonomy lists `repurchaseAgreement`
(acronym `REP`, family and class Credit Enhancement, status `Planned`): "A
Repo contract controls and manages the sale and repurchase of assets on the
books." Coverage: "Classical repo and reverse repo agreements." No matrix,
terms, techspec section or testbed.

**Readings considered.**
1. *Admit the type.* The `PREVIEW_IDENTIFIERS` allow-list admits the
   `Planned` status (as for NAX, SI-053).
2. *Shape.* (a) Model the sale and repurchase of the securities. (b) Model
   the economic substance: a cash loan secured by collateral, with the
   collateral in `contractStructure` as CEC and MAR hold theirs. (b) is
   chosen: the collateral's title transfer has no cash flow of its own in a
   cash-only event stream (C3 of #72), and the repurchase price is the cash
   plus repo interest.
3. *Margining.* A repo's collateral is marked to market. The MAR machinery
   (monitoring schedule, minimum transfer amount, two-way calls) applies,
   with the target `CECV x cash owed - collateral value` in place of MAR's
   change in value. `CECV` reads as the collateral ratio (`1.02` = a 2%
   haircut), the reading CEC gives the same term.

**Chosen.** `crates/actus-engine/src/rep.rs`:
- **Cash leg.** A PAM from `IED` to `MD` at `nominalInterestRate`, with one
  interest payment at maturity, under the parent role: `IED` pays
  `-sgn · NT`, `IP` and `MD` at maturity pay `sgn · NT · IPNR · Y` and
  `sgn · NT`.
- **Collateral.** The `COVI` entries (else every entry), valued by their
  market object codes (`mar::value_code`, `mar::valuation`).
- **Margin.** On `S(BMANX, BMCL, min(BMED, MD))`, after the status date and
  `IED` and before `MD`, the required margin is
  `CECV · (|Nt| + |Ipac|) − V(t)`. When it differs from the margin held by
  at least `boundaryValue`, an `MR` pays `sgn · (required − held)`; the
  margin held becomes the required margin. A date without an observation is
  skipped. At maturity a final `MR` returns the margin held. Without
  `boundaryMonitoringAnchorDate` no margin is called.
- **Role.** `RPA` (cash lender, buyer of the collateral) `+1`, `RPL` (cash
  borrower) `−1`.
- **Not modelled.** Manufactured payments (collateral coupons passed to the
  seller), substitution, and a counterparty default.

**Evidence.** Hand-computed unit tests in `rep.rs` (the cash leg of a
three-month 1M repo at 3.6% pays 9,000 interest; margining at 102% with a
5,000 minimum transfer calls 25,814 on 2026-02-28, returns 26,736 on
2026-03-31 and settles the remaining −922 at maturity; the borrower
mirror; unobserved dates; embedded collateral; invalid terms). Property
`repo_margin_is_returned_and_leaves_the_cash_leg`. Seeds:
`crates/actus-testgen/seeds/rep.json`.

## SI-057: TRSWP, a preview reading of the total return swap

**Status.** Preview, tier C (see SI-030).

**Missing spec.** The dictionary v1.4 taxonomy lists `totalReturnSwap`
(acronym `TRSWP`, family Combined, class Asymmetric): "a swap agreement in
which one party makes payments based on a set rate, either fixed or
variable, while the other party makes payments based on the return of an
underlying asset, which includes both the income it generates and any
capital gains." No status, matrix, terms, techspec section or testbed.

**Readings considered.**
1. *Shape.* A swap of two legs, as SWAPS: a funding leg that is any
   fixed-income contract, and a return leg on the asset. SWAPS's
   orientation (the receiver runs the second leg as `RPL`) and its
   congruent merge for `deliverySettlement = S` carry over.
2. *Return.* (a) Price return plus observed income (needs dividend terms
   and series the dictionary does not define for a swap). (b) Read the
   asset's series as a total return index, which carries income and price
   change together. (b) is chosen: one market object, no new term.
3. *Event type.* Both legs pay `IP`, the swap leg event of SWAPS, so net
   settlement merges them; the v1.4 vocabulary has no total return event.
4. *Running period.* The return of the period running at the status date
   needs the index level at its start, which the terms do not carry. The
   preview rejects a status date after the funding leg's `IED`.

**Chosen.** `crates/actus-engine/src/trswp.rs`:
- **Funding leg.** The `FIL` entry (else the first embedded contract): a
  PAM, LAM, LAX, NAM, ANN, PBN, ANX or NAX evaluated under
  `swap_leg_role(sgn, second)`. Its principal events (`IED`, `PR`, `PI`,
  `MD`, `PRD`, `TD`) are dropped; interest, fees and resets are kept.
- **Return leg.** The `UDL` entry (else the other entry), valued by its
  market object code. Resets are the funding leg's `IP` dates and its
  maturity; each pays `sgn · NT · (I(t_i) / I(t_{i−1}) − 1)` as an `IP`,
  from the level at the funding leg's `IED`. A reset before the first
  observation pays nothing, and the first observed level is the base; the
  observer carries a level forward between observations. A zero base level
  is an error.
- **Settlement.** `S` nets same-day `IP` events (`swaps::merge_congruent`);
  `D` (default) pays gross. A zero-payoff `MD` closes the swap.
- **Role.** `RPA` (total return receiver) `+1`, `RPL` (payer) `−1`.

**Evidence.** Hand-computed unit tests in `trswp.rs` (index 100, 110, 99
on a 1M notional against 3% funding: gross +100,000 and −100,000 against
−30,000 a year; net 70,000 then −130,000; the payer mirror; unmarked legs
and a zero-coupon funding leg; observation gaps; invalid terms). Property
`a_total_return_swap_pays_the_index_growth`. Seeds:
`crates/actus-testgen/seeds/trswp.json`.

## SI-058: Non-standard vocabulary and non-cash event legs

**Status.** Extension, tier C. Nothing here is ACTUS: the instruments,
terms and events below are this crate's, kept apart from the dictionary.

**Missing spec.** ACTUS covers neither venture instruments (SAFE, the
equity-convertible note) nor their terms (valuation cap, discount,
capitalization), and a `ContractEvent` carries one cash payoff only: there
is no way to say that an event delivers shares or an underlying.

**Readings considered.**
1. *Where the vocabulary lives.* (a) Add the instruments as preview
   readings of taxonomy entries: none exists, and `convertibleNote` is
   already BNDCP (SI-051). (b) Keep them in crate-local extension files
   that the generator appends after the dictionary, flagged so that no
   caller can mistake them for ACTUS. (b) is chosen. The testbed-attested
   event extensions (`extensions/event-types.json`, SI-005) stay a
   separate list: no testbed carries the new events.
2. *Non-cash legs.* (a) Spawn a child position (an STK) per conversion.
   (b) Carry an optional delivered asset and quantity on the event itself.
   (b) is chosen: it composes with the existing role sign and parent
   composition, and a position can be built from it downstream.

**Chosen.**
- `crates/actus-model/extensions/contract-types.json` (SAFE, ECN, with
  their own applicability tables), `extensions/terms.json`
  (`valuationCap` VCAP, `discountRate` DSCR, `capitalization` CAPZ,
  `postMoney` PMNY) and `extensions/non-standard-event-types.json` (`CNV`
  conversion, `LIQ` liquidity event, `DIS` dissolution, sequence 21). The
  generator rejects any collision with a dictionary or testbed acronym or
  identifier. Generated code lists them in `ContractType::NON_STANDARD`,
  `EventType::NON_STANDARD` and `attribute::NON_STANDARD` (not in
  `attribute::ALL`), with `is_standard()` on each; the types are named
  `<name> (Non-standard)` in the family `Non-standard`.
- `ContractEvent::delivery: Option<Delivery>` (`asset`, role-signed
  `quantity`); the WASM event DTO carries `deliveredAsset` and
  `deliveredQuantity` only when set, and the Explorer shows the leg next to
  the payoff and labels every non-standard type, term and event so.
- OPTNS and FUTUR with `deliverySettlement = D` use it: `STD` delivers one
  unit of the underlying per exercised leg (`+sgn` for a call or a future,
  `−sgn` for a put) against the cash leg `sgn · (Xa − units · S)`, i.e. the
  strike or the futures price; an unexercised option settles nothing. It
  needs the underlying observed at the exercise date. Every testbed case
  settles in cash (`S`), so no testbed result changes.

**Evidence.** `non_standard_vocabulary_is_kept_apart_from_the_dictionary`
in `crates/actus-model/tests/dictionary.rs`; physical delivery unit tests
in `optns.rs` and `futur.rs`; the Explorer tests `safe_terms_convert_at_an_observed_round`
(actus-wasm) and `delivered_legs_show_next_to_the_payoff` (actus-web,
mirrored in `view.test.ts`).

## SI-059: SAFE, a non-standard reading of the simple agreement for future equity

**Status.** Non-standard, tier C (SI-058).

**Missing spec.** ACTUS does not define the SAFE. The reading follows the
post-money SAFE in common use: the investor pays at signing, nothing
accrues or matures, and the investment converts at the next priced round,
pays out at a liquidity event, or is returned at a dissolution.

**Readings considered.**
1. *Triggers.* The round, the liquidity event and the dissolution happen
   outside the contract, so they are observed events (`CNV`, `LIQ`, `DIS`),
   their payoff the price per share. The first one after `IED` ends the
   SAFE.
2. *Cap price.* Post-money (the default, `postMoney`): the company
   capitalization at the cap includes the SAFE's own shares, so the cap
   price is `(VCAP − NT) / CAPZ` with `CAPZ` the other fully diluted
   shares. Pre-money: `VCAP / CAPZ`.
3. *Liquidity.* The investor takes the larger of the purchase amount and
   the as-converted value at the cap price (the discount does not apply);
   without a cap it is the purchase amount.

**Chosen.** `crates/actus-engine/src/safe.rs` and the shared
`conversion.rs`:
- `IED` pays `−sgn · NT` (`RPA` is the investor, `+1`).
- `CNV` at round price `p` pays 0 and delivers `sgn · NT / c` shares of
  `marketObjectCode` (default `EQUITY`), with
  `c = min(cap price, p · (1 − DSCR))` over the terms given (`c = p`
  without either).
- `LIQ` at price `p` pays `sgn · max(NT, NT / cap price · p)`; `DIS` pays
  `sgn · NT`. The state after any of them is terminated with a zero
  notional.
- Rejected: a discount outside `[0, 1)`, a non-positive cap or
  capitalization, a cap without a capitalization, a post-money cap not
  above the investment, a non-positive observed price.
- Not modelled: most-favoured-nation terms, pro-rata rights, the seniority
  of a dissolution payout.

**Evidence.** Unit tests in `safe.rs` (1M at a 10M post-money cap over 9M
shares and 20% discount: a round at 1 delivers 1,250,000 shares, at 2 the
cap gives 1,000,000; pre-money; no cap or discount; liquidity at 3 pays
3M, at 0.5 pays 1M; dissolution; the company side; early and past
triggers; invalid terms). Property
`a_safe_converts_at_the_lower_of_cap_and_discounted_round_price`. Seeds:
`crates/actus-testgen/seeds/safe.json`.

## SI-060: ECN, a non-standard reading of the equity-convertible note

**Status.** Non-standard, tier C (SI-058).

**Missing spec.** ACTUS does not define the venture convertible note (a
loan that converts into equity at a priced round). The dictionary's
`convertibleNote` is BNDCP, read as a bond with call or put (SI-051), so
this one is a separate, non-standard type.

**Readings considered.**
1. *Loan.* A PAM. Notes usually accrue simple interest paid with the
   principal at maturity, so without an interest cycle the engine gives
   the PAM one interest payment at `MD`.
2. *Converting amount.* The notional plus the interest accrued to the
   trigger (the state of the last PAM event, accrued forward), converted
   with the SAFE machinery of SI-059: the post-money cap price deducts
   this amount.
3. *Trigger window.* After `IED` and strictly before `MD`; at maturity the
   note is repaid (conversion at maturity is not modelled).

**Chosen.** `crates/actus-engine/src/ecn.rs`: the PAM evaluated under `RPA`
and signed by the parent role; at the first observed `CNV`, `LIQ` or `DIS`
in the window its later events are dropped and one event settles the
converting amount as in SI-059. A trigger at or before the status date
drops the later events and reports nothing. A non-positive principal is
rejected, as are the SAFE's invalid conversion terms.

**Evidence.** Unit tests in `ecn.rs` (1M at 8% for two years: unconverted
IED, IP 160,000, MD; converted after one year at a cap price of 1 into
1,080,000 shares; liquidity at 2 pays 2,160,000; dissolution 1,080,000;
the issuer side; late and past triggers). Property
`a_convertible_note_is_its_loan_until_it_converts`. Seeds:
`crates/actus-testgen/seeds/ecn.json`.
