import { render } from 'svelte/server';
import { afterEach, expect, it, vi } from 'vitest';
import { cardFace } from '$lib/card-faces.svelte';
import type { CardState, PermanentState } from '$lib/types';
import BoardCard from './BoardCard.svelte';
import Inspect from './Inspect.svelte';

const card: CardState = {
  id: 1, registry_key: 1, name: 'Forest', zone: 'HAND', owner_id: 0,
  power: 0, toughness: 0, mana_value: 0,
  types: {
    is_land: true, is_creature: false, is_spell: false, is_artifact: false,
    is_enchantment: false, is_planeswalker: false, is_battle: false,
  },
};
const permanent: PermanentState = {
  id: 2, name: card.name, controller_id: 0, tapped: false, summoning_sick: false,
  damage: 0, power: null, toughness: null, plus1_counters: 0,
  base_power: null, base_toughness: null,
};

it.each([
  { context: 'a recorded draw', card: { ...card, drawn_this_turn: true }, permanent: undefined, visible: true },
  { context: 'an omitted field', card, permanent: undefined, visible: false },
  { context: 'a false field', card: { ...card, drawn_this_turn: false }, permanent: undefined, visible: false },
  { context: 'a permanent', card: { ...card, drawn_this_turn: true }, permanent, visible: false },
])('renders draw history in inspection and the accessible name for $context', ({ card, permanent, visible }) => {
  const props = { name: card.name, card, permanent };
  const inspection = render(Inspect, { props: { ...props, text: '' } }).body;
  const board = render(BoardCard, { props: { ...props, width: 64 } }).body;

  expect(inspection.includes('>Drawn this turn</p>')).toBe(visible);
  const accessibleName = board.match(/aria-label="(Forest[^"]*)"/)?.[1];
  expect(accessibleName).toBeDefined();
  expect(accessibleName?.includes('drawn this turn')).toBe(visible);
});

it('shows who placed counters on a permanent even after the counters are gone', () => {
  const props = { name: card.name, text: '', permanent: { ...permanent,
    counters_put_this_turn: ['shield'], opponent_counters_put_this_turn: ['stun'] } };
  const inspection = render(Inspect, { props }).body;
  expect(inspection).toContain('controller put counters on it this turn: shield');
  expect(inspection).toContain('opponent put counters on it this turn: stun');
});

it('names the source of a color added to a card in hand', () => {
  const painted = { ...card, colors: ['Blue'], color_sources: ["Painter's Servant"] };
  const inspection = render(Inspect, { props: { name: card.name, card: painted, text: '' } }).body;
  expect(inspection).toContain("Colors: Blue from Painter's Servant");
});

it('reads effective permanent colors in inspection and the accessible name', () => {
  const props = { name: card.name, permanent: { ...permanent, colors: ['Blue', 'Red'], color_sources: ["Painter's Servant"] } };
  const inspection = render(Inspect, { props: { ...props, text: '' } }).body;
  const board = render(BoardCard, { props: { ...props, width: 64 } }).body;

  expect(inspection).toContain("Colors: Blue, Red from Painter's Servant");
  expect(board.match(/aria-label="Forest[^"]*"/)?.[0]).toContain("Colors: Blue, Red from Painter's Servant");
});

it.each([
  [{ discarded_this_turn: true }, 'Discarded this turn'],
  [{ from_battlefield_this_turn: true }, 'Put into the graveyard from the battlefield this turn'],
  [{}, 'Put into the graveyard this turn'],
] as const)('renders graveyard history for %s in Inspect and the tray accessible name', (origin, term) => {
  const graveyardCard = { ...card, zone: 'GRAVEYARD', put_into_graveyard_this_turn: true, ...origin };
  const inspection = render(Inspect, { props: { name: card.name, card: graveyardCard, text: '' } }).body;
  const tray = render(BoardCard, { props: { name: card.name, offered: graveyardCard, width: 64 } }).body;

  expect(inspection).toContain(`>${term}</p>`);
  expect(tray.match(/aria-label="Forest[^"]*"/)?.[0]).toContain(term.toLowerCase());
});

it('names the mana grant in Inspect and speech without crowding the land tile', () => {
  const label = '{T}: Add one mana of any color';
  const source = 'Chromatic Lantern';
  const props = { name: card.name, card, permanent: { ...permanent,
    granted_mana_abilities: [{ label, granted: true, source }] } };
  const inspection = render(Inspect, { props: { ...props, text: '' } }).body;
  expect(inspection).toContain('Add one mana of any color');
  expect(inspection).toContain(' · Chromatic Lantern');
  const board = render(BoardCard, { props: { ...props, width: 64 } }).body;
  expect(board.match(/aria-label="(Forest[^"]*)"/)?.[1]).toContain(`${label} · ${source}`);
  expect(board).not.toContain('class="chip ability');
});

it.each([
  ['Outpost Siege', 'Khans'],
  ['Outpost Siege', 'Dragons'],
  ["Painter's Servant", 'color Blue'],
])('reads the choice on %s in Inspect and the accessible name (%s)', (name, chosen) => {
  const colors = chosen === 'color Blue' ? ['Blue'] : undefined;
  const props = { name, permanent: { ...permanent, name, chosen, colors } };
  const board = render(BoardCard, { props: { ...props, width: 64 } }).body;
  const accessible = board.match(/aria-label="([^"]*)"/)?.[1];
  const inspection = render(Inspect, { props: { ...props, text: '' } }).body;
  for (const reading of [accessible, inspection]) {
    expect(reading).toContain(`chosen ${chosen}`);
    if (colors) expect(reading).toContain('Colors: Blue');
  }
});

it('shows a prototype’s active cost and characteristics in the stack preview and battlefield inspection', () => {
  const name = 'Phyrexian Fleshgorger';
  const active = { name, power: 3, toughness: 3, colors: ['Black'], prototype_cost: '{1}{B}{B}' };
  const spell = { ...card, ...active, zone: 'STACK', mana_value: 3, types: {
    ...card.types, is_land: false, is_creature: true, is_artifact: true,
  } };
  const creature = { ...permanent, ...active, base_power: 3, base_toughness: 3 };
  const board = render(BoardCard, { props: { name, card: spell, width: 64 } }).body;
  expect(board).toContain('title="{1}{B}{B}"');
  for (const subject of [{ card: spell }, { permanent: creature }]) {
    const inspection = render(Inspect, { props: { name, text: '', ...subject } }).body;
    expect(inspection).toContain('title="{1}{B}{B}"');
    expect(inspection).toContain('>3/3</b>');
    expect(inspection).toContain('Colors: Black');
  }
});

afterEach(() => { vi.unstubAllGlobals(); });

it('shows starting defense in hand, on the battlefield, and from a loaded card face', async () => {
  const props = { name: 'Invasion of Gobakhan', text: '' };
  for (const source of [
    { card: { ...card, printed_defense: 3 } },
    { permanent: { ...permanent, printed_defense: 3, counters: { defense: 1 } } },
  ]) {
    expect(render(Inspect, { props: { ...props, ...source } }).body).toContain('Starting defense 3');
  }
  vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({
    'Invasion of Gobakhan': {
      cost: '{1}{W}', colors: ['W'], type_line: 'Battle — Siege',
      keywords: [], power: null, toughness: null, printed_defense: 3,
    },
  }))));
  cardFace({ target: 'Invasion of Gobakhan', of: 'card' });
  await vi.waitFor(() => expect(cardFace({ target: 'Invasion of Gobakhan', of: 'card' })?.printed_defense).toBe(3));
  expect(render(Inspect, { props }).body).toContain('Starting defense 3');
});
