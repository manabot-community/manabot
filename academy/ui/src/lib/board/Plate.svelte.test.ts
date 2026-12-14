import { render } from 'svelte/server';
import { expect, it } from 'vitest';
import type { PlayerState } from '$lib/types';
import Plate from './Plate.svelte';

it('reads each active player effect visibly and in the target name', () => {
  const player: PlayerState = {
    id: 0, player_index: 0, is_active: true, is_agent: true, life: 20,
    hand: [], library_count: 30, zone_counts: {}, graveyard: [], exile: [], stack: [], battlefield: [],
    effects: [
      { modification: 'CantActivatePowerUp', duration: 'EndOfTurn', timestamp: 1 },
      { modification: 'NextCreatureCastFlash', duration: 'EndOfTurn', timestamp: 2 },
      { modification: 'NextCreatureCastFlash', duration: 'EndOfTurn', timestamp: 3 },
      { modification: 'PayLifeToAddMana', duration: 'EndOfTurn', timestamp: 4 },
    ],
  };
  const props = {
    player, name: 'You', caption: null, offers: [], live: true, side: 'you' as const,
    onactivate: () => {}, onzone: () => {},
  };
  const { body } = render(Plate, { props });
  expect(body).toContain('aria-label="You, 20 life, Can\'t power up, Next creature has flash, May pay 1 life to add {C} this turn"');
  expect(body).toContain(">Can't power up</span>");
  expect(body.match(/>Next creature has flash<\/span>/g)).toHaveLength(1);
  expect(render(Plate, { props: { ...props, player: { ...player, effects: [] } } }).body)
    .toContain('aria-label="You, 20 life"');
});

it.each([
  ['NextSpellCost', 'the next spell costs {1} less', 'the next spell costs {1} less'],
  ['ModifyDamage', 'Prevent the next damage', 'Prevent the next damage'],
  ['AdditionalLandPlay', undefined, 'May play an additional land each turn'],
] as const)('counts stacked %s effects visibly and in the target name', (modification, description, status) => {
  const grant = { modification, duration: 'EndOfTurn', description };
  const player: PlayerState = {
    id: 0, player_index: 0, is_active: true, is_agent: true, life: 20,
    hand: [], library_count: 30, zone_counts: {}, graveyard: [], exile: [], stack: [], battlefield: [],
    effects: [{ ...grant, timestamp: 1 }, { ...grant, timestamp: 2 }],
  };
  const { body } = render(Plate, {
    props: {
      player, name: 'You', caption: null, offers: [], live: true, side: 'you' as const,
      onactivate: () => {}, onzone: () => {},
    },
  });
  expect(body.split(`>${status} ×2</span>`)).toHaveLength(2);
  expect(body).toContain(`aria-label="You, 20 life, ${status} ×2"`);
});

it('shows the next spell’s counter protection and stacked entry grants', () => {
  const protection = "The next creature spell you cast can't be countered until end of turn";
  const entry = 'The next creature spell you cast enters with additional plus_one_plus_one counters: 1';
  const effects = [
    { modification: 'GrantStatic', duration: 'EndOfTurn', description: protection, timestamp: 1 },
    { modification: 'EntersWithCounters', duration: 'EndOfTurn', description: entry, timestamp: 2 },
  ];
  const player: PlayerState = {
    id: 0, player_index: 0, is_active: true, is_agent: true, life: 20,
    hand: [], library_count: 30, zone_counts: {}, graveyard: [], exile: [], stack: [], battlefield: [],
    effects: [...effects, ...effects.map(effect => ({ ...effect, timestamp: effect.timestamp + 2 }))],
  };
  const { body } = render(Plate, {
    props: {
      player, name: 'You', caption: null, offers: [], live: true, side: 'you' as const,
      onactivate: () => {}, onzone: () => {},
    },
  });
  expect(body.split(`>${protection}</span>`)).toHaveLength(2);
  expect(body).toContain(`>${entry} ×2</span>`);
});

it('reads described and flag-only player rules once, including historical protection', () => {
  const look = 'You may look at the top card of your library any time';
  const play = 'You may play cards from the top of your library';
  const statuses = [
    'Protection from everything', 'Protection from each opponent', look, play,
    "Can't cast creature spells", 'Maximum hand size is 3', "Can't gain life",
    'Keeps unspent red mana', 'May pay 2 life for each black mana',
  ];
  const player: PlayerState = {
    id: 1, player_index: 1, is_active: false, is_agent: false, life: 20,
    hand: [], library_count: 30, zone_counts: {}, graveyard: [], exile: [], stack: [], battlefield: [],
    hexproof: true,
    effects: [
      { modification: 'GrantStatic', duration: 'UntilYourNextTurn', description: 'You: protection from everything', timestamp: 1 },
      { modification: 'GrantStatic', duration: 'UntilYourNextTurn', description: 'Protection from everything', timestamp: 2 },
      { modification: 'GrantStatic', duration: 'Indefinite', description: 'Protection from each opponent', timestamp: 3 },
      { modification: 'GrantStatic', duration: 'EndOfTurn', description: `You gain ‘${look}’`, timestamp: 4 },
      { modification: 'GrantStatic', duration: 'EndOfTurn', description: play, timestamp: 5 },
      { modification: 'CantCast', duration: 'EndOfTurn', description: "Can't cast creature spells", timestamp: 6 },
      { modification: 'MaxHandSize', duration: 'EndOfTurn', description: 'Maximum hand size is 3', timestamp: 7 },
      { modification: 'CantGainLife', duration: 'EndOfTurn', timestamp: 8 },
      { modification: 'KeepUnspentMana', duration: 'EndOfTurn', color: 'Red', timestamp: 9 },
      { modification: 'PayLifeForMana', duration: 'EndOfTurn', color: 'Black', timestamp: 10 },
      { modification: 'Hexproof', duration: 'EndOfTurn', timestamp: 11 },
    ],
  };
  const { body } = render(Plate, {
    props: {
      player, name: 'Opponent', caption: null, offers: [], live: true, side: 'opponent' as const,
      onactivate: () => {}, onzone: () => {},
    },
  });
  expect(body).toContain(`aria-label="Opponent, 20 life, hexproof, ${statuses.join(', ')}"`);
  for (const status of ['Hexproof', ...statuses]) {
    expect(body.split(`>${status}</span>`)).toHaveLength(2);
  }
});

it("shows a player's damage shield with its sentence", () => {
  const player: PlayerState = {
    id: 1, player_index: 1, is_active: false, is_agent: false, life: 20,
    hand: [], library_count: 30, zone_counts: {}, graveyard: [], exile: [], stack: [], battlefield: [],
    effects: [
      { modification: 'ModifyDamage', duration: 'EndOfTurn', description: 'Prevent the next 3 damage from the chosen source to you', timestamp: 1 },
    ],
  };
  const { body } = render(Plate, {
    props: {
      player, name: 'You', caption: null, offers: [], live: true, side: 'you' as const,
      onactivate: () => {}, onzone: () => {},
    },
  });
  expect(body).toContain('>Prevent the next 3 damage from the chosen source to you</span>');
});

it('shows a player speed and omits it at no speed', () => {
  const player: PlayerState = {
    id: 0, player_index: 0, is_active: true, is_agent: true, life: 20,
    hand: [], library_count: 30, zone_counts: {}, graveyard: [], exile: [], stack: [], battlefield: [],
    speed: 3,
  };
  const props = {
    player, name: 'You', caption: null, offers: [], live: true, side: 'you' as const,
    onactivate: () => {}, onzone: () => {},
  };
  const { body } = render(Plate, { props });
  expect(body).toContain('aria-label="You, 20 life, speed 3"');
  expect(body).toContain('data-testid="player-speed">Speed 3</span>');
  expect(render(Plate, { props: { ...props, player: { ...player, speed: undefined } } }).body)
    .not.toContain('player-speed');
});

it('shows the producer of floating mana after it leaves the battlefield', () => {
  const mana = [0, 0, 1, 0, 0, 0];
  const player: PlayerState = {
    id: 0, player_index: 0, is_active: true, is_agent: true, life: 20,
    hand: [], library_count: 30, zone_counts: {}, graveyard: [], exile: [], stack: [], battlefield: [],
    mana, pooled_mana_sources: [{ source: { definition: 77, object: null, player: null }, mana }],
  };
  const props = {
    player, name: 'You', caption: null, offers: [], live: true, side: 'you' as const,
    definitionNames: { 77: 'Treasure Token' },
    onactivate: () => {}, onzone: () => {},
  };
  const { body } = render(Plate, { props });
  expect(body).toContain('Floating: 1 {B}');
  expect(body).toContain('1 {B} </span> from Treasure Token');
  expect(render(Plate, { props: { ...props, player: { ...player, mana: [0, 0, 0, 0, 0, 0], pooled_mana_sources: [] } } }).body)
    .not.toContain('mana-pool-source');
});
