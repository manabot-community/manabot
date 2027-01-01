import { expect, test } from '@playwright/test';

const sample = {
  pool_key: 'pool:tdm', set_code: 'TDM', name: 'TDM Trophy · U · abc', colors: 'U',
  main: [
    { name: 'Island', count: 17, mana_value: 0, colors: ['U'], is_land: true, is_creature: false },
    { name: 'Opt', count: 3, mana_value: 1, colors: ['U'], is_land: false, is_creature: false },
    { name: 'Wind Drake', count: 20, mana_value: 3, colors: ['U'], is_land: false, is_creature: true },
  ],
  sideboard: [
    { name: 'Opt', count: 1, mana_value: 1, colors: ['U'], is_land: false, is_creature: false },
    { name: 'Water Elemental', count: 2, mana_value: 5, colors: ['U'], is_land: false, is_creature: true },
  ],
  source: '17 Island\n3 Opt\n20 Wind Drake\nSideboard\n1 Opt\n2 Water Elemental\n',
};

for (const mirror of [false, true]) {
  test(`tune a filtered pool and start against ${mirror ? 'a mirror' : 'a same-set trophy'}`, async ({ page }) => {
    await page.route('**/api/mode', route => route.fulfill({ json: { mode: 'hosted' } }));
    await page.route('**/api/opponents', route => route.fulfill({ json: { opponents: [] } }));
    await page.route('**/api/sample-review', route => route.fulfill({ json: {} }));
    await page.route('**/api/deck-pools', route => route.fulfill({ json: { pools: [
      { id: 'held-out', key: 'pool:held-out', set_code: 'TLA', label: 'Avatar', count: 10 },
      { id: 'tdm', key: 'pool:tdm', set_code: 'TDM', label: 'Tarkir', count: 20, colors: { U: 3 } },
    ] } }));
    let deals = 0;
    await page.route('**/api/deck-pools/tdm/sample?colors=U', route => {
      deals++;
      return route.fulfill({ json: sample });
    });
    const messages: unknown[] = [];
    await page.routeWebSocket('**/ws/play', socket => {
      socket.onMessage(data => messages.push(JSON.parse(data.toString())));
    });

    await page.goto('/?set=tdm&colors=u');
    const builder = page.getByRole('tab', { name: 'Pool builder' });
    const button = (name: string) => page.getByRole('button', { name, exact: true });
    const start = button('Start game');
    await builder.click();
    await expect(page.getByText('Maindeck (40)')).toBeVisible();
    await button('Deal another pool').click();
    await expect.poll(() => deals).toBe(2);
    await button('Move one Opt to sideboard').click();
    await expect(start).toBeDisabled();
    await expect(page.getByText('Sideboard (4)')).toBeVisible();
    await expect(page.getByRole('table', { name: 'Mana curve' }).getByRole('cell')).toHaveText(['0', '2', '0', '20', '0', '0', '0']);
    await button('Reset to 7-win build').click();
    await expect(start).toBeEnabled();
    await button('Move one Opt to sideboard').click();
    await button('Move one Water Elemental to maindeck').click();
    await button('Add Plains').click();
    await expect(start).toBeDisabled();
    await button('Remove Island').click();
    await button('Save to My decks').click();

    const source = '16 Island\n2 Opt\n1 Plains\n1 Water Elemental\n20 Wind Drake\nSideboard\n2 Opt\n1 Water Elemental\n';
    await page.getByRole('tab', { name: 'My decks (1)' }).click();
    await expect(page.getByText('40 main · 3 side')).toBeVisible();
    expect(await page.evaluate(() => JSON.parse(localStorage.getItem('academy.imported-decks')!)[0].source)).toBe(source);
    await builder.click();
    if (mirror) await page.getByLabel("Manabot's deck").selectOption('mirror');
    await start.click();
    await expect.poll(() => messages[0]).toMatchObject({
      type: 'new_game',
      config: { deck_import: { hero: { source } }, villain_deck: mirror ? 'mirror' : 'pool:tdm' },
    });
    expect(deals).toBe(2);
  });
}

test('build a Sealed deck from zero and submit the remaining pool as sideboard', async ({ page }) => {
  await page.route('**/api/mode', route => route.fulfill({ json: { mode: 'hosted' } }));
  await page.route('**/api/opponents', route => route.fulfill({ json: { opponents: [] } }));
  await page.route('**/api/sample-review', route => route.fulfill({ json: {} }));
  await page.route('**/api/deck-pools', route => route.fulfill({ json: { pools: [
    { id: 'held-out', key: 'pool:held-out', set_code: 'TLA', label: 'Avatar', count: 10 },
    { id: 'tdm', key: 'pool:tdm', set_code: 'TDM', label: 'Tarkir', count: 20, sealed_count: 1 },
  ] } }));
  await page.route('**/api/deck-pools/tdm/sealed', route => route.fulfill({ json: {
    name: 'TDM Sealed', main: [], sideboard: [...sample.main.slice(1), sample.sideboard[1]], dropped_copies: 2,
  } }));
  const messages: unknown[] = [];
  await page.routeWebSocket('**/ws/play', socket => {
    socket.onMessage(data => messages.push(JSON.parse(data.toString())));
  });

  await page.goto('/?colors=R');
  const tab = page.getByRole('tab', { name: 'Sealed pool' });
  await tab.click();
  await expect(page.getByLabel('Sealed set')).toHaveValue('pool:tdm');
  await expect(page.getByTestId('hosted-color-pips')).toHaveCount(0);
  await expect(page.getByText('2 unsupported copies removed.')).toBeVisible();
  await expect(page.getByText('Remaining pool (25)')).toBeVisible();
  const start = page.getByTestId('hosted-start');
  await expect(start).toBeDisabled();
  const button = (name: string) => page.getByRole('button', { name, exact: true });
  await button('Move one Opt to maindeck').click();
  await button('Clear deck').click();
  await expect(page.getByText('Maindeck (0)')).toBeVisible();
  for (const [name, copies] of [['Opt', 3], ['Wind Drake', 20]] as const) {
    for (let i = 0; i < copies; i++) await button(`Move one ${name} to maindeck`).click();
    await expect(button(`Move one ${name} to maindeck`)).toHaveCount(0);
  }
  for (let i = 0; i < 16; i++) await button('Add Island').click();
  await expect(start).toBeDisabled();
  await button('Add Island').click();
  await expect(start).toBeEnabled();
  await button('Add Island').click();
  await expect(start).toBeDisabled();
  await button('Remove Island').click();
  await page.getByRole('tab', { name: 'My decks' }).click();
  await tab.click();
  await expect(page.getByText('Maindeck (40)')).toBeVisible();
  await expect(page.getByLabel("Manabot's deck").locator('option')).toHaveCount(2);
  await start.click();
  await expect.poll(() => messages[0]).toMatchObject({
    type: 'new_game',
    config: {
      deck_import: { hero: { name: 'TDM Sealed', source: '17 Island\n3 Opt\n20 Wind Drake\nSideboard\n2 Water Elemental\n' } },
      villain_deck: 'pool:tdm',
    },
  });
});
