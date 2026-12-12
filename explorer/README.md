# ACTUS Explorer

A static single-page app that explains ACTUS contracts event by event. Every
figure is computed by the actus-rs engine, compiled to WebAssembly
(`crates/actus-wasm`) and run in the browser. There is no server.

- **Explore**: a gallery of everyday products (mortgage, bullet loan, equal
  principal loan, savings account, shares, interest rate swap, currency
  forward, share option, loan guarantee) and the ACTUS taxonomy map.
- **Lifecycle**: change the terms and step through each event: the
  cashflow, the contract state before and after, why the event happened, and
  the ACTUS payoff (POF) and state transition (STF) functions with the
  engine's numbers. Loans have three views: timeline, chart and story.
- **Advanced**: every contract type the engine supports, with its full term
  sheet, validation, a risk-factor scenario editor, timeline, calendar,
  cashflow and table views, the JSON sent to and returned by the engine,
  and the applicability matrix.

Every screen, terms included, is a URL (`#/p/mortgage/lifecycle?rate=7`), so
any state can be shared.

## Layout

| Path | What |
|------|------|
| `src/lib/engine.ts` | Loads `actus-wasm` and types its JSON API |
| `src/lib/loans.ts` | ANN, LAM and PAM loans: terms → engine → lifecycle steps |
| `src/lib/families/` | One adapter per product family (UMP, STK, SWAPS, FXOUT, OPTNS, CEG): terms, engine evaluation and narration |
| `src/lib/loanView.ts` | Loan charts and the event inspector |
| `src/lib/advanced/` | The Advanced page: evaluation pipeline, views, type descriptions |
| `src/lib/app.svelte.ts` | App state, playback and URL routing |
| `src/routes/`, `src/components/` | The screens and shared pieces |
| `src/styles/industry.css` | The design system from the prototype |

The ACTUS formulas shown in the mechanics panels are text in the adapters;
the numbers in them come from the engine's events.

## Develop

Needs Node 22, Rust with the `wasm32-unknown-unknown` target, and
[wasm-pack](https://rustwasm.github.io/wasm-pack/).

```bash
npm install
npm run wasm        # builds ../crates/actus-wasm/pkg (rerun after engine changes)
npm run dev         # http://localhost:5173
```

## Test

```bash
npm run check       # svelte-check and TypeScript, warnings fail
npm test            # vitest against the real engine, in three timezones
npm run build
npm run e2e         # Playwright against the production build
```

`npm run e2e` needs a Playwright Chromium (`npx playwright install
chromium`). To use one already on the machine, set `CHROMIUM_PATH` to its
executable.

## Deploy

The build in `dist/` is served by Cloudflare Workers static assets
(`wrangler.jsonc`; unknown paths fall back to `index.html`).

```bash
npm run build
npx wrangler deploy
```

Cloudflare Workers Builds is connected to this repository: every push to
`main` builds in `explorer/` with `npm run build:cf` (which installs Rust and
wasm-pack, builds the engine and the app) and deploys with
`npx wrangler deploy`.

The GitHub Actions `deploy-explorer` job can deploy instead. It needs two
repository secrets:
`CLOUDFLARE_API_TOKEN` (a token with the *Edit Cloudflare Workers*
permission) and `CLOUDFLARE_ACCOUNT_ID`. Without them the deploy step is
skipped.
