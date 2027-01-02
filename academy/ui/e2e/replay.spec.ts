import { expect, test, type Page } from '@playwright/test';

async function openGameFromHistory(page: Page) {
  // Record a short, repeatable prefix with a visible board change. History can
  // also contain freshly started games that have only one replay position.
  await page.goto('/?hero=ur_lessons&villain=gw_allies');
  await expect(page.getByTestId('connection-badge')).toHaveText('connected');
  await page.getByTestId('opponent-select').selectOption('passive');
  await page.getByRole('combobox', { name: 'Deal mode', exact: true }).selectOption('repeat');
  await page.getByLabel('Seed', { exact: true }).fill('11');
  await page.getByRole('button', { name: 'Start game', exact: true }).click();
  await page.getByTestId('action-option').filter({ hasText: 'Keep hand' }).click();
  await page.locator('[data-testid="action-option"][data-action-type="PRIORITY_PLAY_LAND"]').first().click();
  const board = page.getByTestId('game-board');
  await expect(board.getByTestId('board-card').first()).toBeVisible();
  const game = new URL(page.url()).searchParams.get('game');
  expect(game).toBeTruthy();

  await page.goto(`/games?q=${encodeURIComponent(game!)}`);
  await page.getByRole('link', { name: `Replay game ${game}`, exact: true }).click({ timeout: 15_000 });
  await expect(board).toBeVisible({ timeout: 15_000 });
  return board;
}

test('replay lists recordings and steps through positions on the board', async ({ page }) => {
  const pageErrors: string[] = [];
  page.on('pageerror', (error) => pageErrors.push(error.message));

  const board = await openGameFromHistory(page);

  const positionCounter = page.getByTestId('position-counter');
  await expect(positionCounter).toHaveText(/Position \d+ \/ \d+/);

  // Stepping must move the position counter and re-render the board. Adjacent
  // positions occasionally share an identical board (e.g. back-to-back priority
  // passes), so require the counter to track every click and the board to
  // change at least once across a handful of steps.
  const counterText = (await positionCounter.textContent()) ?? '';
  const totalPositions = Number(/\/ (\d+)$/.exec(counterText)?.[1] ?? '0');
  const initialPosition = Number(/Position (\d+)/.exec(counterText)?.[1] ?? '1');
  expect(totalPositions).toBeGreaterThan(1);
  const lastStep = Math.min(initialPosition + 5, totalPositions);

  const boardSnapshots = new Set<string>([await board.innerHTML()]);
  const next = page.getByRole('button', { name: 'Next', exact: true });
  for (let step = initialPosition + 1; step <= lastStep; step += 1) {
    await next.click();
    await expect(positionCounter).toHaveText(new RegExp(`Position ${step} / \\d+`));
    boardSnapshots.add(await board.innerHTML());
  }
  expect(
    boardSnapshots.size,
    'replay board never changed across positions (frozen DOM?)',
  ).toBeGreaterThan(1);

  expect(pageErrors, `page errors: ${pageErrors.join('\n')}`).toEqual([]);
});

test('replay animate mode walks move beats with the table walk bar and returns cleanly to step mode', async ({ page }) => {
  const pageErrors: string[] = [];
  page.on('pageerror', (error) => pageErrors.push(error.message));

  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await openGameFromHistory(page);

  const stepBtn = page.locator('[data-testid=replay-mode] [data-mode=step]');
  const animateBtn = page.locator('[data-testid=replay-mode] [data-mode=animate]');
  await expect(stepBtn).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByTestId('walk-bar')).toHaveCount(0);

  await animateBtn.click();
  await expect(animateBtn).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByTestId('walk-bar')).toBeVisible();
  expect(new URL(page.url()).searchParams.get('animate')).toBe('1');

  // Switch back to Step mode: walk-bar clears and URL drops animate=1.
  await stepBtn.click();
  await expect(stepBtn).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByTestId('walk-bar')).toHaveCount(0);
  expect(new URL(page.url()).searchParams.get('animate')).toBeNull();

  expect(pageErrors, `page errors: ${pageErrors.join('\n')}`).toEqual([]);
});

async function openSampleReview(page: Page) {
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
  // The regular Play test server runs in full mode. Only the Hub needs hosted setup.
  if (process.env.ACADEMY_MODE !== 'hosted') {
    await page.route('**/api/mode', route => route.fulfill({ json: { mode: 'hosted' } }));
    await page.route('**/api/opponents', route => route.fulfill({
      json: { opponents: [], default_opponent: 'random' },
    }));
  }
  await page.goto('/');
  const sample = page.getByRole('link', { name: 'See a reviewed game', exact: true });
  await expect(sample).toBeVisible({ timeout: 15_000 });
  await sample.click();
  const sheet = page.getByTestId('review-sheet');
  await expect(sheet).toBeVisible({ timeout: 15_000 });
  return sheet;
}

test('Review identifies the recorded hosted opponent mode', async ({ page }) => {
  await page.route('**/api/traces/*/recording*', async route => {
    const response = await route.fetch();
    const index = await response.json();
    await route.fulfill({ response, json: { ...index, hosted_mode: 'neural_search', decklists: 'open' } });
  });
  const sheet = await openSampleReview(page);
  await expect(page.getByTestId('deck-names')).toContainText('Manabot (Neural + Search)');
  await expect(sheet).toContainText('Open decklists');
});

for (const colorScheme of ['light', 'dark'] as const) {
  test(`sample review compares a human play with Manabot and returns from its line in ${colorScheme} mode`, async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.emulateMedia({ colorScheme });
    const starts: string[] = [];
    page.on('request', request => {
      if (request.method() === 'POST' && request.url().endsWith('/analyses')) starts.push(request.url());
    });
    const sheet = await openSampleReview(page);
    await expect(page).toHaveURL(/\/replay\?.*review=1/);
    await expect(sheet.getByTestId('review-agreement')).toContainText('33 of 45');
    const activation = 'Activate Omashu City: {4}, {T}, Sacrifice this: Draw a card';
    const moment = sheet.getByTestId('review-moment-item').filter({ hasText: 'Activate Omashu City' });
    await expect(moment).toContainText('40% → 70%');
    await expect(moment.locator('.moment-move')).toHaveAttribute('title', activation);
    await expect(moment).toContainText('+30 pp');
    await moment.click();
    await expect(moment).toHaveAttribute('aria-current', 'step');
    await expect(page.getByTestId('decision-comparison')).toContainText("Cast Beifong's Bounty Hunters");
    await expect(page.getByTestId('decision-comparison').getByTitle(activation)).toBeVisible();
    await expect(page.getByTestId('action-option').filter({ hasText: 'Activate Omashu City' })).toHaveAccessibleName(/Omashu City.*Sacrifice this: Draw a card/);
    await expect(page.getByTestId('game-log').getByTitle(activation)).toBeVisible();
    const position = page.url();
    await sheet.getByRole('button', { name: 'See its line' }).click();
    const line = page.getByTestId('agent-line');
    await expect(line).toBeVisible();
    await line.getByRole('button', { name: 'Next', exact: true }).click();
    await expect(line.getByTestId('line-move').nth(1)).toHaveAttribute('aria-current', 'step');
    await line.getByTestId('line-return').click();
    await expect(line).toBeHidden();
    await expect(moment).toHaveAttribute('aria-current', 'step');
    await expect(page).toHaveURL(position);
    expect(starts).toEqual([]);
  });
}

test('review floats below 1120px without resizing the board or transport', async ({ page }) => {
  await page.setViewportSize({ width: 1120, height: 768 });
  const sheet = await openSampleReview(page);
  const sidebar = page.getByTestId('reference-sidebar');
  const board = page.getByTestId('game-board');
  const transport = page.getByTestId('replay-transport');
  const toggle = page.getByTestId('toggle-review-sheet');
  await expect(sidebar).toHaveCSS('width', '272px');
  expect(await board.boundingBox()).toMatchObject({ x: 272, width: 598 });
  await page.keyboard.press('Escape');
  await expect(sheet).toBeVisible();

  await page.setViewportSize({ width: 1119, height: 768 });
  await expect(sidebar).toHaveCSS('position', 'absolute');
  expect(await sidebar.boundingBox()).toEqual({ x: 0, y: 40, width: 320, height: 728 });
  const layout = () => Promise.all([board.boundingBox(), transport.boundingBox()]);
  const open = await layout();
  for (const box of open) expect(box).toMatchObject({ x: 0, width: 869 });

  const hide = sheet.getByRole('button', { name: 'Hide', exact: true });
  await hide.press('Escape');
  await expect(sheet).toBeHidden();
  await expect(toggle).toBeFocused();
  expect(await layout()).toEqual(open);

  await toggle.click();
  await page.getByTestId('keys-hint').click();
  await expect(page.getByTestId('keys-sheet')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('keys-sheet')).toBeHidden();
  await hide.click();
  await expect(sheet).toBeHidden();
  await expect(toggle).toBeFocused();
});

test('the review slide-over stays above the game result', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 });
  const sheet = await openSampleReview(page);
  await page.keyboard.press('End');
  const result = page.getByTestId('result-card');
  await expect(result).toBeVisible();
  const box = (await result.boundingBox())!;
  const overlap = { x: box.x + 10, y: box.y + box.height / 2 };
  const sheetOnTop = await sheet.evaluate((element, { x, y }) =>
    element.contains(document.elementFromPoint(x, y)), overlap);
  expect(sheetOnTop).toBe(true);
});

test('a shared review reopens the selected decision and plays on from there', async ({ page }) => {
  const openedPositions: string[] = [];
  page.on('request', request => {
    const match = new URL(request.url()).pathname.match(/^\/api\/traces\/[^/]+\/positions\/([^/]+)$/);
    if (match) openedPositions.push(decodeURIComponent(match[1]));
  });
  const sheet = await openSampleReview(page);
  const playOn = page.getByTestId('play-on');
  await expect(page.getByTestId('position-counter')).toHaveText(/^Position 1 \/ \d+$/);
  await expect(page).toHaveURL(url => url.searchParams.has('position'));
  expect(openedPositions).toEqual([new URL(page.url()).searchParams.get('position')]);
  // Manabot kept first. The first playable human choice is one jump from Home.
  await expect(playOn).toHaveCount(0);
  const nextDecision = page.getByRole('button', { name: 'Next decision', exact: true });
  await nextDecision.click();
  await expect(playOn).toBeVisible();
  const firstDecision = await playOn.getAttribute('href');
  await nextDecision.click();
  await expect(playOn).not.toHaveAttribute('href', firstDecision!);
  await expect(playOn).toBeVisible();
  const decision = await playOn.getAttribute('href');
  const event = new URL(decision!, page.url()).searchParams.get('event');
  expect(event).toMatch(/^\d+$/);
  await expect(page).toHaveURL(url => url.searchParams.get('position') === `choice:${event}`);
  const current = new URL(page.url());
  await sheet.getByRole('button', { name: 'Copy link' }).click();
  await expect(sheet.getByRole('button', { name: 'Copied' })).toBeVisible();
  const link = new URL(await page.evaluate(() => navigator.clipboard.readText()));
  expect(link.origin).toBe(current.origin);
  expect(Object.fromEntries(link.searchParams)).toEqual({
    trace: current.searchParams.get('trace'), review: '1', position: current.searchParams.get('position'),
  });

  await page.keyboard.press('Home');
  await expect(playOn).toHaveCount(0);
  await page.goto(link.href);
  await expect(sheet).toBeVisible();
  await expect(playOn).toHaveAttribute('href', decision!);
  const turn = await page.getByTestId('turn-number').textContent();
  await playOn.click();
  await page.getByTestId('start-played-from').click();
  await expect(page.getByTestId('action-option').first()).toBeEnabled({ timeout: 15_000 });
  await expect(page.getByTestId('turn-number')).toHaveText(turn!);

  // A live game id grants resume access, and closed lists stay private.
  const active = new URL(page.url()).searchParams.get('game');
  await page.goto(`/replay?trace=${active}&review=1`);
  await expect(sheet).toBeVisible();
  await expect(sheet.getByRole('button', { name: 'Copy link' })).toHaveCount(0);
  await expect(sheet.getByText('Decklists', { exact: true })).toHaveCount(0);
  await expect(playOn).toHaveCount(0);
});

test('post-game decklists copy and save the selected main deck and sideboard', async ({ page }) => {
  const sheet = await openSampleReview(page);
  const panel = sheet.getByRole('tabpanel');
  await expect(panel).toHaveCount(0);
  await sheet.getByText('Decklists', { exact: true }).click();
  await expect(panel.getByRole('heading')).toHaveText('TLA Trophy · BRG · 8d284f07');
  await sheet.getByRole('tab', { name: 'Yours' }).press('ArrowRight');
  await expect(sheet.getByRole('tab', { name: 'Manabot’s' })).toHaveAttribute('aria-selected', 'true');
  await expect(panel.getByRole('heading')).toHaveText('TLA Trophy · UR · 10aa3ce6');
  await expect(panel.getByRole('table', { name: 'Main deck · 40' })).toContainText('Giant Koi');
  await expect(panel.getByRole('table', { name: 'Sideboard · 15' })).toContainText('Boomerang Basics');
  await panel.getByRole('button', { name: 'Copy list' }).click();
  await expect(panel.getByRole('button', { name: 'Copied' })).toBeVisible();
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  expect(copied).toContain('9 Island\n');
  expect(copied).toContain("Sideboard\n1 Beetle-Headed Merchants\n1 Bender's Waterskin\n");
  // A shared game can use the same name as a different list in this browser.
  await page.evaluate(() => localStorage.setItem('academy.imported-decks', JSON.stringify([
    { id: 'tla-trophy-ur-10aa3ce6', name: 'TLA Trophy · UR · 10aa3ce6', filename: 'mine.txt', source: '40 Island\n' },
  ])));
  await panel.getByRole('button', { name: 'Save to My decks' }).click();
  await expect(panel.getByRole('button', { name: 'Saved to My decks' })).toBeVisible();
  await sheet.getByRole('tab', { name: 'Yours' }).click();
  await expect(panel.getByRole('button', { name: 'Save to My decks' })).toBeVisible();
  await sheet.getByRole('link', { name: 'New game' }).click();
  await page.getByRole('tab', { name: 'My decks (2)' }).click();
  await expect(page.getByRole('radio', { name: '2 · TLA Trophy · UR · 10aa3ce6' })).toBeChecked();
  const saved = await page.evaluate(() => JSON.parse(localStorage.getItem('academy.imported-decks')!));
  expect(saved[0].source).toBe(copied);
  expect(saved[1].source).toBe('40 Island\n');
  await page.getByTestId('hosted-opponent-deck').selectOption('mirror');
  await page.getByTestId('hosted-start').click();
  await expect(page.getByTestId('action-option').first()).toBeEnabled({ timeout: 15_000 });
});
