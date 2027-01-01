import { expect, test } from '@playwright/test';
import gauntlet from '../../../managym/academy/packs/constructed-gauntlet.json' with { type: 'json' };

test.use({ viewport: { width: 1280, height: 800 } });

test.beforeEach(async ({ page }) => {
  await page.route('**/api/mode', route => route.fulfill({ json: { mode: 'hosted' } }));
  await page.route('**/api/sample-review', route => route.fulfill({ json: {} }));
});

test('editing a 60-card list keeps an explicit mirror choice and clears the Gauntlet deck', async ({ page }) => {
  const messages: unknown[] = [];
  await page.routeWebSocket('**/ws/play', socket => {
    socket.onMessage(data => messages.push(JSON.parse(data.toString())));
  });
  await page.goto('/?tab=import');
  const mode = page.getByLabel("Manabot's deck");
  const source = page.getByTestId('hosted-import-panel').locator('textarea');
  await source.fill('59 Island\nSideboard\n1 Forest');
  await expect(mode).toHaveValue('mirror');
  await source.fill('60 Island');
  await expect(mode).toHaveValue('gauntlet');
  await mode.selectOption('mirror');
  await source.fill('60 Forest');
  await expect(page.getByTestId('deck-groups')).toContainText('60 Forest');
  await expect(mode).toHaveValue('mirror');
  await page.getByTestId('hosted-start').click();
  await expect.poll(() => messages[0]).toMatchObject({
    type: 'new_game', config: { villain_deck: 'mirror' },
  });
  expect(messages[0]).not.toHaveProperty('config.deck_import.villain');
});

test('hosted imports and saved decks can play the selected Gauntlet list', async ({ page }, testInfo) => {
  const starts: unknown[] = [];
  page.on('websocket', socket => socket.on('framesent', event => {
    const message = JSON.parse(String(event.payload));
    if (message.type === 'new_game') starts.push(message.config);
  }));

  await page.goto('/?tab=import');
  const mode = page.getByLabel("Manabot's deck");
  const opponent = page.getByRole('combobox', { name: 'Gauntlet opponent' });
  const source = page.getByTestId('hosted-import-panel').locator('textarea');
  await source.fill('40 Island\nSideboard\n20 Forest');
  await expect(page.getByTestId('deck-inspection')).toContainText('40 main');
  await expect(mode).toHaveValue('same_pool');
  await page.getByRole('button', { name: 'Mono-Red Burn' }).click();
  await expect(mode).toHaveValue('gauntlet');
  await expect(opponent.locator('option')).toHaveText(gauntlet.map(d => `${d.archetype} · ${d.format}`));
  const hero = await source.inputValue();
  await page.getByRole('button', { name: 'Save to My decks' }).click();
  await page.getByRole('tab', { name: '17Lands Limited' }).click();
  await expect(mode).toHaveValue('same_pool');
  await page.getByRole('tab', { name: 'My decks (1)' }).click();
  await expect(mode).toHaveValue('gauntlet');

  await mode.selectOption('mirror');
  await expect(opponent).toHaveCount(0);
  await mode.selectOption({ label: 'Gauntlet' });
  const deck = gauntlet.at(-1)!;
  await opponent.selectOption({ label: `${deck.archetype} · ${deck.format}` });
  await expect(page.getByRole('link', { name: `${deck.source} · ${deck.event}` })).toHaveAttribute('href', deck.source_url);
  const credit = page.locator('p').filter({ has: page.getByText(deck.date) });
  await expect(credit).toContainText(`#${deck.placement}`);
  if (deck.pilot) await expect(credit).toContainText(deck.pilot);
  for (const colorScheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' });
    await page.evaluate(() => document.fonts.ready);
    await page.screenshot({ path: testInfo.outputPath(`gauntlet-${colorScheme}.png`) });
  }

  await page.getByTestId('hosted-start').click();
  await expect.poll(() => starts[0]).toMatchObject({
    decklists: 'open',
    hosted_mode: 'neural',
    deck_import: {
      hero: { source: hero },
      villain: { name: `${deck.archetype} · ${deck.format}`, source: deck.lines.join('\n') + '\n' },
    },
  });
  await expect(page.getByTestId('action-option').first()).toBeEnabled({ timeout: 15_000 });
  await page.getByTestId('plate-deck-toggle-opponent').click();
  const tracker = page.getByTestId('deck-tracker-opponent');
  await expect(tracker).toContainText('unseen');
  const sideboard = deck.lines.indexOf('Sideboard');
  await expect(tracker.getByTestId('tracker-row')).toHaveCount(sideboard);
  await expect(tracker.getByTestId('tracker-hand')).toHaveCount(sideboard);
  await expect(tracker.getByTestId('tracker-sideboard-row')).toHaveCount(deck.lines.length - sideboard - 1);
  await expect(tracker).toContainText(deck.lines[0].replace(/^\d+ /, ''));
});
