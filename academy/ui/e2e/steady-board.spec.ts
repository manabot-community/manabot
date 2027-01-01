import { expect, test, type Page, type WebSocketRoute } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { brotliDecompressSync } from 'node:zlib';
import type { RecordedPosition } from '../src/lib/recording';
import { gameReply } from './fixtures/game';

// LayoutShift excludes recent input and misses changes in size. Track all four
// edges on every paint, including frames following a click or a short wait.
async function monitorTable(page: Page) {
  return page.evaluateHandle(() => {
    const selectors = [
      '.topbar', '.matchup', '.topbar .turn', '.right', '.decision-dock', '.dock-head',
      '.board', '.at-top', '.at-bottom', '.walk-bar', '.stopbar',
      ...['.opponent', '.you'].flatMap(side =>
        ['.plate', '.life', '.zones', '.pool', '.rows'].map(part => side + ' ' + part)),
    ];
    const initial = new Map<string, number[]>();
    const shifts: Record<string, number> = {};
    let frame = 0;
    function measure() {
      const combat = !!document.querySelector('[data-testid=combat-lanes]');
      for (const selector of selectors) {
        const rect = document.querySelector(selector)?.getBoundingClientRect();
        // Only the two fields yield vertical space to the combat lanes.
        const key = combat && selector.endsWith('.rows') ? selector + ' in combat' : selector;
        if (!rect || !rect.height) {
          shifts[key] = Infinity;
          continue;
        }
        const edges = [rect.left, rect.top, rect.right, rect.bottom];
        const first = initial.get(key) ?? edges;
        initial.set(key, first);
        shifts[key] = Math.max(shifts[key] ?? 0, ...edges.map((edge, i) => Math.abs(edge - first[i])));
      }
      frame = requestAnimationFrame(measure);
    }
    measure();
    return () => {
      cancelAnimationFrame(frame);
      return shifts;
    };
  });
}

test('Manabot turns keep the table steady through decisions and combat', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  // Seat zero's Recording.read results for turns 8–12 of the TLA game at e3d4b2f88a.
  // Keep the sequence explicit so a fixture edit can't silently skip a check below.
  const fixture = new URL('./fixtures/steady-board.json.br', import.meta.url);
  const positions: RecordedPosition[] = JSON.parse(brotliDecompressSync(readFileSync(fixture)).toString());
  expect(positions.map(p => p.key)).toEqual([
    'after:40', 'after:41', 'after:42', 'after:43', 'choice:44', 'after:44', 'after:45', 'after:46',
    'after:47', 'after:48', 'after:51', 'after:54', 'after:55', 'after:60', 'after:62', 'after:63',
  ]);
  const game = { ...gameReply(), opponent_label: 'Manabot' };
  const template = positions.find(p => p.decision)!.decision!.frame;
  let socket: WebSocketRoute;
  function show({ observation, decision, history, boards, revision }: RecordedPosition) {
    const frame = {
      ...template, prompt: null, offers: [], action_space: '', revision: revision! + 1,
      ...decision?.frame, projection: observation, deck_names: { hero: 'GW Allies', villain: 'UR Lessons' },
    };
    socket.send(JSON.stringify({
      type: 'observation', ...game, work: null, boards,
      recovery: { frame, reason: 'explicit_resync', presentation_cursor: history[0].seq, presentation_tail: history, accepted_commands: [] },
    }));
    return frame.revision;
  }
  await page.routeWebSocket('**/ws/play', ws => {
    socket = ws;
    ws.onMessage(raw => { if (JSON.parse(String(raw)).type === 'new_game') show(positions[0]); });
  });

  let releaseArt!: () => void;
  const art = new Promise<void>(resolve => { releaseArt = resolve; });
  await page.route('**/api/card-art/**', async route => {
    await art;
    await route.fulfill({ contentType: 'image/svg+xml', body: '<svg xmlns="http://www.w3.org/2000/svg" width="640" height="480"/>' });
  });
  await page.goto('/?hero=gw_allies&villain=ur_lessons');
  await expect(page.getByTestId('connection-badge')).toHaveText('connected', { timeout: 15_000 });
  await page.getByRole('button', { name: 'Start game', exact: true }).click();
  await page.mouse.move(2, 2);
  await expect(page.getByTestId('game-board')).toBeVisible();
  await page.evaluate(() => document.fonts.ready);
  const start = Date.now();
  await page.clock.install({ time: start });
  await page.clock.pauseAt(start + 1000);
  const monitor = await monitorTable(page);
  const choosing = page.getByTestId('plate-choosing');
  const status = page.getByTestId('work-status');
  const offered = page.locator('.hand [data-card-name="Fancy Footwork"]');
  // The legal response rises as the decision arrives. Measure the settled
  // position on each side of the work message, even with the JS clock paused.
  async function cardBox() {
    await offered.evaluate(async card => {
      await Promise.all(card.getAnimations().map(animation => animation.finished));
    });
    return offered.boundingBox();
  }
  let sequence = 0;
  async function workFor(revision: number, slow: boolean) {
    sequence++;
    const before = await cardBox();
    const work = {
      operation_id: String(sequence), sequence, kind: 'choose', scope: 'match', match_id: template.match_id,
      chooser: 1, revision, started_at: await page.evaluate(() => Date.now() / 1000),
    };
    async function notify(state: 'running' | 'complete') {
      socket.send(JSON.stringify({ type: 'work_status', game: game.game, work: { ...work, state } }));
      await expect(page.getByTestId('game')).toHaveAttribute('data-thinking', String(state === 'running'));
    }
    await notify('running');
    await expect(page.getByTestId('game')).toHaveAttribute('data-live', 'false');
    await page.clock.runFor(399);
    expect(await cardBox()).toEqual(before);
    await expect(choosing).toHaveCount(0);
    await expect(status).toHaveCount(0);
    if (slow) {
      await page.clock.runFor(32);
      await expect(choosing).toBeVisible();
      await expect(status).toContainText('Manabot is choosing');
    }
    await notify('complete');
    await page.clock.runFor(32);
    await expect(choosing).toHaveCount(0);
    await expect(status).toHaveCount(0);
  }
  await workFor(positions[0].revision! + 1, false);
  await workFor(positions[0].revision! + 1, true);
  await page.clock.resume();
  releaseArt();
  await expect(page.locator('.ribbon-card.back.art').first()).toBeVisible();
  for (const position of positions.slice(1)) {
    const revision = show(position);
    await expect(page.locator('main')).toHaveAttribute('data-frame-revision', String(revision));
    if (position.key === 'choice:44') {
      await expect(offered).toHaveClass(/legal/);
      await page.clock.pauseAt(await page.evaluate(() => Date.now() + 1000));
      await workFor(revision, false);
      await page.clock.resume();
    }
    if (position.key === 'after:44') {
      await expect(page.getByTestId('player-damage-dealt').filter({ hasText: '3 noncombat damage' })).toBeVisible();
    }
    if (position.key === 'after:48' || position.key === 'after:62') {
      const lanes = page.getByTestId('combat-lanes');
      await expect(lanes).toBeVisible();
      await expect(lanes.getByTestId('combat-lane')).toHaveCount(position.key === 'after:48' ? 1 : 2);
    }
    await expect(page.getByTestId('walk-bar')).toHaveAttribute('data-walking', 'false');
  }
  await expect(page.getByTestId('game')).toHaveAttribute('data-turn', '12');
  const shifts = await monitor.evaluate(stop => stop());
  expect(shifts).toHaveProperty(['.opponent .rows in combat']);
  // One CSS pixel for rounding, measured against the first frame, not the previous one.
  expect(Object.entries(shifts).filter(([, distance]) => distance > 1)).toEqual([]);
});
