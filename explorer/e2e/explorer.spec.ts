import { expect, test, type Page } from '@playwright/test';
import { PRODUCTS } from '../src/lib/catalog';

// Fails a test on any console error or uncaught exception.
function watchErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  page.on('pageerror', (e) => errors.push(e.message));
  return errors;
}

test('discover lists the live products and the taxonomy', async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto('/');
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
  await expect(page.locator('a[href="#/p/mortgage"]')).toBeVisible();
  await expect(page.getByText('explorable here, across 6 kinds of product')).toBeVisible();
  const plate = page.locator('div.blueprint', { hasText: 'implemented in the actus-rs engine' });
  await expect(plate).toContainText(/31\s*implemented in the actus-rs engine/);
  await expect(plate).toContainText(/31\s*explorable here/);
  await page.getByRole('button', { name: /^PAM/ }).first().click();
  await expect(page).toHaveURL(/#\/map\/PAM/);
  expect(errors).toEqual([]);
});

test('mortgage: intro, lifecycle and the three views', async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto('/#/p/mortgage');
  await expect(page.getByRole('heading', { name: 'Home mortgage' })).toBeVisible();
  await expect(page.getByText(/repayments of \$2,923/)).toBeVisible();
  await page.getByRole('button', { name: /Explore the lifecycle/ }).click();
  await expect(page).toHaveURL(/#\/p\/mortgage\/lifecycle/);

  // Stepping moves the playhead to the next engine event.
  await page.getByRole('button', { name: 'Next event' }).first().click();
  await expect(page.getByRole('heading', { level: 3 }).first()).toBeVisible();

  // A rate shock changes the terms, the URL and the figures.
  await page.getByRole('button', { name: /rates rise 2%/ }).click();
  await expect(page.getByText('Terms changed')).toBeVisible();
  await expect(page).toHaveURL(/rate=7/);
  await expect(page.getByText(/vs original/).first()).toBeVisible();

  await page.getByRole('button', { name: 'B · Chart' }).click();
  await expect(page.getByRole('heading', { name: 'Event schedule' })).toBeVisible();
  await expect(page).toHaveURL(/view=chart/);

  await page.getByRole('button', { name: 'C · Story' }).click();
  await expect(page.getByRole('heading', { name: 'What it cost' })).toBeVisible();
  expect(errors).toEqual([]);
});

test('a permalink restores the terms', async ({ page }) => {
  await page.goto('/#/p/mortgage/lifecycle?years=10&type=LAM&view=chart');
  await expect(page.getByText('LAM · Linear amortizer')).toBeVisible();
  await expect(page.getByText('10 years', { exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Event schedule' })).toBeVisible();
});

for (const id of PRODUCTS.filter((p) => p.fam).map((p) => p.id)) {
  test(`family product ${id} renders from the engine`, async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto(`/#/p/${id}`);
    await expect(page.getByRole('heading', { name: 'Event schedule' })).toBeVisible();
    await expect(page.getByRole('complementary', { name: 'Selected event' })).toBeVisible();
    await page.getByRole('button', { name: 'Next event' }).first().click();
    await page.getByRole('button', { name: 'ACTUS mechanics' }).click();
    await expect(page.getByText('actus-wasm (actus-rs engine)')).toBeVisible();
    expect(errors).toEqual([]);
  });
}

test('advanced: switch type, edit a term, add a scenario', async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto('/#/advanced/PAM');
  await expect(page.getByRole('heading', { name: 'Principal At Maturity' })).toBeVisible();
  await expect(page.getByText(/Valid against/)).toBeVisible();
  await page.getByRole('link', { name: /ANN\s*Annuity/ }).click();
  await expect(page).toHaveURL(/#\/advanced\/ANN/);
  await expect(page.getByRole('heading', { name: 'Annuity', level: 2 })).toBeVisible();
  for (const v of ['Calendar', 'Cashflow', 'Table', 'Timeline']) await page.getByRole('button', { name: v, exact: true }).click();
  // Edit a term: the schedule and the JSON follow.
  const nt = page.getByRole('spinbutton', { name: /^Notional NT/ });
  await nt.fill('250000');
  await nt.press('Tab');
  await page.getByText(/Engine JSON/).click();
  await expect(page.getByText(/"notionalPrincipal": "?250000/).first()).toBeVisible();

  // A scenario entry switches to evaluate_with_risk.
  await page.getByLabel('Observed event type').selectOption('PP');
  await page.getByLabel('Observed event date').fill('2014-06-01');
  await page.getByLabel('Observed event payoff').fill('1000');
  await page.getByRole('button', { name: 'Add event' }).click();
  await expect(page.getByRole('button', { name: 'Clear scenario' })).toBeVisible();
  await expect(page.getByText(/"observedEvents"/)).toBeVisible();

  await page.getByLabel('Search types').fill('swap');
  await expect(page.getByRole('link', { name: /SWAPS/ })).toBeVisible();
  await expect(page.getByRole('link', { name: /^PAM/ })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('unknown routes show not found', async ({ page }) => {
  await page.goto('/#/p/nope');
  await expect(page.getByRole('heading', { name: 'Nothing here' })).toBeVisible();
});
