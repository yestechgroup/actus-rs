# actus-rs roadmap to v1.0

v1.0 means two things at once:

1. **Trustworthy.** The engine is formally verified where we can verify it,
   differentially tested where we can't, and every ACTUS spec formula traces
   to code and to a test.
2. **Showable.** The repo, docs and the ACTUS Explorer web UI look like a
   finished product. Someone landing on the README should understand ACTUS,
   trust the numbers and be able to play with every contract type in a
   browser within a minute.

The GitHub milestones match the sections below one to one. Run
`scripts/roadmap/create-milestones.sh` to create them and assign the existing
issues (it needs `gh` with write access).

---

## Where we are (review, 2026-11-29)

### Strengths

- **Clean pure core.** `actus-engine` does no I/O, reads no clock and uses no
  randomness. It is `#![forbid(unsafe_code)]`, uses `rust_decimal` with
  checked arithmetic for money (`EngineError::Arithmetic`) and has a single
  dispatch seam (`EngineRegistry::with_all_engines()`, used by `evaluate()`,
  conformance and wasm).
- **Official conformance for every engine.** All 19 vendored actusfrf
  testbeds load, and all 18 engines are gated on them: **276/277 contracts,
  4267/4267 events** (`cargo run -p actus-conformance --bin report`). The one
  failing case is CEG `guarantee14`, which expects a truncated amount (vendor
  README quirk 11). It differs from the engine by 0.65 in a single payoff
  and is off the gate.
- **The loan family is spec-complete for the known gaps.** The following
  issues have shipped:

  | Issue | What shipped | SI | PR |
  |---|---|---|---|
  | #7 | Progressed terms evaluate | — | #60 |
  | #8 | LAM redemptions are capped at the notional | — | #60 |
  | #43 | Rate-reset caps and floors, and CAPFL caps through its underlying | SI-011 | #61 |
  | #50, #51, #2 | Observed `AD`, `PI` and `PP` events are replayed | SI-012 | #62 |
  | #3 | `PY` penalties and `prepaymentEffect = A` | SI-013, SI-014 | #63, #65 |
  | #6 | NAM re-fixes its scaling multipliers | — | #66 |
  | #4 | Contract performance, from DL/DQ through to default | SI-015 | #67 |
- **An independent oracle.** `actus-conformance::oracle` reimplements
  PAM/LAM/NAM/ANN from the spec text on `i128` fixed point, now including
  rate-reset bounds. It is compared against the engine on a hash-locked
  corpus of 2048 seeded cases.
- **Generated vocabulary** comes from the vendored ACTUS dictionary v1.4. It
  adds the testbed-attested extensions `PI`, `IPFX` and `IPFL` (SI-005).
- **Hygiene is done (v0.2):**
  - MIT `LICENSE`, `CHANGELOG.md`, `CONTRIBUTING.md` and `SECURITY.md`;
  - CI with a 95 % coverage floor, `cargo-deny`, an MSRV 1.88 job and a codegen drift check;
  - cargo-fuzz with a nightly job;
  - `docs/spec-interpretations.md` (SI-001 to SI-015).

### Gaps and risks

| Area | Finding |
|------|---------|
| Differential coverage of new features | Scaling, fees, PP/PY, PRD/TD, progressed contracts, the `Aa`/`30E360ISDA`/`28E336` day counts and the `NTIED`/`NTL` bases are still excluded from the oracle corpus (`corpus.rs`). Most of these are implemented now, but they are checked only by hand-computed tests. |
| Verification breadth | Only the 4 fixed-income types have an oracle. The other 14 rest on the official testbeds alone. The tier table for #19 was built in #53, but it was merged into a stacked branch and **never reached main**. |
| Explorer | The default terms of 11 of the 18 types fail or produce no events (#42). There are no per-family views (#14). The Explorer depends on the pre-1.0 `microsoft-webui` (#24). |
| Docs | Module docs still carry change history (#21). |
| Open decisions | #22, #23, #24, #25 and #32 gate later milestones (see below). |
| Missing types | BCS, CDSWP and MAR have no engine. |

---

## Priorities

Work is ordered by how badly a defect can hurt a user:

1. Wrong numbers returned silently.
2. Crashes on natural workflows.
3. Missing spec features.
4. Verification depth.
5. Packaging and showcase.

Any change to a public type must land before the v0.6 API freeze. #67
already made the `ContractState` performance change, and #62 changed
`ObservedEvent`. The date newtype (#32) is the only API change still
queued.

## Decisions that gate later work

Settle these in their issues. Each one is cheap, and each one blocks
something.

| Issue | Recommendation | Blocks |
|---|---|---|
| #25 audience | Primary: fintech and risk engineers. The live consumer, exchange-sim, filed most of the correctness issues. Secondary: the ACTUS community. | v0.6 vs v0.8 ordering |
| #22 breadth vs depth | A tiered 1.0. The fixed-income family plus CSH, SWAPS, SWPPV and STK is *stable*, and the rest is labelled *preview*. "Preview" is a label, not a cargo feature. BCS, CDSWP and MAR do not block 1.0. | v0.4 scope, BCS/CDSWP/MAR |
| #23 "formally verified" | Adopt the wording proposed in the issue. Run the Kani spike on `daycount.rs` at the start of v0.5. | v0.5 |
| #32 chrono | Stay on chrono 0.4. In the v0.6 API review, put a crate-owned date newtype in the public API, so that a later move to `jiff` is not a breaking change. | v0.6 |
| #24 microsoft-webui | Decide at the start of v0.8, using the PAM spike. Lean towards a static SPA, which can be deployed to GitHub Pages. | v0.8 |

---

## Milestones

### v0.2 — Foundations ✓

Tracking: [#9](https://github.com/yestechgroup/actus-rs/issues/9). Done:
- licence and project files;
- one shared registry with a working `evaluate()`;
- crate attributes;
- CI: coverage floor, cargo-deny, MSRV and a drift check;
- README and doc drift fixed;
- coverage holes closed.

### v0.3 — Spec completeness

Tracking: [#10](https://github.com/yestechgroup/actus-rs/issues/10)

Close every known gap against the ACTUS techspec. Issues that touch the
same code ship together.

**Shipped:**

| Bundle | Issues | PR | Notes |
|---|---|---|---|
| Progressed contracts | #7, #8 | #60 | Pre-`statusDate` slots are skipped before accruing. The LAM `PR` payoff is capped at `\|Nt\|`. |
| Rate-reset caps and floors | #43 | #61 | The bounds are applied once, in a shared `common::reset_rate` transition. CAPFL caps through its underlying, and the clamping provider is gone. The oracle and a differential gate are extended (SI-011). |
| Observed events in the loan family | #50, #51, #2 | #62 | `AD`, `PP` and UMP `PI` are replayed in the shared loop. `ad0` passes (SI-012). |
| Prepayment penalties | #3, #64 | #63, #65 | `PY` per `penaltyType`, and `prepaymentEffect = A` (SI-013, SI-014). |
| NAM scaling | #6 | #66 | Shared `SC` logic and an `amortizer` module. |
| Credit performance | #4 | #67 | `CE` events, escalation from DL to DQ to DF, and the schedule stops at default (SI-015). |

**Remaining, in this order:**

| # | PR | Issues | Depends on | Key files | Notes |
|---|----|--------|------------|-----------|-------|
| 1 | Explorer default terms | #42 | — | `actus-wasm/src/specs.rs` | A quick, visible win. Take the defaults from `actus-testgen/seeds/*.json` and test all 18 types. |
| 2 | Oracle and corpus for the new features | — | — | `actus-conformance/src/{oracle,corpus}.rs`, `tests/differential.rs` | Lift the `corpus.rs` exclusions: scaling, PP/PY, PRD/TD, progressed contracts, fees, the `Aa`/`30E360ISDA`/`28E336` day counts and `NTIED`/`NTL`. The oracle stays independent (`i128`, no shared code). Add one differential gate per feature, each with a mutation check like the one in #61. This can be split into several PRs, one per feature. |
| 3 | Docs cleanup | #21 | 2 | engine module docs, CONTRIBUTING | The shipped PRs grew the module docs. Move the change history into SI entries and the CHANGELOG, and add a doctest per engine. |
| 4 | BCS, CDSWP, MAR | #22 | #22 | — | Record a deferral unless #22 says otherwise. |
| 5 | Invariant comments | — | — | engine, model, wasm | Library code must not panic on any input that type-checks. Every remaining `unwrap`/`expect` outside tests gets an `// INVARIANT:` comment. |



### v0.4 — Verification depth

Tracking: [#11](https://github.com/yestechgroup/actus-rs/issues/11)

Every contract type gets a second, independent opinion.

Already done early: cargo-fuzz with a nightly CI job, and a 95 % line
coverage floor.

1. **Verification tiers (#19) first: recover #53's table.** #53 built
   `crates/actus-conformance/verification.toml`, its CI check
   (`tests/verification.rs`) and the rendering in the README and `report`.
   It was merged into a stacked branch that never reached main. Re-apply it
   on main and update the tiers: A for PAM/LAM/NAM/ANN; B for the other 14,
   since CEG and SWPPV now pass; C is empty. `ad0` is no longer a defect.
2. Property tests for each type: notional conservation, payoff sign by role,
   monotone schedules, idempotent re-evaluation, and parity
   (cap − floor = swap leg, call − put = forward).
3. Differential tests against the Java `actus-core`, from recorded and
   vendored JSON vectors. These cover paths the testbeds miss (observed
   events, caps and floors, penalties).
4. Sibling oracles for the *stable* set from #22 that lack one: CSH, SWAPS,
   SWPPV and STK.
5. `cargo-mutants` on `daycount`, `schedule`, `state` and the fixed-income
   engines, with no surviving mutants in the core.

### v0.5 — Formal verification

Tracking: [#12](https://github.com/yestechgroup/actus-rs/issues/12)

Machine-checked guarantees for the parts that every contract depends on.

- **Kani** bounded proofs (run in CI):
  - Day counts: totality, no overflow, `yf(a,a) = 0`, sign and additivity
    where the convention guarantees it, and the 30E/360 family's day-clamping
    rules.
  - Schedule roll: termination, strict monotonicity, EOM/SD semantics, stub
    handling, and that business-day shifting never reorders events.
  - Event ordering: `sort_events` is a total order consistent with the
    dictionary sequence numbers.
  - No panics in `schedule`, `daycount` and `state` for all inputs within
    the date range.
- Checked-arithmetic audit: every `Decimal` operation in payoff/state code is
  either `checked_*` → `EngineError::Overflow`, or comes with a proven bound.
- **Spec traceability matrix**, generated and published: every techspec
  POF/STF function (for example `POF_IP_PAM`, `STF_PR_LAM`) maps to the
  implementing function and the tests and proofs that cover it. CI fails if a
  spec function has no implementation or no test.
- Investigate Verus or Creusot for functional-correctness proofs of the
  annuity formula and PAM accrual, and pick one as a v1.x stretch goal.

### v0.6 — Stable API and packaging

Tracking: [#13](https://github.com/yestechgroup/actus-rs/issues/13)

Make it consumable by people who aren't us.

- Public API review: `#[non_exhaustive]` on enums and errors, builder
  ergonomics, a consistent naming scheme, and a decision on the
  `RiskFactorProvider` shape.
- Stable, versioned JSON schemas for terms input and event output, published
  and validated in tests.
- `cargo-semver-checks` in CI. Publish `actus-model` and `actus-engine` to
  crates.io as 0.x pre-releases, and publish `actus-wasm` to npm.
- Rustdoc for docs.rs: a runnable example on every public item and a crate
  overview that explains ACTUS for newcomers.
- Criterion benchmarks (events/s per type, large portfolio) with regression
  tracking.

### v0.8 — ACTUS Explorer

Tracking: [#14](https://github.com/yestechgroup/actus-rs/issues/14)

A web UI that makes ACTUS legible.

- **Per-family visualizations**:
  - Loans: cash-flow waterfall, plus a chart of notional and accrued interest
    over time.
  - Swaps: two legs and the net.
  - Options and futures: payoff diagram and exercise event.
  - Credit enhancement: the covered contract and the guarantee/collateral
    overlay.
  - Stock and commodity: dividends and the termination price.
- A **state-variable inspector**: click an event and see the state before and
  after, the POF/STF formula that applied and a link to the spec section.
  This doubles as the user-facing face of the traceability matrix.
- **Gallery of presets** taken from the official testbeds, each badged
  "matches reference ✓".
- Shareable permalinks (terms encoded in the URL), JSON import/export and
  side-by-side contract comparison.
- Responsive layout, dark mode, keyboard navigation, WCAG AA contrast.
- **Static deploy to GitHub Pages**. The WASM engine already runs
  client-side, so the hosted demo needs no server. Decide whether to keep
  `microsoft-webui` 0.0.x or move to a static SPA build.
- Playwright e2e tests, visual regression snapshots and TS unit tests for
  `view.ts`.
- Builds on the first Explorer release (#1, delivered).

### v1.0 — Launch

Tracking: [#15](https://github.com/yestechgroup/actus-rs/issues/15)

- README: hero screenshot or GIF of the Explorer, live-demo link, badges
  (CI, coverage, conformance 100 %, Kani proofs, crates.io, docs.rs), a
  30-second quickstart and a "why trust this" section that links the
  conformance report and the traceability matrix.
- Docs site (mdBook) published with the demo: an ACTUS primer, one page per
  contract type with a live embedded example, verification methodology,
  spec interpretations and the API guide.
- A published conformance and verification report, regenerated on every
  release.
- Release automation (release-plz or cargo-release), signed tags, crates.io
  1.0 and npm 1.0.
- Project identity: logo, social preview image, `CITATION.cff`, plus an
  announcement post or JOSS-style paper and outreach to the ACTUS community.
- **Exit criteria:**
  - 100 % of official testbeds pass.
  - Every engine is differentially tested against an independent
    implementation.
  - Kani proofs are green in CI.
  - Zero open correctness issues.
  - The public API is semver-checked.
  - The demo loads in under 2 s with no console errors.
