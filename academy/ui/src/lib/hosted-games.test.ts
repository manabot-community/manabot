import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  friendlyBotHighlight,
  friendlyDeckName,
  loadHostedGames,
  recordHostedGame,
  removeHostedGame,
} from './hosted-games';

describe('friendlyDeckName', () => {
  it('formats 17Lands trophy deck labels into Magic color names', () => {
    expect(friendlyDeckName('TLA Trophy · B · 5f32d9e2')).toBe('Mono-Black');
    expect(friendlyDeckName('TLA Trophy · UB · 3f123168')).toBe('Dimir (UB)');
    expect(friendlyDeckName('TLA Trophy · WUR · abcdef12')).toBe('Jeskai (WUR)');
    expect(friendlyDeckName('TLA Trophy · WUBR · 254df07c')).toBe('4-Color (WUBR)');
    expect(friendlyDeckName('TLA Trophy · WUBRG · 11112222')).toBe('5-Color (WUBRG)');
    expect(friendlyDeckName('TLA Trophy · Colorless · 11112222')).toBe('Colorless');
    expect(friendlyDeckName('TDM Trophy · UR · a1b2c3d4')).toBe('Izzet (UR) · TDM');
    expect(friendlyDeckName('FIN Trophy · BG · ffff0000')).toBe('Golgari (BG) · FIN');
  });

  it('preserves non-trophy deck names as-is', () => {
    expect(friendlyDeckName('Closed decklist')).toBe('Closed decklist');
    expect(friendlyDeckName('UR Lessons')).toBe('UR Lessons');
    expect(friendlyDeckName(null)).toBe('Limited deck');
  });
});

describe('friendlyBotHighlight', () => {
  it('extracts win rate cleanly from model summary', () => {
    expect(
      friendlyBotHighlight(
        '19.6M SwiGLU Scene policy (post_plateau_exit / s91002, 79.53% vs native-v4 on 160 deals)',
      ),
    ).toBe('Self-play RL agent · 79.5% win rate vs heuristic');
  });
});

describe('hosted game history storage', () => {
  beforeEach(() => {
    const store = new Map<string, string>();
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => store.get(key) ?? null,
      setItem: (key: string, value: string) => { store.set(key, value); },
      removeItem: (key: string) => { store.delete(key); },
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('records, updates, and removes browser-local games', () => {
    recordHostedGame({
      id: 'game-1',
      heroDeck: 'Dimir (UB)',
      turnOrder: 'play',
      status: 'active',
    });
    expect(loadHostedGames()).toHaveLength(1);
    expect(loadHostedGames()[0].status).toBe('active');

    recordHostedGame({
      id: 'game-1',
      heroDeck: 'Dimir (UB)',
      turnOrder: 'play',
      status: 'completed',
      result: 'won',
    });
    const updated = loadHostedGames();
    expect(updated).toHaveLength(1);
    expect(updated[0].status).toBe('completed');
    expect(updated[0].result).toBe('won');

    removeHostedGame('game-1');
    expect(loadHostedGames()).toHaveLength(0);
  });
});
