import { render } from 'svelte/server';
import { describe, expect, it } from 'vitest';
import { KAHEERA, takeCompanion } from '../../../tests/companion';
import type { CompanionItem } from './view';
import type { CardState, PlayerState } from '$lib/types';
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

it('renders repeated UnlimitedLandPlays grants once without a stack count', () => {
  const status = 'May play any number of lands each turn';
  const grant = { modification: 'UnlimitedLandPlays', duration: 'EndOfTurn' };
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
  expect(body.match(new RegExp(`>${status}<\\/span>`, 'g'))).toHaveLength(1);
  expect(body).not.toContain(`${status} ×2`);
  expect(body).toContain(`aria-label="You, 20 life, ${status}"`);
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

it('shows spells cast from hand this turn and omits it at none', () => {
  const player: PlayerState = {
    id: 0, player_index: 0, is_active: true, is_agent: true, life: 20,
    hand: [], library_count: 30, zone_counts: {}, graveyard: [], exile: [], stack: [], battlefield: [],
    spells_cast_from_hand: 2,
  };
  const props = {
    player, name: 'You', caption: null, offers: [], live: true, side: 'you' as const,
    onactivate: () => {}, onzone: () => {},
  };
  const { body } = render(Plate, { props });
  expect(body).toContain('data-testid="player-spells-cast-from-hand">2 cast from hand this turn</span>');
  expect(body).toContain('2 spells cast from hand this turn');
  expect(render(Plate, { props: { ...props, player: { ...player, spells_cast_from_hand: undefined } } }).body)
    .not.toContain('player-spells-cast-from-hand');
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

describe('a declared companion', () => {
  const player: PlayerState = {
    id: 0, player_index: 0, is_active: true, is_agent: true, life: 20,
    hand: [], library_count: 30, zone_counts: {}, graveyard: [], exile: [], stack: [], battlefield: [],
  };
  const candidate = { candidate_id: 9042, owner_id: 0, registry_key: 900, name: KAHEERA };
  const take = { offer: takeCompanion(2, 9042), number: 2, anchor: { kind: 'companion' as const, id: 9042 } };
  const plate = (companion: CompanionItem | null, compact = false) => render(Plate, { props: {
    player, name: 'You', caption: null, offers: [], live: true, side: 'you' as const, compact,
    onactivate: () => {}, onzone: () => {}, companion,
  } }).body;

  it('draws nothing for a player who declared none', () => {
    expect(plate(null)).not.toContain('plate-companion');
  });

  it('draws the outside card beside the player target, named in the target too', () => {
    const body = plate({ name: KAHEERA, available: true, candidate, offers: [] });
    expect(body).toContain(`aria-label="You, 20 life, Companion · ${KAHEERA}"`);
    const row = body.slice(body.indexOf('data-testid="plate-companion"'));
    expect(row).toContain('data-testid="board-card"');
    expect(row).toContain(`Companion · ${KAHEERA}`);
    expect(row).toContain('width: 44px');
    expect(plate({ name: KAHEERA, available: true, candidate, offers: [] }, true)).toContain('width: 28px');
  });

  it('captions the offer to take it with its number and a mana pip', () => {
    const row = plate({ name: KAHEERA, available: true, candidate, offers: [take] });
    const line = row.slice(row.indexOf('companion-line'));
    expect(line).toContain('<kbd>2</kbd> ');
    expect(line).toContain(`Put ${KAHEERA} into your hand for`);
    expect(line).toContain('data-glyph="3"');
    expect(line).not.toMatch(/for \{3\}/);
  });

  it('keeps the declaration without a card when no outside card is shown', () => {
    const body = plate({ name: KAHEERA, available: true, candidate: null, offers: [] });
    expect(body).toContain(`Companion · ${KAHEERA}`);
    expect(body).not.toContain('data-testid="board-card"');
  });

  it('once taken, keeps a muted declaration and no card', () => {
    const body = plate({ name: KAHEERA, available: false, candidate: null, offers: [] });
    expect(body).toContain('data-testid="plate-companion-history"');
    expect(body).toContain(`Declared companion: ${KAHEERA}`);
    expect(body).toContain(`aria-label="You, 20 life, Declared companion: ${KAHEERA}"`);
    expect(body).not.toContain('data-testid="board-card"');
  });
});

describe('the command zone', () => {
  const upgrade = { id: 18, registry_key: 2191, name: 'Immediate Action (Great Sable Stag)', zone: 'COMMAND', owner_id: 0, face_down: true } as unknown as CardState;
  const base: PlayerState = {
    id: 1, player_index: 1, is_active: false, is_agent: false, life: 10,
    hand: [], library_count: 0, zone_counts: { COMMAND: 1 }, graveyard: [], exile: [], stack: [], battlefield: [],
  };
  const props = (player: PlayerState, side: 'you' | 'opponent') => ({
    player, name: side === 'you' ? 'You' : 'Heuristic', caption: null, offers: [], live: true, side,
    onactivate: () => {}, onzone: () => {},
  });

  it('draws an opponent’s face-down card as a back, counted and never named', () => {
    const { body } = render(Plate, { props: props(base, 'opponent') });
    expect(body).toMatch(/<span[^>]*>Command<\/span>.*<\/span><b[^>]*>1<\/b>/);
    expect(body).toContain('aria-label="1 face-down card in the command zone"');
    expect(body.match(/class="command-back/g)).toHaveLength(1);
  });

  it('lists your own face-down card and says only you see it', () => {
    const { body } = render(Plate, { props: props({ ...base, player_index: 0, command: [upgrade] }, 'you') });
    expect(body).toContain('aria-label="Command: 1. Show cards"');
    expect(body).not.toContain('plate-face-down');
    expect(body).toContain('1 face down — only you see it');
  });

  it('shows no command row when the zone is empty', () => {
    expect(render(Plate, { props: props({ ...base, zone_counts: {} }, 'opponent') }).body).not.toContain('Command');
  });
});

it('lists the spell names cast this game, repeating a name cast twice', () => {
  const player: PlayerState = {
    id: 0, player_index: 0, is_active: true, is_agent: true, life: 20,
    hand: [], library_count: 30, zone_counts: {}, graveyard: [], exile: [], stack: [], battlefield: [],
    names_cast: ['Approach of the Second Sun', 'Approach of the Second Sun'],
  };
  const props = {
    player, name: 'You', caption: null, offers: [], live: true, side: 'you' as const,
    onactivate: () => {}, onzone: () => {},
  };
  expect(render(Plate, { props }).body)
    .toContain('data-testid="player-names-cast">Cast Approach of the Second Sun, Approach of the Second Sun</span>');
  expect(render(Plate, { props: { ...props, player: { ...player, names_cast: [] } } }).body)
    .not.toContain('player-names-cast');
});

it('shows the monarch and city’s blessing independently', () => {
  const player: PlayerState = {
    id: 0, player_index: 0, is_active: true, is_agent: true, life: 20,
    hand: [], library_count: 30, zone_counts: {}, graveyard: [], exile: [], stack: [], battlefield: [],
    citys_blessing: true,
    monarch: true,
  };
  const props = {
    player, name: 'You', caption: null, offers: [], live: true, side: 'you' as const,
    onactivate: () => {}, onzone: () => {},
  };
  const { body } = render(Plate, { props });
  expect(body).toContain('aria-label="You, 20 life, monarch, city’s blessing"');
  expect(body).not.toContain('player-ring');
  const tempted = render(Plate, { props: { ...props, player: { ...player, ring_temptations: 5 } } }).body;
  expect(tempted).toContain('data-testid="player-ring">Ring tempted 5</span>');
  expect(tempted).toContain('aria-label="You, 20 life, Ring tempted 5, monarch, city’s blessing"');
  expect(body).toContain('data-testid="player-monarch">Monarch</span>');
  const former = render(Plate, { props: { ...props, player: { ...player, monarch: false } } }).body;
  expect(former).not.toContain('player-monarch');
  expect(former).toContain('aria-label="You, 20 life, city’s blessing"');
  expect(body).toContain('data-testid="player-citys-blessing">City’s blessing</span>');
  expect(render(Plate, { props: { ...props, player: { ...player, citys_blessing: false } } }).body)
    .not.toContain('player-citys-blessing');
});

it('hands a promised extra turn off to the queue when control begins', () => {
  const player: PlayerState = {
    id: 0, player_index: 0, is_active: true, is_agent: true, life: 20,
    hand: [], library_count: 30, zone_counts: {}, graveyard: [], exile: [], stack: [], battlefield: [],
  };
  const plate = (active: boolean) => render(Plate, { props: {
    player: { ...player, extra_turns: active ? 1 : 0 },
    controls: [{ player: 0, controller: 1, whole_turn: true, active, effective: active, extra_turn_after: !active }],
    name: 'You', otherName: 'Ada', caption: null, offers: [], live: true, side: 'you',
    onactivate: () => {}, onzone: () => {},
  } }).body;
  expect(plate(false)).toContain('>Next turn controlled by Ada, then an extra turn</span>');
  const active = plate(true);
  expect(active).toContain('>Controlled by Ada</span>');
  expect(active).toContain('>1 extra turn queued</span>');
  expect(active).not.toContain('then an extra turn');
});

it('lists the damage a player\'s sources dealt this turn and omits it when none was', () => {
  const player: PlayerState = {
    id: 0, player_index: 0, is_active: true, is_agent: true, life: 20,
    hand: [], library_count: 30, zone_counts: {}, graveyard: [], exile: [], stack: [], battlefield: [],
    damage_dealt_this_turn: [[false, 1 << 3, 4], [true, 0, 2]],
  };
  const props = {
    player, name: 'You', caption: null, offers: [], live: true, side: 'you' as const,
    onactivate: () => {}, onzone: () => {},
  };
  const { body } = render(Plate, { props });
  expect(body).toContain('>Sources dealt 4 noncombat damage this turn (red then).</span>');
  expect(body).toContain('>Sources dealt 2 combat damage this turn (colorless then).</span>');
  expect(render(Plate, { props: { ...props, player: { ...player, damage_dealt_this_turn: [] } } }).body)
    .not.toContain('player-damage-dealt');
});
