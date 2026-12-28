import { expect, test, type Page } from '@playwright/test';

test.use({ actionTimeout: 10_000, viewport: { width: 1280, height: 800 } });

const SHOTS = '../../.runs/qa/pitfight';

function collectErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('console', message => {
    if (message.type() === 'error' && !message.text().includes('favicon')) errors.push(message.text());
  });
  return errors;
}

/** The page fits the window: nothing scrolls at the chosen viewport. */
async function expectNoPageScroll(page: Page): Promise<void> {
  const overflow = await page.evaluate(() => document.scrollingElement!.scrollHeight - window.innerHeight);
  expect(overflow).toBeLessThanOrEqual(1);
}

async function startBattle(page: Page): Promise<string> {
  await expect(page.getByTestId('connection-badge')).toHaveText('connected', { timeout: 15_000 });
  await page.getByTestId('start-pitfight').click();
  await expect(page.getByTestId('game')).toBeVisible({ timeout: 30_000 });
  await expect(page.locator('main')).not.toHaveAttribute('data-game', '');
  return (await page.locator('main').getAttribute('data-game'))!;
}

const offers = (page: Page) => page.locator('[data-testid="action-option"]:enabled');

/** Make one choice (a pass when one is offered) and wait for the next stop. */
async function decide(page: Page): Promise<void> {
  await expect(offers(page).first()).toBeVisible({ timeout: 30_000 });
  const seq = await page.locator('main').getAttribute('data-update-seq');
  const pass = offers(page).and(page.locator('[data-action-type="PRIORITY_PASS_PRIORITY"]'));
  await (await pass.count() ? pass.first() : offers(page).first()).click();
  await expect(page.locator('main')).not.toHaveAttribute('data-update-seq', seq!);
  await expect(offers(page).first().or(page.getByTestId('game-result'))).toBeVisible({ timeout: 30_000 });
}

/** Pitfight battles are 10-life, few-card games: passing ends them in a few turns. */
async function playToEnd(page: Page): Promise<void> {
  for (let decision = 0; decision < 300; decision++) {
    await expect(offers(page).first().or(page.getByTestId('game-result'))).toBeVisible({ timeout: 30_000 });
    if (await page.getByTestId('game-result').count()) return;
    await decide(page);
  }
  throw new Error('Pitfight battle did not complete');
}

test('a Round 1 deep link starts in one click, resumes after reload and ends with the fight facts', async ({ page }) => {
  test.setTimeout(240_000);
  const errors = collectErrors(page);
  await page.goto('/?pitfight=round1');
  await expect(page.getByTestId('pitfight-setup')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Round 1 · Stage 3' })).toHaveAttribute('aria-pressed', 'true');
  const game = await startBattle(page);
  await expect(page.getByTestId('deck-names')).toContainText('Pitfight');
  // The bot's opening hand is backs, and a Fight offers no Open hands or Swap sides mid-game.
  await expect(page.locator('[data-testid="hand-ribbon"][data-ribbon="top"]').getByTestId('card-back')).toHaveCount(3);
  await page.getByTestId('game-menu').click();
  await expect(page.getByTestId('open-hands')).toHaveCount(0);
  await page.getByTestId('game-menu').click();
  await expectNoPageScroll(page);
  await page.screenshot({ path: `${SHOTS}/e2e-round1-board.png` });

  await decide(page);
  await page.reload();
  await expect(page.getByTestId('game')).toBeVisible({ timeout: 30_000 });
  await expect(page.locator('main')).toHaveAttribute('data-game', game);
  await expect(page.getByTestId('deck-names')).toContainText('Pitfight');

  await playToEnd(page);
  await expect(page.getByTestId('game-result')).toHaveText(/^(You win|Heuristic wins|Draw)$/);
  const facts = page.getByTestId('pitfight-result');
  await expect(facts).toContainText('Poison:');
  await expect(facts).toContainText('Treasures left:');
  await expect(page.getByTestId('game-result-action')).toHaveText('Rematch');
  await expectNoPageScroll(page);
  await page.screenshot({ path: `${SHOTS}/e2e-round1-result.png` });

  // Rematch deals the same battle again; Edit setup returns to the Pitfight tab.
  await page.getByTestId('game-result-action').click();
  await expect(page.locator('main')).not.toHaveAttribute('data-game', game, { timeout: 30_000 });
  await expect(page.getByTestId('deck-names')).toContainText('Pitfight');
  await page.getByTestId('game-menu').click();
  await page.getByTestId('new-game').click();
  await expect(page.getByTestId('pitfight-setup')).toBeVisible();

  // History names the battle without the bot's build; its Replay offers no fork.
  await page.goto('/games');
  const row = page.getByTestId('game-history-row').filter({ has: page.locator(`a[aria-label="Replay game ${game}"]`) });
  await expect(row).toContainText('Pitfight');
  await expect(row).not.toContainText('Mantis Rider');
  await page.goto(`/replay?trace=${encodeURIComponent(game)}`);
  await expect(page.getByTestId('game')).toBeVisible({ timeout: 30_000 });
  await expect(page.getByTestId('play-on')).toHaveCount(0);

  expect(errors).toEqual([]);
});

test('an edited opening hand is checked by the engine before the battle starts', async ({ page }) => {
  await page.goto('/?pitfight=round1');
  await expect(page.getByTestId('pitfight-setup')).toBeVisible();
  await page.getByText('Edit your opening hand and basics').click();
  const second = page.getByLabel('Hand card 2');
  await second.fill('Bonecrusher Giant');
  await second.press('Enter');
  await second.blur();
  const verdict = page.getByTestId('pitfight-verdict');
  await expect(verdict.locator('.verdict-error')).toBeVisible();
  await expect(page.getByTestId('start-pitfight')).toBeDisabled();
  await page.screenshot({ path: `${SHOTS}/e2e-setup-invalid.png` });

  await second.fill('Lightning Bolt');
  await second.blur();
  await page.getByLabel('Basic land 1').selectOption('Plains');
  await expect(verdict).toHaveText('Your build is legal for this battle.');
  await startBattle(page);
  await decide(page);
});

test('Carryover keeps the bot\'s face-down Upgrade a card back, and shows your own only to you', async ({ page }) => {
  test.setTimeout(240_000);
  await page.goto('/?pitfight=carryover&build=a');
  await expect(page.getByTestId('pitfight-carried')).toContainText('Upgrade naming Goldspan Dragon');
  await startBattle(page);
  const backs = page.getByTestId('plate-face-down');
  await expect(backs).toHaveCount(1);
  await page.getByRole('button', { name: 'Command: 1. Show cards' }).click();
  const command = page.getByRole('dialog', { name: 'Your command' });
  await expect(command.getByRole('button', { name: "Muzzio's Preparations" })).toContainText('chosen card name Goldspan Dragon');
  await command.getByRole('button', { name: /Close/ }).click();
  await expect(backs).toHaveAttribute('aria-label', '1 face-down card in the command zone');
  await expect(page.getByTestId('game')).not.toContainText('Immediate Action');
  await playToEnd(page);
  await expect(page.getByTestId('pitfight-result')).toContainText('kept 1 Upgrade face down');
  await expect(page.getByTestId('pitfight-result')).not.toContainText('Immediate Action');
  await expect(page.getByTestId('pitfight-result')).toContainText('Goldspan Dragon');

  await page.getByTestId('game-result-new').click();
  await page.getByRole('radio', { name: /Build B/ }).check();
  await expect(page.getByTestId('pitfight-carried')).toContainText('Face-down Upgrade naming Great Sable Stag');
  await startBattle(page);
  await expect(page.getByTestId('plate-own-face-down')).toContainText('only you see it');
  await expect(page.getByTestId('plate-face-down')).toHaveCount(0);
});
