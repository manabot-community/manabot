import { describe, expect, it } from 'vitest';

import type { ExperienceFrame, PitfightResult } from '$lib/types';
import { fightFacts, gameResult } from './result';

function frame(you: number, them: number, turn = 9): ExperienceFrame {
  return {
    projection: {
      turn: { turn_number: turn },
      agent: { player_index: 0, life: you },
      opponent: { player_index: 1, life: them },
    },
  } as unknown as ExperienceFrame;
}

const names = { you: 'You', opponent: 'Heuristic · scripted' };

describe('gameResult', () => {
  it('says who won by taking the other to zero, and on which turn', () => {
    const result = gameResult(frame(14, -2), names, 0);
    expect(result.headline).toBe('You win');
    expect(result.how).toBe('Heuristic · scripted went to −2 life on turn 9');
    expect(result.life).toBe('You 14 · Heuristic · scripted −2');
  });

  it('names the opponent as the winner and does not invent a reason', () => {
    expect(gameResult(frame(3, 20, 12), names, 1)).toMatchObject({
      headline: 'Heuristic · scripted wins',
      how: 'You lost on turn 12',
    });
  });

  it('calls a game nobody won a draw', () => {
    expect(gameResult(frame(0, 0), names, null)).toMatchObject({ headline: 'Draw', how: 'Neither player won, on turn 9' });
  });
});

describe('fightFacts', () => {
  const names = { you: 'You', opponent: 'Heuristic' };
  const result = (outcome: PitfightResult['outcome'], losses: PitfightResult['loss_reasons']): PitfightResult => ({
    outcome,
    loss_reasons: losses,
    surviving_treasures: [0, 2],
    revealed_upgrades: [[{ kind: 'muzzios_preparations', chosen_name: 'Goldspan Dragon' }], []],
    final_poison: [10, 1],
  });

  it('reads the exact loss and each seat from the person’s side', () => {
    // The person took seat 1: seat 0 lost to poison.
    const facts = fightFacts(result({ winner: 1 }, ['poison', null]), 1, names, [1, 1]);
    expect(facts.how).toBe('Heuristic got 10 poison counters');
    expect(facts.poison).toBe('Poison: You 1 · Heuristic 10');
    expect(facts.treasures).toBe('Treasures left: You 2 · Heuristic 0');
    expect(facts.upgrades).toEqual(['Heuristic: Muzzio’s Preparations (Goldspan Dragon)']);
    expect(facts.hidden).toBeNull();
  });

  it('counts the opponent’s face-down Upgrades without naming them', () => {
    const facts = fightFacts(result({ winner: 0 }, [null, 'life_total']), 0, names, [1, 1]);
    expect(facts.how).toBe('Heuristic went to 0 life');
    expect(facts.hidden).toBe('Heuristic kept 1 Upgrade face down');
  });

  it('says how a draw ended', () => {
    expect(fightFacts(result({ draw: { mandatory_loop: true } }, [null, null]), 0, names, [1, 0]).how)
      .toBe('A draw: a mandatory loop neither player could stop');
    expect(fightFacts(result({ draw: { mandatory_loop: false } }, ['life_total', 'life_total']), 0, names, [1, 0]).how)
      .toBe('A draw: both players lost at once');
  });
});
