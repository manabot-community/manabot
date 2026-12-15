import { expect, test, type Page } from '@playwright/test';
import type { ExperienceFrame } from '../src/lib/types';

/** Setup with the matchup named, so first-visit defaults do not choose one. */
const SETUP = '/?hero=ur_lessons&villain=gw_allies';

// Real native admission; no mocked card registry or setup service.
test('correct a file, start a novel deck and reconnect to its pending decision', async ({ page }) => {
  await page.goto(SETUP);
  await expect(page.getByTestId('connection-badge')).toHaveText('connected');
  await page.getByText('Import decklist files', { exact: true }).click();
  await page.getByLabel('Use imported decks for the next game').check();
  await page.getByLabel('Your deck file', { exact: true }).setInputFiles({
    name: 'my-deck.txt', mimeType: 'text/plain',
    buffer: Buffer.from('\ufeff# retained source\n10 Forest\n0 Mountain'),
  });
  await page.getByLabel('Opponent deck file', { exact: true }).setInputFiles({
    name: 'opponent.txt', mimeType: 'text/plain', buffer: Buffer.from('20 Island'),
  });
  await page.getByRole('button', { name: 'Check decklists', exact: true }).click();
  await expect(page.getByText(/Your deck, line 3: Quantity/)).toBeVisible();
  await expect(page.getByLabel('Your deck source', { exact: true })).toHaveValue('\ufeff# retained source\n10 Forest\n0 Mountain');
  await page.getByLabel('Your deck source', { exact: true }).fill('# retained source\n10 Forest\n10 Mountain\nSideboard\n1 Kaheera, the Orphanguard');
  await page.getByRole('button', { name: 'Check decklists', exact: true }).click();
  await expect(page.getByText(/Ready — development-v1/)).toBeVisible();
  await page.getByTestId('opponent-select').selectOption('passive');
  await page.getByRole('button', { name: 'Start game', exact: true }).first().click();
  const reveal = page.getByRole('button', { name: 'Reveal Kaheera, the Orphanguard as your companion', exact: true });
  await expect(reveal).toBeVisible();
  const revision = await page.locator('main').getAttribute('data-frame-revision');
  const choices = await page.getByTestId('action-option').allTextContents();
  await page.reload();
  await expect(page.getByTestId('connection-badge')).toHaveText('connected');
  await expect(page.locator('main')).toHaveAttribute('data-frame-revision', revision!);
  await expect(page.getByTestId('action-option')).toHaveText(choices);
  await reveal.click();
  await expect(page.locator('main')).not.toHaveAttribute('data-frame-revision', revision!);
  await expect(page.getByRole('region', { name: 'Your plate' })).toContainText('Companion · Kaheera, the Orphanguard');
});

const KAHEERA = 'Kaheera, the Orphanguard';
const TAKE = `Put ${KAHEERA} into your hand for {3}`;

async function importDecks(page: Page, hero: string, opponent: string): Promise<void> {
  await page.getByText('Import decklist files', { exact: true }).click();
  await page.getByLabel('Use imported decks for the next game').check();
  await page.getByLabel('Your deck file', { exact: true }).setInputFiles({ name: 'hero.txt', mimeType: 'text/plain', buffer: Buffer.from(hero) });
  await page.getByLabel('Opponent deck file', { exact: true }).setInputFiles({ name: 'opponent.txt', mimeType: 'text/plain', buffer: Buffer.from(opponent) });
  await page.getByRole('button', { name: 'Check decklists', exact: true }).click();
  await expect(page.getByText(/Ready — development-v1/)).toBeVisible();
}

/** Plays lands and passes until a choice matching `until` is offered. */
async function playUntil(page: Page, until: RegExp): Promise<void> {
  const rows = page.getByTestId('action-option');
  for (let i = 0; i < 120; i += 1) {
    if (await page.locator('[data-testid=walk-bar][data-walking=true]').count()) {
      await page.keyboard.press('Space');
      await expect(page.getByTestId('walk-bar')).toHaveAttribute('data-walking', 'false');
    }
    await expect(rows.first()).toBeEnabled({ timeout: 30_000 });
    const labels = (await rows.allTextContents()).map(label => label.trim());
    if (labels.some(label => until.test(label))) return;
    let pick = labels.findIndex(label => /Reveal Kaheera|Keep hand|Play (Forest|Mountain|Plains)/.test(label));
    if (pick < 0) pick = labels.findIndex(label => /Pass priority|Decline|do not/.test(label));
    const revision = Number(await page.locator('main').getAttribute('data-frame-revision'));
    await rows.nth(Math.max(0, pick)).click();
    await expect.poll(async () => Number(await page.locator('main').getAttribute('data-frame-revision')), { timeout: 30_000 }).toBeGreaterThan(revision);
  }
  throw new Error(`never offered ${until}`);
}

declare global {
  interface Window { __companion: { frame: ExperienceFrame | null } }
}

/** Keeps the latest frame the page receives, to read what the engine sent. */
async function track(page: Page): Promise<void> {
  await page.addInitScript(() => {
    localStorage.setItem('academy.auto-tap', 'off');
    window.__companion = { frame: null };
    const Native = window.WebSocket;
    class Tracked extends Native {
      constructor(url: string | URL, protocols?: string | string[]) {
        super(url, protocols);
        this.addEventListener('message', event => {
          const payload = JSON.parse(String(event.data));
          const frame = payload.recovery?.frame ?? payload.update?.frame;
          if (frame) window.__companion.frame = frame;
        });
      }
    }
    window.WebSocket = Tracked;
  });
}

test('a declared companion is a plate card both seats inspect, and taking it is the plate card', async ({ page }, testInfo) => {
  test.setTimeout(180_000);
  await track(page);
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto(SETUP);
  await expect(page.getByTestId('connection-badge')).toHaveText('connected');
  const list = `10 Forest\n10 Mountain\nSideboard\n1 ${KAHEERA}\n1 Plains`;
  await importDecks(page, list, list);
  await page.getByTestId('opponent-select').selectOption('passive');
  await page.getByTestId('decklists-choice').locator('select').selectOption('closed');
  await page.getByRole('button', { name: 'Start game', exact: true }).first().click();
  const you = page.locator('[data-plate-side=you]');
  const opponent = page.locator('[data-plate-side=opponent]');
  const yourCompanion = you.getByTestId('plate-companion');
  const yourCard = yourCompanion.getByTestId('board-card');
  // Declared before any {3} is offered: an inspect-only card beside each plate, apart from the player target.
  await playUntil(page, /Play (Forest|Mountain)|Put Kaheera/);
  await expect(yourCard).toHaveAttribute('data-offer-count', '0');
  await expect(yourCompanion).toContainText(`Companion · ${KAHEERA}`);
  await expect(you.getByTestId('player-target')).not.toContainText(KAHEERA);
  await expect(you.getByTestId('player-target')).toHaveAccessibleName(new RegExp(`Companion · ${KAHEERA}`));
  await yourCard.hover();
  await expect(page.getByTestId('inspect-card').filter({ visible: true })).toContainText('Vigilance');
  await page.screenshot({ path: testInfo.outputPath('declared.png') });

  await playUntil(page, /Put Kaheera/);
  const offer = await page.evaluate(() => window.__companion.frame!.offers.find(o => o.label.startsWith('Put Kaheera'))!);
  expect(offer.action_type).toBe('PRIORITY_ACTIVATE_ABILITY');
  // Taking it is the plate card: numbered, its {3} drawn as a pip, never in the tray.
  await expect(yourCard).toHaveAttribute('data-offer-count', '1');
  await expect(yourCompanion.locator('kbd')).toHaveText(/\d/);
  await expect(yourCompanion).toContainText(`Put ${KAHEERA} into your hand for`);
  await expect(yourCompanion.locator('.pips[title="{3}"]')).toBeVisible();
  await expect(page.getByTestId('tray')).toHaveCount(0);
  await expect(page.getByTestId('decision-prompt')).not.toContainText('Nothing to play');
  // The opponent's declared companion is public and inspect-only; their unrevealed sideboard never arrives.
  await expect(opponent.getByTestId('plate-companion').getByTestId('board-card')).toHaveAttribute('data-offer-count', '0');
  const sideboard = await page.evaluate(() => window.__companion.frame!.projection.agent.sideboard ?? []);
  const opponentId = await page.evaluate(() => window.__companion.frame!.projection.opponent.id);
  expect(sideboard.filter(card => card.owner_id === opponentId).map(card => card.name)).toEqual([KAHEERA]);
  await expect(page.locator('[data-card-name="Plains"]')).toHaveCount(0);
  await page.screenshot({ path: testInfo.outputPath('take-offer.png') });
  await page.setViewportSize({ width: 1280, height: 600 });
  await expect(you).toHaveClass(/compact/);
  await expect(yourCard).toBeInViewport();
  await page.screenshot({ path: testInfo.outputPath('take-offer-compact.png') });
  await page.setViewportSize({ width: 1280, height: 800 });

  // Click the card, pay {3}: the card leaves the plate in that frame and the declaration stays.
  let revision = Number(await page.locator('main').getAttribute('data-frame-revision'));
  await yourCard.click();
  await expect.poll(async () => Number(await page.locator('main').getAttribute('data-frame-revision'))).toBeGreaterThan(revision);
  // With exactly three untapped lands the engine folds the forced {3}; otherwise it asks to pay.
  if (await page.getByTestId('game').getAttribute('data-action-space') === 'PAY_OR_NOT') {
    await expect(page.getByTestId('primary-action')).toHaveText(/^Auto pay \{3\}/);
    revision = Number(await page.locator('main').getAttribute('data-frame-revision'));
    await page.getByTestId('primary-action').click();
    await expect.poll(async () => Number(await page.locator('main').getAttribute('data-frame-revision'))).toBeGreaterThan(revision);
  }
  await expect(yourCard).toHaveCount(0);
  await expect(you.getByTestId('plate-companion-history')).toHaveText(`Declared companion: ${KAHEERA}`);
  await expect(page.locator(`.hand [data-card-name="${KAHEERA}"]`)).toHaveCount(1);
  await expect(opponent.getByTestId('plate-companion').getByTestId('board-card')).toHaveCount(1);
  await page.screenshot({ path: testInfo.outputPath('taken.png') });

  // A stop from before the take draws the card again; returning to now removes it.
  await page.getByTestId('game-log').getByRole('button', { name: /Passive drew a card/ }).first().click();
  await expect(page.getByTestId('game-board')).not.toHaveAttribute('data-board', 'frame');
  await expect(yourCard).toHaveCount(1);
  await expect(you.getByTestId('plate-companion-history')).toHaveCount(0);
  await page.screenshot({ path: testInfo.outputPath('stop-before-take.png') });
  await page.keyboard.press('Space');
  await expect(page.getByTestId('game-board')).toHaveAttribute('data-board', 'frame');
  await expect(yourCard).toHaveCount(0);
  // Replay of the recorded game draws the same plate card at its stops.
  const game = await page.locator('main').getAttribute('data-game');
  await page.goto(`/replay?trace=${encodeURIComponent(game!)}`);
  await expect(page.getByTestId('position-counter')).toHaveText(/Position 1 \/ \d+/, { timeout: 30_000 });
  await expect(yourCompanion).toHaveCount(0);
  await page.getByRole('button', { name: 'Next', exact: true }).click();
  await expect(yourCard).toHaveAttribute('data-offer-count', '0');
  await page.screenshot({ path: testInfo.outputPath('replay.png') });
});

test('Living Wish offers the declared companion in the tray, not on the plate, and taking it clears the plate card', async ({ page }, testInfo) => {
  test.setTimeout(180_000);
  await track(page);
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto(SETUP);
  await expect(page.getByTestId('connection-badge')).toHaveText('connected');
  const list = `10 Forest\n10 Living Wish\nSideboard\n1 ${KAHEERA}\n1 Plains`;
  await importDecks(page, list, '20 Island');
  await page.getByTestId('opponent-select').selectOption('passive');
  await page.getByRole('button', { name: 'Start game', exact: true }).first().click();
  const yourCompanion = page.locator('[data-plate-side=you]').getByTestId('plate-companion');
  const yourCard = yourCompanion.getByTestId('board-card');

  await playUntil(page, /Cast Living Wish/);
  let revision = Number(await page.locator('main').getAttribute('data-frame-revision'));
  await page.getByTestId('action-option').filter({ hasText: /Cast Living Wish/ }).first().click();
  await expect.poll(async () => Number(await page.locator('main').getAttribute('data-frame-revision'))).toBeGreaterThan(revision);
  await playUntil(page, /^(?!.*Put Kaheera).*Kaheera/);
  // The Wish's choice sits in the tray beside Plains; the plate card stays inspect-only.
  const tray = page.getByTestId('tray');
  await expect(tray.locator(`[data-card-name="${KAHEERA}"]`)).toHaveCount(1);
  await expect(tray.locator('[data-card-name="Plains"]')).toHaveCount(1);
  await expect(yourCard).toHaveAttribute('data-offer-count', '0');
  await expect(yourCompanion.locator('kbd')).toHaveCount(0);
  await page.screenshot({ path: testInfo.outputPath('living-wish.png') });

  revision = Number(await page.locator('main').getAttribute('data-frame-revision'));
  await tray.locator(`[data-card-name="${KAHEERA}"]`).click();
  await expect.poll(async () => Number(await page.locator('main').getAttribute('data-frame-revision'))).toBeGreaterThan(revision);
  await expect(yourCard).toHaveCount(0);
  await expect(yourCompanion.getByTestId('plate-companion-history')).toHaveText(`Declared companion: ${KAHEERA}`);
});
