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

## Where we are (review, 2026-11-28)

### Strengths

- **Clean pure core.** `actus-engine` does no I/O, reads no clock and uses no
  randomness. It is `#![forbid(unsafe_code)]`, uses `rust_decimal` with
  checked arithmetic for money (`EngineError::Arithmetic`) and has a single
  dispatch seam (`EngineRegistry::with_all_engines()`, used by `evaluate()`,
  conformance and wasm).
- **Official conformance for every engine.** All 19 vendored actusfrf
  testbeds load, and all 18 engines are gated on them: **275/277 contracts,
  4266/4267 events** (`cargo run -p actus-conformance --bin report`). Both
  failures are documented testbed defects:
  - CEG `guarantee14` expects a truncated amount (vendor README quirk 11);
  - ANN `ad0` omits its `AD` input. The engine cannot produce custom `AD`
    events yet (#50).
- **An independent oracle.** `actus-conformance::oracle` reimplements
  PAM/LAM/NAM/ANN from the spec text on `i128` fixed point. It is compared
  against the engine on a hash-locked corpus of 2048 seeded cases.
- **Generated vocabulary** from the vendored ACTUS dictionary v1.4, plus
  the testbed-attested extensions `PI`, `IPFX` and `IPFL` (SI-005).
- **Hygiene is done (v0.2):**
  - MIT `LICENSE`, `CHANGELOG.md`, `CONTRIBUTING.md`, `SECURITY.md`;
  - a 95 % coverage floor, `cargo-deny`, MSRV 1.88 and a codegen drift
    check in CI;
  - cargo-fuzz with a nightly job, and a stable never-panic property test;
  - `docs/spec-interpretations.md` (SI-001 to SI-010).

### Gaps and risks

| Area | Finding |
|------|---------|
| Silent wrong numbers | Rate resets ignore their caps and floors (#43). LAM over-redeems after a prepayment (#8). |
| Crashes on natural workflows | Progressed terms (`statusDate` after t0) fail with `InvalidDayCountRange` (#7). |
| Observed events | The loan family ignores observed `PP` (#2), custom `AD` (#50) and UMP `PI` (#51). Penalties never produce `PY` (#3). NAM never re-fixes scaling (#6). Nothing reacts to credit performance (#4). |
| Corpus exclusions | Fees, PP/PY, scaling, progressed contracts, the `Aa`/`30E360ISDA`/`28E336` day counts and the `NTIED`/`NTL` bases are not differentially tested. |
| Verification breadth | Only the 4 fixed-income types have an oracle. The other 14 rest on the official testbeds alone (#19). |
| Explorer | The default terms of 11 of the 18 types fail or produce no events (#42). The Explorer has no per-family views (#14). It depends on the pre-1.0 `microsoft-webui` (#24). |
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

Any change to a public type, such as new `ContractStatus` variants or the
date type, must land before the v0.6 API freeze.

## Decisions that gate later work

Settle these in their issues. Each one is cheap, and each one blocks
something.

| Issue | Recommendation | Blocks |
|---|---|---|
| #25 audience | Primary: fintech and risk engineers. The live consumer, exchange-sim, filed most of the correctness issues. Secondary: the ACTUS community. | v0.6 vs v0.8 ordering |
| #22 breadth vs depth | A tiered 1.0: the fixed-income family plus CSH, SWAPS, SWPPV and STK is *stable*, and the rest is labelled *preview*. It is a label, not a cargo feature. BCS, CDSWP and MAR do not block 1.0. | v0.4 scope, BCS/CDSWP/MAR |
| #23 "formally verified" | Adopt the wording proposed in the issue. Run the Kani spike on `daycount.rs` at the start of v0.5. | v0.5 |
| #32 chrono | Stay on chrono 0.4. In the v0.6 API review, put a crate-owned date newtype in the public API, so that a later move to `jiff` is not a breaking change. | v0.6 |
| #24 microsoft-webui | Decide at the start of v0.8, using the PAM spike. Lean towards a static SPA, which can be deployed to GitHub Pages. | v0.8 |

---

## Milestones

### v0.2 — Foundations ✓

Tracking: [#9](https://github.com/yestechgroup/actus-rs/issues/9). Done:
licence and project files, one shared registry with a working `evaluate()`,
crate attributes, CI (coverage floor, cargo-deny, MSRV, drift check),
README and doc drift fixed, coverage holes closed.

### v0.3 — Spec completeness

Tracking: [#10](https://github.com/yestechgroup/actus-rs/issues/10)

Close every known gap against the ACTUS techspec. Issues that touch the
same code ship together, in this order:

| # | PR | Issues | Depends on | Key files | Notes |
|---|----|--------|------------|-----------|-------|
| 1 | Progressed contracts | #7, #8 | — | `fixed_income.rs`, `lam.rs` | Drop pre-`statusDate` slots *before* accruing. Clamp the LAM `PR` payoff to `\|Nt\|` as ANN and NAM do, and audit the other amortisers. Closes the `IED < SD` corpus exclusion. |
| 2 | Rate-reset caps and floors | #43 | — | `fixed_income.rs`, the FI engines, `capfl.rs` | Write `STF_RR` with RRLC/RRLF/RRPC/RRPF once and share it. Have CAPFL set RRLC/RRLF on its child and delete the clamping provider. Add hand-computed tests and extend the oracle. |
| 3 | Explorer default terms | #42 | — | `actus-wasm/src/specs.rs` | Independent of 1 and 2; can ship any time. Take the defaults from `actus-testgen/seeds/*.json` and test all 18 types. |
| 4 | Observed events in the loan family | #50, #51, #2 | 1 | `fixed_income.rs`, `ump.rs` | One change merges `observed_events()` into the shared event loop. `AD` (`STF_AD`) lets `ad0` pass. UMP `PI` becomes a principal increase. `PP` reduces the notional. |
| 5 | Prepayment penalties | #3 | 4 | the FI engines | `PY` per `penaltyType`, `prepaymentEffect` N/A/M. Closes the PP/PY corpus exclusion. |
| 6 | NAM scaling | #6 | — | `nam.rs`, `lam.rs`, `fixed_income.rs` | Lift LAM's `SCF` re-fixing into the shared loop. Closes the `SC` exclusion. |
| 7 | Credit performance | #4 | 4 | `fixed_income.rs`, `ContractStatus` | Write SI-011 (DL/DQ/DF semantics) first. Changes the public API, so it must land before v0.6. |
| 8 | Remaining corpus exclusions | — | 1, 5 | `daycount.rs`, conformance `corpus.rs` | Fees (`FP`), the `Aa`/`30E360ISDA`/`28E336` day counts and the `NTIED`/`NTL` bases. |
| 9 | Docs cleanup | #21 | 1–8 | engine module docs, CONTRIBUTING | Do it last, because PRs 1–8 rewrite the same module docs. Move change history into SI entries and the CHANGELOG, and add a doctest per engine. |
| 10 | BCS, CDSWP, MAR | #22 | #22 | — | Record a deferral unless #22 says otherwise. |

Also part of v0.3: library code must not panic on any input that
type-checks. Every remaining `unwrap`/`expect` outside tests carries an
`// INVARIANT:` comment.


### v0.4 — Verification depth

Tracking: [#11](https://github.com/yestechgroup/actus-rs/issues/11)

Every contract type gets a second, independent opinion.

Already done early: cargo-fuzz with a nightly CI job, and a 95 % line
coverage floor.

1. **Verification tiers (#19) first.** Add a machine-readable tier table
   (`crates/actus-conformance/verification.toml`), check it in CI and show it
   in the report and the README. Re-tier first: all 18 engines now pass an
   official testbed, so there is no tier C left. The gap now is between
   types that have only a testbed and the 4 types that also have an oracle.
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
