import { expect, test, type Page } from '@playwright/test';
import { denseFrame } from './fixtures/laptop-board';
import { combatObservation, startCombat } from './fixtures/combat';

const card = (page: Page, id: number) => page.locator(`.board [data-testid=board-card][data-object-id="${id}"]`);

async function press(page: Page, mode: 'pointer' | 'keyboard', id: number): Promise<void> {
  if (mode === 'pointer') await card(page, id).click();
  else { await card(page, id).focus(); await page.keyboard.press('Enter'); }
}

for (const mode of ['pointer', 'keyboard'] as const) {
  test(`combat is drafted on the board by ${mode} and submitted in one decision_group_command on confirm`, async ({ page }) => {
    const errors: string[] = [];
    page.on('pageerror', error => errors.push(error.message));
    const authority = await startCombat(page);

    // Every creature that can attack is outlined, and the primary reads the whole plan.
    await expect(card(page, 83)).toHaveAttribute('data-draft', 'can');
    await expect(card(page, 85)).toHaveAttribute('data-draft', 'can');
    await expect(card(page, 83)).toHaveAccessibleName(/can attack; press to add it to the attack/);
    await expect(page.getByTestId('primary-action')).toHaveText(/No attack/);
    // The draft is the declaration: each creature's own offer waits, closed, under the legal choices, and is not a numbered key.
    await expect(page.getByTestId('per-creature-choices')).not.toHaveAttribute('open');
    await expect(page.getByTestId('action-option').first()).toBeHidden();
    await page.keyboard.press('1');

    // Drafting sends nothing: Otter-Penguin moves into a lane, Tiger-Seal stays home.
    await press(page, mode, 83);
    await expect(card(page, 83)).toHaveAttribute('data-draft', 'in');
    await expect(card(page, 83)).toHaveClass(/attacking/);
    await expect(page.getByTestId('decision-prompt')).toHaveText('Attack with Otter-Penguin · not with Tiger-Seal');
    await press(page, mode, 85);
    await press(page, mode, 85);
    // The button fits one line; the prompt above names the plan.
    await expect(page.getByTestId('primary-action')).toHaveText(/Attack with 1/);
    await expect(page.getByTestId('primary-action')).toHaveAttribute('data-draft-ready', 'true');
    expect(authority.commands).toEqual([]);
    expect(authority.groupCommands).toEqual([]);

    // Confirm sends exactly one atomic decision_group_command.
    if (mode === 'pointer') await page.getByTestId('primary-action').click();
    else await page.keyboard.press('Space');
    await expect.poll(() => authority.groupCommands.length).toBe(1);
    expect(authority.commands).toEqual([]);
    expect(authority.groupCommands[0]).toMatchObject({
      expected_revision: 10,
      prompt_id: 110,
      frame_hash: 'combat-frame-10',
      plan: { kind: 'declare_attackers', attackers: [{ entity: 83, incarnation: 0 }] },
    });

    // Blocking: Otter-Penguin can block only the Cub, so pressing it drafts that block and moves it into the lane.
    await expect(page.getByTestId('game')).toHaveAttribute('data-action-space', 'DECLARE_BLOCKER');
    await expect(page.getByTestId('combat-draft')).toHaveAttribute('data-kind', 'blockers');
    await expect(card(page, 83)).toHaveAccessibleName(/can block; press, then the attacker it blocks/);
    await press(page, mode, 83);
    await expect(card(page, 83)).toHaveAttribute('data-draft', 'in');
    await expect(page.getByTestId('combat-lane').getByTestId('board-card')).toHaveCount(2);
    await expect(page.getByTestId('decision-prompt')).toHaveText('Otter-Penguin on Badgermole Cub');
    await expect(page.getByTestId('primary-action')).toHaveAttribute('data-draft-ready', 'true');
    expect(authority.groupCommands).toHaveLength(1);
    if (mode === 'pointer') await page.getByTestId('primary-action').click();
    else await page.keyboard.press('Space');
    await expect.poll(() => authority.groupCommands.length).toBe(2);
    expect(authority.groupCommands[1]).toMatchObject({
      expected_revision: 12,
      prompt_id: 112,
      frame_hash: 'combat-frame-12',
      plan: {
        kind: 'declare_blockers',
        blocks: [{ blocker: { entity: 83, incarnation: 0 }, attacker: { entity: 84, incarnation: 0 } }],
      },
    });
    expect(errors).toEqual([]);
  });
}

test('a confirmed attack stays drafted and disabled while the decision_group_command is pending', async ({ page }) => {
  const work = Promise.withResolvers<void>();
  const authority = await startCombat(page, { finishWork: work.promise });
  await card(page, 85).click();
  await expect(page.getByTestId('primary-action')).toHaveAttribute('data-draft-ready', 'true');
  await page.getByTestId('primary-action').click();
  await expect.poll(() => authority.groupCommands.length).toBe(1);
  // While pending, the draft stays drawn and disabled with no Stop sending button.
  await expect(page.getByTestId('game')).toHaveAttribute('data-live', 'false');
  await expect(page.getByTestId('primary-action')).toBeDisabled();
  await expect(page.getByTestId('combat-stop')).toHaveCount(0);
  await expect(page.getByTestId('per-creature-choices').locator('summary')).toBeVisible();
  await expect(page.getByTestId('action-option').first()).toBeHidden();
  await expect(card(page, 85)).toHaveAttribute('data-draft', 'in');
  await expect(page.locator('.rows .asked')).toHaveCount(0);
  work.resolve();
  await expect(page.getByTestId('game')).toHaveAttribute('data-action-space', 'DECLARE_BLOCKER');
});

test('a decision_group_refused rejection keeps the draft for editing with the engine reason shown', async ({ page }) => {
  const authority = await startCombat(page, {
    refuseGroupOnce: {
      item: { entity: 83, incarnation: 0 },
      label: 'Otter-Penguin',
      reason: 'Otter-Penguin must attack if able.',
    },
  });
  await card(page, 85).click();
  const confirm = page.getByTestId('primary-action');
  await expect(confirm).toHaveAttribute('data-draft-ready', 'true');
  await confirm.click();
  await expect.poll(() => authority.groupCommands.length).toBe(1);

  // Frame unchanged, draft kept, engine reason shown on the prompt and refused creature.
  await expect(page.locator('main')).toHaveAttribute('data-frame-revision', '10');
  await expect(card(page, 85)).toHaveAttribute('data-draft', 'in');
  await expect(page.getByTestId('decision-prompt')).toHaveText('Otter-Penguin must attack if able.');
  await expect(card(page, 83)).toHaveAccessibleName(/Otter-Penguin must attack if able\./);
  await expect(confirm).toBeDisabled();

  // Editing the draft clears the refusal and lets the player confirm.
  await card(page, 83).click();
  await expect(confirm).toHaveAttribute('data-draft-ready', 'true');
  await expect(confirm).toBeEnabled();
  await confirm.click();
  await expect.poll(() => authority.groupCommands.length).toBe(2);
  await expect(page.getByTestId('game')).toHaveAttribute('data-action-space', 'DECLARE_BLOCKER');
});

test('a pile of identical creatures takes a count', async ({ page }) => {
  const authority = await startCombat(page, { moreTigers: 2 });
  const pile = page.getByTestId('pile-count');
  await expect(pile).toHaveAccessibleName('Tiger-Seal: 0 of 3 attacking');
  await pile.getByRole('button', { name: 'One more Tiger-Seal' }).click();
  await pile.getByRole('button', { name: 'One more Tiger-Seal' }).click();
  await expect(pile).toHaveAccessibleName('Tiger-Seal: 2 of 3 attacking');
  await expect(page.locator('.board [data-testid=board-card][data-draft=in]')).toHaveCount(2);
  await expect(page.getByTestId('decision-prompt')).toHaveText('Attack with 2 · not with Otter-Penguin and Tiger-Seal');
  expect(authority.groupCommands).toEqual([]);
});

test('a reload mid-draft keeps the draft and commits nothing', async ({ page }) => {
  const authority = await startCombat(page);
  await card(page, 85).click();
  await expect(card(page, 85)).toHaveAttribute('data-draft', 'in');
  await page.reload();
  await expect(page.getByTestId('game')).toHaveAttribute('data-action-space', 'DECLARE_ATTACKER');
  await expect(card(page, 85)).toHaveAttribute('data-draft', 'in');
  await expect(card(page, 83)).toHaveAttribute('data-draft', 'can');
  await expect(page.getByTestId('decision-prompt')).toHaveText('Attack with Tiger-Seal · not with Otter-Penguin');
  expect(authority.groupCommands).toEqual([]);
  // The restored draft is sent in one decision_group_command.
  await expect(page.getByTestId('primary-action')).toHaveAttribute('data-draft-ready', 'true');
  await page.keyboard.press('Space');
  await expect.poll(() => authority.groupCommands.length).toBe(1);
  expect(authority.groupCommands[0].plan).toEqual({
    kind: 'declare_attackers',
    attackers: [{ entity: 85, incarnation: 0 }],
  });
});

test('after combat, the lanes close and damage stays on the cards it landed on', async ({ page }, testInfo) => {
  const start = Date.now();
  await page.clock.install({ time: start });
  const authority = await startCombat(page);
  await page.getByTestId('primary-action').click();
  await expect(page.getByTestId('game')).toHaveAttribute('data-action-space', 'DECLARE_BLOCKER');
  // The board takes no draft while the accepted declaration's work still runs.
  await expect(page.getByTestId('game')).toHaveAttribute('data-live', 'true');
  await card(page, 83).click();
  await expect(card(page, 83)).toHaveAttribute('data-draft', 'in');
  await expect(page.getByTestId('primary-action')).toHaveAttribute('data-draft-ready', 'true');
  await page.clock.pauseAt(start + 120_000);
  await page.keyboard.press('Space');
  await expect(page.getByTestId('game')).toHaveAttribute('data-action-space', 'PRIORITY');
  await page.clock.fastForward(1199);
  await expect(page.getByTestId('combat-lanes')).toContainText('1 ↓ · 2 ↑');
  await expect(page.getByTestId('combat-continue')).toHaveCount(0);
  await page.clock.fastForward(1);
  await expect(page.getByTestId('combat-lanes')).toHaveCount(0);
  await page.clock.resume();
  await expect(card(page, 84).getByTestId('damage-dealt')).toHaveText('−2');
  await expect(card(page, 83).getByTestId('damage-dealt')).toHaveText('−1');
  await expect(card(page, 84)).toHaveAccessibleName(/dealt 2 since your last move/);
  await expect(page.getByTestId('game-log')).toContainText('Otter-Penguin blocked Badgermole Cub');
  await expect(page.getByTestId('game-log')).toContainText('Badgermole Cub dealt 1');
  await expect(page.getByTestId('game-log')).toContainText('Otter-Penguin dealt 2');
  await page.screenshot({ path: testInfo.outputPath('after-combat.png') });
  // Passing is the person's next move: the marks of the last one go.
  await expect(page.getByTestId('game')).toHaveAttribute('data-live', 'true');
  const sent = authority.commands.length;
  await page.keyboard.press('Space');
  await expect.poll(() => authority.commands.length).toBe(sent + 1);
});

test('Replay keeps playing through a live producer save and resumes at its saved choice', async ({ page }) => {
  const observation = combatObservation();
  const latest = {key: 'latest', kind: 'state', turn: 4, phase: 'COMBAT', step: 'DAMAGE', actor: null, automatic: false, can_reveal: false};
  const choice = {...latest, key: 'saved-choice', kind: 'choice'};
  const consequences = {...latest, key: 'saved-consequences', kind: 'consequences'};
  let produced = 0;
  let committed = false;
  let release: (() => void) | null = null;
  await page.route('**/api/traces', route => route.fulfill({json: []}));
  await page.route('**/api/watch/pending/step', async route => {
    produced++;
    await new Promise<void>(resolve => release = resolve);
    committed = true;
    await route.fulfill({json: {}});
  });
  await page.route('**/api/traces/pending/recording', route => route.fulfill({json: {
    id: 'pending', positions: committed ? [choice, consequences, latest] : [latest],
    total: committed ? 3 : 1, next_offset: null, revision: committed ? 12 : 11,
    status: 'active', can_produce: true, winner: null, players: [], source_kind: null, watch: true,
  }}));
  await page.route('**/api/traces/pending/positions/**', route => {
    const key = decodeURIComponent(new URL(route.request().url()).pathname.split('/positions/')[1]);
    const position = [choice, consequences, latest].find(position => position.key === key)!;
    return route.fulfill({json: {...position, observation, decision: null, outputs: null,
      description: position.kind === 'choice' ? 'Saved producer choice' : null, viewer: 0, revealed: false, history: [], history_labels: [], history_before: null,
      cursor: 0, transition_start: 0, consequences_recorded: true,
    }});
  });
  await page.goto('/replay?trace=pending');
  await expect(page.getByTestId('recording-status')).toHaveText('Waiting at the live edge');
  await page.clock.install({time: 0});
  await page.clock.pauseAt(1000);
  await page.getByRole('combobox', {name: 'Speed', exact: true}).selectOption('16');
  await page.getByRole('button', {name: 'Play', exact: true}).click();
  await page.clock.runFor(100);
  await expect.poll(() => release !== null).toBe(true);
  await expect(page.getByRole('button', {name: 'Pause', exact: true})).toBeEnabled();
  release!();
  const counter = page.getByTestId('position-counter');
  await expect(counter).toHaveText('Position 1 / 3');
  await expect(page.getByTestId('recording-status')).toHaveText('Live Watch · reading saved recording');
  await expect.poll(() => new URL(page.url()).searchParams.get('position')).toBe('saved-choice');
  await page.getByRole('button', {name: 'Pause', exact: true}).click();
  await page.clock.runFor(500);
  expect(produced).toBe(1);
  await expect(counter).toHaveText('Position 1 / 3');
  await expect(page.getByTestId('game-log').locator('[aria-current="true"]')).toHaveCount(1);
  await page.reload();
  await expect(counter).toHaveText('Position 1 / 3');
  expect(produced).toBe(1);
});

test('eight lanes scroll between the fields at 1280×800, with click and keyboard blocks', async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.emulateMedia({ reducedMotion: 'reduce', colorScheme: 'light' });
  const authority = await startCombat(page, {
    afterAttack({ frame }) {
      const dense = denseFrame().projection;
      const { agent, opponent } = frame.projection;
      agent.hand = dense.agent.hand.slice(0, 4).map((card, index) =>
        index % 2 ? card : { ...card, name: index ? 'Firebending Lesson' : 'Lightning Bolt' });
      agent.zone_counts.HAND = agent.hand.length;
      agent.battlefield.push(...dense.agent.battlefield.slice(-7));
      const field = opponent.battlefield;
      field.push(dense.opponent.battlefield[2], ...dense.opponent.battlefield.slice(-7));
      const attackers = [
        dense.opponent.battlefield[5], dense.agent.battlefield[5], agent.battlefield[1], agent.battlefield[0],
        dense.opponent.battlefield[3], dense.agent.battlefield[2], dense.opponent.battlefield[6],
      ];
      for (const [i, creature] of attackers.entries()) {
        field.push({ ...creature, controller_id: opponent.id, id: 86 + i, attacking: true, tapped: true, summoning_sick: false });
      }
    },
  });
  await page.getByTestId('primary-action').click();
  const strip = page.getByTestId('combat-lanes');
  const lanes = strip.getByTestId('combat-lane');
  await expect(lanes).toHaveCount(8);
  await expect(strip).toContainText('Scroll across lanes');
  await expect(page.getByLabel('Block with Otter-Penguin').locator('option')).toHaveCount(9);
  await expect(page.locator('.half.opponent .attacking')).toHaveCount(0);
  await card(page, 83).click();
  await lanes.nth(1).getByRole('button', { name: 'Block Ally' }).click();
  await expect(lanes.nth(1).getByTestId('board-card')).toHaveCount(2);
  await expect(page.getByTestId('primary-action')).toBeInViewport();
  await page.mouse.move(0, 0);
  const layout = await strip.evaluate(el => {
    const box = el.getBoundingClientRect();
    const scroller = el.querySelector('.lanes')!;
    return {
      between: box.top >= document.querySelector('.half.opponent')!.getBoundingClientRect().bottom &&
        box.bottom <= document.querySelector('.half.you')!.getBoundingClientRect().top,
      cardsFit: [...document.querySelectorAll('.half .rows [data-testid=board-card]')].every(card => {
        const row = card.closest('.row')!.getBoundingClientRect();
        const box = card.getBoundingClientRect();
        return box.top >= row.top - 1 && box.bottom <= row.bottom + 1;
      }),
      scrolls: scroller.scrollWidth > scroller.clientWidth,
      fits: document.documentElement.scrollWidth <= innerWidth && document.documentElement.scrollHeight <= innerHeight,
      moving: document.getAnimations().some(a => a.id === 'travel'),
    };
  });
  expect(layout).toEqual({ between: true, cardsFit: true, scrolls: true, fits: true, moving: false });
  await page.waitForLoadState('networkidle');
  for (const colorScheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme });
    await page.screenshot({ animations: 'disabled', path: testInfo.outputPath(`eight-${colorScheme}.png`) });
  }
  await press(page, 'keyboard', 83);
  await page.keyboard.press('ArrowUp');
  for (let i = 0; i < 6; i++) await page.keyboard.press('ArrowRight');
  await expect(card(page, 92)).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(lanes.last()).toBeInViewport();
  await expect(lanes.last().getByTestId('board-card')).toHaveCount(2);
  const assignment = page.getByLabel('Block with Otter-Penguin');
  await expect(assignment).toHaveValue('92');
  await assignment.selectOption('84');
  await expect(lanes.first().getByTestId('board-card')).toHaveCount(2);
  await expect(card(page, 83)).toHaveCount(1);
  await expect(page.getByTestId('primary-action')).toHaveAttribute('data-draft-ready', 'true');
  expect(authority.groupCommands).toHaveLength(1);
});

for (const loss of ['life', 'permanent'] as const) {
  test(`combat holds on lost ${loss} until Continue`, async ({ page }, testInfo) => {
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.emulateMedia({ reducedMotion: loss === 'life' ? 'reduce' : 'no-preference' });
    const start = Date.now();
    await page.clock.install({ time: start });
    const authority = await startCombat(page, {
      afterBlock(update) {
        const { frame, presentation } = update;
        const { agent, opponent } = frame.projection;
        const id = (entity: number) => ({ entity, incarnation: 0 });
        const hit = presentation[1];
        const attackers = [id(84)];
        const cub = opponent.battlefield[0];
        cub.toughness = 3;
        if (loss === 'life') {
          attackers.push(id(86));
          opponent.battlefield.push({ ...cub, name: 'Ally', id: 86, damage: 0, toughness: 1 });
          agent.life--;
          presentation.push({ ...hit, kind: { kind: 'damage', source: { kind: 'object', id: id(86) },
            target: { kind: 'player', id: 0 }, amount: 1 } });
        } else {
          cub.power = 2;
          if (hit.kind.kind === 'damage') hit.kind.amount = 2;
          agent.battlefield.shift();
          presentation.push({ ...hit, cause: 2, rule: 'lethal_damage', kind: { kind: 'died', objects: [id(83)] },
            labels: { objects: { '83:0': 'Otter-Penguin' } } });
        }
        presentation.unshift({ ...hit, kind: { kind: 'attack_group', attackers, defender: { kind: 'player', id: 0 } } });
        presentation.forEach((event, index) => event.seq = index);
      },
    });
    await page.getByTestId('primary-action').click();
    await expect(page.getByTestId('combat-draft')).toHaveAttribute('data-kind', 'blockers');
    await card(page, 83).click();
    await expect(page.getByTestId('primary-action')).toHaveAttribute('data-draft-ready', 'true');
    await page.clock.pauseAt(start + 120_000);
    await page.keyboard.press('Space');
    await expect(page.getByTestId('game')).toHaveAttribute('data-action-space', 'PRIORITY');
    await page.clock.fastForward(5000);
    const button = page.getByTestId('combat-continue');
    await expect(button).toBeVisible();
    await expect(page.getByTestId('primary-action')).toHaveCount(0);
    if (loss === 'life') {
      await expect(page.getByTestId('combat-hit')).toContainText('−1');
      expect(await page.evaluate(() => document.getAnimations().some(a => a.id === 'travel'))).toBe(false);
    } else {
      await expect(page.getByTestId('combat-lanes').getByTestId('death-chip')).toContainText('lethal damage');
    }
    await page.waitForLoadState('networkidle');
    for (const colorScheme of ['light', 'dark'] as const) {
      await page.emulateMedia({ colorScheme });
      await page.screenshot({ animations: 'disabled', path: testInfo.outputPath(`${loss}-${colorScheme}.png`) });
    }
    await page.clock.resume();
    if (loss === 'life') await page.keyboard.press('Space');
    else await button.click();
    await expect(page.getByTestId('combat-lanes')).toHaveCount(0);
    await expect(page.getByTestId('primary-action')).toBeVisible();
    expect(authority.commands).toHaveLength(0);
  });
}

test('Replay Animate keeps the combat result in its lane until continued', async ({ page }) => {
  const start = Date.now();
  await page.clock.install({ time: start });
  const observation = combatObservation();
  observation.turn.active_player_id = 1;
  const cub = { entity: 84, incarnation: 0 };
  const event = { from_revision: 12, to_revision: 13, caused_by: null, group: 0, importance: 'normal',
    suggested_ms: 80, sound: null, labels: { objects: { '84:0': 'Badgermole Cub' } } };
  const history = [
    { ...event, seq: 1, kind: { kind: 'attack_group', attackers: [cub], defender: { kind: 'player', id: 0 } } },
    { ...event, seq: 2, sound: 'combat.damage', kind: { kind: 'damage', source: { kind: 'object', id: cub },
      target: { kind: 'player', id: 0 }, amount: 1 } },
  ];
  const position = { key: 'fight', kind: 'consequences', revision: 12, turn: 4, phase: 'COMBAT',
    step: 'DAMAGE', actor: 1, automatic: false, can_reveal: false };
  await page.route('**/api/traces', route => route.fulfill({ json: [] }));
  await page.route('**/api/traces/fight/recording', route => route.fulfill({ json: {
    id: 'fight', positions: [position], total: 1, next_offset: null, revision: 13, status: 'active',
    can_produce: false, winner: null, players: [], source_kind: null, watch: true, track_history: true,
  } }));
  await page.route('**/api/traces/fight/positions/**', route => route.fulfill({ json: {
    ...position, observation, decision: null, outputs: null, description: null, viewer: 0, revealed: false,
    history, history_labels: history.map(e => ({ ...e.labels, players: {}, stacks: {} })), history_before: null, cursor: 2, transition_start: 0,
    consequences_recorded: true, boards: [{ first: 1, last: 1, patch: { '=': observation } }],
  } }));
  await page.goto('/replay?trace=fight&near=0');
  await expect(page.getByTestId('game')).toBeVisible();
  const animate = page.locator('[data-testid=replay-mode] [data-mode=animate]');
  await page.clock.pauseAt(start + 120_000);
  await animate.press('Enter');
  const lanes = page.getByTestId('combat-lanes');
  await expect(lanes).toContainText('Badgermole Cub');
  await page.clock.fastForward(5000);
  await expect(lanes.getByTestId('combat-continue')).toBeVisible();
  await page.clock.resume();
  await expect(lanes.getByTestId('combat-hit')).toContainText('−1');
  await lanes.getByTestId('combat-continue').click();
  await expect(lanes).toHaveCount(0);
  await expect(page.getByTestId('walk-bar')).toHaveAttribute('data-walking', 'false');
  await page.locator('[data-testid=replay-mode] [data-mode=step]').click();
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await animate.click();
  await expect(lanes.getByTestId('combat-continue')).toBeVisible();
});
