# actus-rs

ACTUS in Rust: the [ACTUS](https://www.actusfrf.org/) Data Standard vocabulary,
contract terms, and the Algorithmic Standard execution engine, plus a
differential conformance harness against the official actusfrf testbeds.

| Crate | Purpose |
|-------|---------|
| `actus-model` | Contract terms vocabulary generated from the ACTUS dictionary; vendored testbed vectors |
| `actus-engine` | Schedule generation, state variables, event sequencing, day counts; contract types PAM, ANN, LAM, LAX, NAM, CEC, CLM, CSH, UMP, STK, COM, FXOUT, SWPPV, SWAPS, CAPFL, OPTNS, FUTUR, CEG, and the preview types BCS, CDSWP, MAR, BNDCP, PBN, ANX, NAX, BNDWR, CLNTE, REP, TRSWP |
| `actus-conformance` | Deterministic seeded corpus, oracle, comparator; differential tests vs the actusfrf testbeds |
| `actus-wasm` | wasm-bindgen bindings: JSON terms → evaluated event schedules, applicability metadata and validation for browsers |
| `actus-web` | "ACTUS Explorer" web visualizer: WebUI (Microsoft SSR framework) frontend + axum server, driven by `actus-wasm` |

Design properties: **pure** (no I/O, no clock, no randomness — results derive
from inputs alone), `rust_decimal::Decimal` money, `chrono` timestamps,
hermetic tests (the conformance corpus is seeded in-memory and pinned by hash;
the actusfrf dictionary/techspecs/tests are vendored under `vendor/actus/`).

## Status: pre-1.0, under active development

Engines exist for all 21 dictionary contract types, plus eight taxonomy
entries without a released status: BNDCP (bond with a call or put option),
PBN (perpetual bond), ANX (exotic annuity), NAX (exotic negative amortizer),
BNDWR (bond with warrant), CLNTE (credit-linked note), REP (repurchase
agreement) and TRSWP (total return swap). `actus_engine::evaluate`
dispatches to all 29.
All 19 official actusfrf testbeds are vendored (277 cases). How thoroughly
each type is checked is recorded in
[`crates/actus-conformance/verification.toml`](crates/actus-conformance/verification.toml),
which CI holds against the testbeds (`tests/verification.rs`):

- **A**: official testbed, plus an independent oracle and its differential
  corpus (for PAM, LAM, NAM and ANN 2048 cases plus one pinned slice per
  feature; for CSH, STK, COM, FXOUT, SWPPV, SWAPS, CAPFL, OPTNS, FUTUR,
  LAX, CLM, UMP, CEG and CEC one pinned 384-case slice each);
- **B**: official testbed, passing except documented testbed defects;
- **C**: no official testbed: a documented reading with hand-computed unit
  tests. BCS, CDSWP, MAR, BNDCP, PBN, ANX, NAX, BNDWR, CLNTE, REP and
  TRSWP are **preview** engines: the techspec has no section for them, no testbed
  exists, and the dictionary defines terms for BCS only. Each implements a
  documented reading
  ([`docs/spec-interpretations.md`](docs/spec-interpretations.md) SI-030 to
  SI-033, SI-051 to SI-057) that may change when the standard defines the
  type. SAFE and ECN are **non-standard** engines: ACTUS does not define
  these instruments at all, and their types, terms and events are crate
  extensions kept apart from the dictionary (SI-058 to SI-060).

Every type with an engine is also covered by property tests (idempotence,
monotone schedules, role-sign symmetry, principal conservation, cap/floor
and put/call parity) and never-panic fuzzing.

<!-- verification-tiers:start -->
| Type | Tier | Official testbed | Oracle | Notes |
|---|---|---|---|---|
| PAM | A | `pam` 25/25 | yes |  |
| LAM | A | `lam` 31/31 | yes |  |
| NAM | A | `nam` 22/22 | yes |  |
| ANN | A | `ann` 31/31, `ad0` 1/1 | yes |  |
| LAX | A | `lax` 18/18 | yes | also replayed against the LAM testbed and the LAM oracle (tests/lax_parity.rs) |
| CLM | A | `clm` 15/15 | yes |  |
| UMP | A | `ump` 9/9 | yes |  |
| CSH | A | `csh` 4/4 | yes |  |
| STK | A | `stk` 10/10 | yes |  |
| COM | A | `com` 4/4 | yes |  |
| FXOUT | A | `fxout` 12/12 | yes |  |
| SWPPV | A | `swppv` 14/14 | yes |  |
| SWAPS | A | `swaps` 11/11 | yes |  |
| CAPFL | A | `capfl` 4/4 | yes | cap − floor = swap leg parity property |
| OPTNS | A | `optns` 23/23 | yes | call − put = forward parity property |
| FUTUR | A | `futur` 14/14 | yes |  |
| CEG | A | `ceg` 13/14 | yes | testbed defect: ceg/guarantee14 (SI-010) |
| CEC | A | `cec` 15/15 | yes |  |
| BCS | C | — | — | #11; preview reading SI-030 |
| CDSWP | C | — | — | #11; preview reading SI-031 |
| MAR | C | — | — | #11; preview reading SI-032 |
| BNDCP | C | — | — | #11; preview reading SI-051 |
| PBN | C | — | — | #11; preview reading SI-052 |
| ANX | C | — | — | #11; preview reading SI-053 |
| NAX | C | — | — | #11; preview reading SI-053 |
| BNDWR | C | — | — | #11; preview reading SI-054 |
| CLNTE | C | — | — | #11; preview reading SI-055 |
| REP | C | — | — | #11; preview reading SI-056 |
| TRSWP | C | — | — | #11; preview reading SI-057 |
| SAFE | C | — | — | #72; non-standard reading SI-059 |
| ECN | C | — | — | #72; non-standard reading SI-060 |
<!-- verification-tiers:end -->

The testbed defects and every other spec reading are recorded with their
evidence in [`docs/spec-interpretations.md`](docs/spec-interpretations.md).

CI runs all of it on every push, with a 95% line coverage floor. The plan
to v1.0, including formal verification and the web explorer, is in
[`ROADMAP.md`](ROADMAP.md). Who v1.0 is for is an open decision
(yestechgroup/actus-rs#25).

History note: these crates originated in [onboarding-os](https://github.com/yestechgroup/onboarding-os)
(see its ADR 0001); that repo's `financial-domain` and `onboarding-extensions`
consume `actus-model`/`actus-engine` by git rev pin.

## Build & test

```bash
cargo test --workspace        # includes the differential conformance suite
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

## Web visualizer (ACTUS Explorer)

Issue [#1](https://github.com/yestechgroup/actus-rs/issues/1): a browser
explorer for contract schedules and the ACTUS applicability rules, built on
[WebUI](https://microsoft.github.io/webui/) (server-side rendered templates,
hydrated islands) with the contract engine compiled to WASM
(`crates/actus-wasm`). The server and the browser share one evaluation code
path, so server-rendered and client-recomputed schedules are identical by
construction.

```bash
cd crates/actus-web/assets && npm install && cd ../../..
wasm-pack build crates/actus-wasm --target web --out-dir pkg
cargo run -p actus-web --bin build-site
cargo run -p actus-web --bin actus-web        # http://127.0.0.1:8080
```

See `crates/actus-web/README.md` for details. Engines for the 18 v1 contract
types are implemented against `vendor/actus/docs/paper.md`; the eight types
with official actusfrf testbeds are conformance-gated, the rest carry
hand-computed golden tests.

## License

MIT, see [`LICENSE`](LICENSE). The vendored ACTUS dictionary, techspecs, and
testbed files under `vendor/actus/` carry their own licenses (see the
`LICENSE.md`/`README.md` files in each subdirectory).
