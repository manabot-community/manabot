import { expect, test } from '@playwright/test';

test('search supported cards and switch from importing to a 17Lands set', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  await page.route('**/api/mode', route => route.fulfill({ json: { mode: 'hosted' } }));
  await page.route('**/api/deck-pools', route => route.fulfill({ json: { pools: [
    { key: 'pool:held-out', set_code: 'TLA', label: 'Avatar', count: 10 },
    { key: 'pool:tmt', set_code: 'TMT', set_name: 'Teenage Mutant Ninja Turtles', count: 100 },
    { key: 'pool:hob', set_code: 'HOB', label: 'The Hobbit', count: 7 },
  ] } }));
  await page.goto('/');
  await page.getByTestId('pip-R').click();
  await page.getByRole('tab', { name: 'Import deck' }).click();
  await page.getByText('Supported sets & cards').click();

  const search = page.getByRole('searchbox', { name: 'Search supported cards' });
  await expect(search).toHaveAttribute('placeholder', /Search [\d,]+ supported cards/);
  await expect(page.getByText('17Lands', { exact: true })).toHaveCount(3);
  await search.fill('lightning bolt');
  const matches = page.getByRole('list', { name: 'Matching cards' });
  await expect(matches).toContainText('Lightning Bolt');
  await expect(matches).toContainText('R · Spell · MV 1');
  await search.fill('A totally invented card name');
  await expect(page.getByText('No matching card implemented in Managym yet.')).toBeVisible();

  await page.getByRole('button', { name: /Play The Hobbit/ }).click();
  await expect(page.getByRole('radio', { name: /HOB/ })).toBeFocused();
  await expect(page.getByTestId('hosted-color-summary')).toHaveText('All 7 HOB trophies');
  await expect(page.getByTestId('hosted-start')).toBeEnabled();
  expect(await page.evaluate(() => document.body.scrollWidth)).toBeLessThanOrEqual(390);
});
