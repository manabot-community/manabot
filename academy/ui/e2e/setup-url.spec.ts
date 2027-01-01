import { expect, test } from '@playwright/test';

test('a shared setup takes precedence over resume and copies the edited matchup', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await page.addInitScript(() => localStorage.setItem('academy.game', 'unfinished'));
  await page.route('**/api/mode', route => route.fulfill({ json: { mode: 'hosted' } }));
  await page.route('**/api/opponents', route => route.fulfill({ json: {
    opponents: [{ name: 'Fixture', available: true, supports_search: true, sha256: 'fixture' }],
    default_opponent: 'policy:fixture',
  } }));
  await page.route('**/api/sample-review', route => route.fulfill({ json: {} }));
  await page.route('**/api/deck-pools', route => route.fulfill({ json: { pools: [
    { key: 'pool:held-out', set_code: 'TLA', label: 'Avatar', count: 10 },
    { key: 'pool:tarkir', set_code: 'TDM', label: 'Tarkir', count: 20, colors: { UR: 3 } },
    { key: 'pool:final', set_code: 'FIN', label: 'Final Fantasy', count: 12 },
  ] } }));
  const messages: unknown[] = [];
  await page.routeWebSocket('**/ws/play', socket => {
    socket.onMessage(data => messages.push(JSON.parse(data.toString())));
  });

  await page.goto('/?set=tdm&colors=ru&order=draw');
  await expect(page.getByTestId('hosted-color-summary')).toContainText('3 matching trophies');
  await page.getByTestId('hosted-opponent').click();
  const bot = page.getByLabel('Opponent mode');
  await expect(bot).toHaveValue('neural');
  await bot.selectOption({ label: 'Neural + Search' });
  await page.getByTestId('hosted-opponent-deck').selectOption('other_pool');
  await page.getByLabel('Opponent format').selectOption('pool:final');
  await page.getByRole('button', { name: 'Copy setup link' }).click();
  await expect(page.getByRole('button', { name: 'Copied link' })).toBeVisible();
  const link = await page.evaluate(() => navigator.clipboard.readText());
  expect(link).toBe(new URL(page.url()).origin + '/?set=TDM&colors=UR&opponent=FIN&order=draw&bot=search');

  await page.goto(link);
  await expect(page.getByLabel('Opponent format')).toHaveValue('pool:final');
  await expect(page.getByTestId('hosted-opponent')).toContainText('Neural + Search');
  await page.getByTestId('hosted-start').click();
  await expect.poll(() => messages[0]).toMatchObject({
    type: 'new_game',
    config: { hosted_mode: 'neural_search', decklists: 'open', hero_deck: 'pool:tarkir?colors=UR', villain_deck: 'pool:final', human_seat: 1 },
  });
  expect(messages[0]).not.toHaveProperty('config.mirror');
});
