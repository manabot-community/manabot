import { describe, expect, it } from 'vitest';

import type { Observation, PresentationEvent } from '$lib/types';
import {
  beatTags,
  loadWalkPace,
  walkDelay,
  computeStopDeltas,
  cursorView,
  liveWalkStops,
  scrubberStops,
  sharedLaterCount,
  unreadWalkStops,
  walkStops,
} from './beats';
import type { StepBoard } from './boards';
import { buildHistory, turnAt } from './history';

const EMPTY = { objects: {}, players: {}, stacks: {} };
const PLAYERS = { youSeat: 0, you: 'You', opponent: 'Heuristic' };
const obs = (label: string): Observation => ({ label }) as unknown as Observation;

function ev(
  seq: number,
  kind: PresentationEvent['kind'],
  extra: Partial<PresentationEvent> = {},
): PresentationEvent {
  return {
    seq,
    from_revision: seq,
    to_revision: seq + 1,
    caused_by: null,
    group: seq,
    importance: 'normal',
    suggested_ms: 0,
    sound: null,
    kind,
    ...extra,
  };
}

describe('walk stops over kept boards', () => {
  it('tells each of two identical combat hits in one stop', () => {
    const giant = (entity: number) => ({ objects: { [`${entity}:1`]: 'Hill Giant' } });
    const events: PresentationEvent[] = [
      ev(10, { kind: 'turn_started', player: 1, turn_number: 14 }),
      ev(11, { kind: 'attack_group', attackers: [{ entity: 5, incarnation: 1 }, { entity: 6, incarnation: 1 }], defender: { kind: 'player', id: 0 } }, {
        labels: { objects: { '5:1': 'Hill Giant', '6:1': 'Hill Giant' } },
      }),
      ev(12, { kind: 'damage', source: { kind: 'object', id: { entity: 5, incarnation: 1 } }, target: { kind: 'player', id: 0 }, amount: 3 }, { labels: giant(5) }),
      ev(13, { kind: 'damage', source: { kind: 'object', id: { entity: 6, incarnation: 1 } }, target: { kind: 'player', id: 0 }, amount: 3 }, { labels: giant(6) }),
    ];
    const boards: StepBoard[] = [
      { first: 11, last: 11, projection: obs('attack') },
      { first: 12, last: 13, projection: obs('damage') },
    ];
    const stops = walkStops(buildHistory(events, () => EMPTY, PLAYERS), boards);
    expect(stops.at(-1)?.caption).toBe('Hill Giant dealt 3 to you · Hill Giant dealt 3 to you');
  });

  it('groups lines sharing one kept board into one stop and separates cast, damage, death and trigger', () => {
    const events: PresentationEvent[] = [
      ev(40, { kind: 'turn_started', player: 1, turn_number: 6 }),
      ev(41, { kind: 'cast', object: { entity: 12, incarnation: 1 }, controller: 1, stack: 12 }, {
        labels: { objects: { '12:1': 'Lightning Strike' }, stacks: { '12': 'Lightning Strike' } },
      }),
      ev(42, { kind: 'targeted', source: { kind: 'stack', id: 12 }, target: { kind: 'object', id: { entity: 19, incarnation: 1 } } }, {
        cause: 41,
        group: 41,
        labels: { objects: { '19:1': 'Earth Kingdom Jailer' } },
      }),
      ev(43, { kind: 'resolved', stack: 12 }, {
        cause: 41,
        group: 41,
        labels: { stacks: { '12': 'Lightning Strike' } },
      }),
      ev(44, { kind: 'damage', source: { kind: 'stack', id: 12 }, target: { kind: 'object', id: { entity: 19, incarnation: 1 } }, amount: 3 }, {
        cause: 43,
        group: 41,
        labels: { objects: { '19:1': 'Earth Kingdom Jailer' }, stacks: { '12': 'Lightning Strike' } },
      }),
      ev(45, { kind: 'died', objects: [{ entity: 19, incarnation: 1 }] }, {
        cause: 43,
        group: 41,
        rule: 'lethal_damage',
        labels: { objects: { '19:1': 'Earth Kingdom Jailer' } },
      }),
      ev(46, { kind: 'triggered', source: { entity: 24, incarnation: 1 }, controller: 1, stack: 24 }, {
        cause: 45,
        group: 41,
        labels: { objects: { '24:1': 'Tiger-Seal' } },
      }),
      ev(47, { kind: 'ability_resolved', source: { entity: 24, incarnation: 1 }, stack: 24 }, {
        cause: 46,
        group: 41,
        labels: { objects: { '24:1': 'Tiger-Seal' } },
      }),
      ev(48, { kind: 'drew', player: 1 }, {
        cause: 47,
        group: 41,
      }),
    ];
    const boards: StepBoard[] = [
      { first: 41, last: 42, projection: obs('cast') },
      { first: 43, last: 44, projection: obs('damage') },
      { first: 45, last: 45, projection: obs('died') },
      { first: 46, last: 46, projection: obs('trigger') },
      { first: 47, last: 48, projection: obs('resolved-and-drew') },
    ];
    const turns = buildHistory(events, () => EMPTY, PLAYERS);
    const stops = walkStops(turns, boards);

    expect(stops.map(s => ({ seq: s.seq, moveStart: s.moveStart, caption: s.caption }))).toEqual([
      { seq: 41, moveStart: true, caption: 'Heuristic cast Lightning Strike, targeting Earth Kingdom Jailer' },
      { seq: 44, moveStart: false, caption: 'Lightning Strike dealt 3 to Earth Kingdom Jailer' },
      { seq: 45, moveStart: false, caption: 'Earth Kingdom Jailer died · lethal damage' },
      { seq: 46, moveStart: false, caption: 'Trigger · Tiger-Seal' },
      // Ability resolved and drew share board 47..48, so they form one stop.
      { seq: 47, moveStart: false, caption: "Tiger-Seal's trigger resolved · Heuristic drew a card" },
    ]);
    const beats = liveWalkStops(turns, boards, events, PLAYERS);
    expect(beats.map(b => [b.seq, b.briskMs])).toEqual([[41, 1100], [45, 1600], [47, 800]]);
    expect(beats[1].seqs).toEqual([44, 45]);
    expect(beats[1].caption).toContain('Earth Kingdom Jailer died');
    expect(beats[2].caption).toBe('Heuristic drew a card');
    expect(unreadWalkStops(beats, 41).map(s => s.seq)).toEqual([45, 47]);
    expect(unreadWalkStops(beats, 48)).toEqual([]);

    // Scrubber click / hold selects `scope: 'stop'`, preserving both lines, seqs, and full caption of the multi-line stop.
    const heldStop = cursorView(turns, stops, { seq: 47, scope: 'stop' });
    expect([...heldStop.lineIds]).toEqual(['seq-47', 'seq-48']);
    expect([...heldStop.seqs]).toEqual([47, 48]);
    expect(heldStop.caption).toBe("Tiger-Seal's trigger resolved · Heuristic drew a card");

    // Clicking an individual history line or pressing ← → selects `scope: 'line'`, focusing only that line.
    const singleLine = cursorView(turns, stops, { seq: 47, scope: 'line' });
    expect([...singleLine.lineIds]).toEqual(['seq-47']);
    expect([...singleLine.seqs]).toEqual([47]);
    expect(singleLine.caption).toBe("Tiger-Seal's trigger resolved");
  });

  it('keeps your spell, its consequences and the next draw step in History only', () => {
    const events: PresentationEvent[] = [
      ev(1, { kind: 'turn_started', player: 0, turn_number: 1 }),
      ev(2, { kind: 'cast', object: { entity: 10, incarnation: 1 }, controller: 0, stack: 10 }, {
        caused_by: 'cmd-1',
        labels: { objects: { '10:1': 'Lightning Strike' }, stacks: { '10': 'Lightning Strike' } },
      }),
      ev(3, { kind: 'targeted', source: { kind: 'stack', id: 10 }, target: { kind: 'object', id: { entity: 19, incarnation: 1 } } }, {
        cause: 2,
        group: 2,
        labels: { objects: { '19:1': 'Earth Kingdom Jailer' } },
      }),
      ev(4, { kind: 'resolved', stack: 10 }, {
        cause: 2,
        group: 2,
        labels: { stacks: { '10': 'Lightning Strike' } },
      }),
      ev(5, { kind: 'damage', source: { kind: 'stack', id: 10 }, target: { kind: 'object', id: { entity: 19, incarnation: 1 } }, amount: 3 }, {
        cause: 4,
        group: 2,
        labels: { objects: { '19:1': 'Earth Kingdom Jailer' }, stacks: { '10': 'Lightning Strike' } },
      }),
      ev(6, { kind: 'died', objects: [{ entity: 19, incarnation: 1 }] }, {
        cause: 4,
        group: 2,
        rule: 'lethal_damage',
        labels: { objects: { '19:1': 'Earth Kingdom Jailer' } },
      }),
      ev(7, { kind: 'turn_started', player: 1, turn_number: 2 }),
      ev(8, { kind: 'drew', player: 1 }, { rule: 'draw_step' }),
    ];
    const boards: StepBoard[] = [
      { first: 2, last: 3, projection: obs('cast') },
      { first: 4, last: 5, projection: obs('damage') },
      { first: 6, last: 6, projection: obs('died') },
    ];
    const turns = buildHistory(events, () => EMPTY, PLAYERS);
    expect(walkStops(turns, boards).map(s => s.seq)).toEqual([2, 5, 6, 8]);
    expect(liveWalkStops(turns, boards, events, PLAYERS)).toEqual([]);
  });

  it('skips your own attack trigger but keeps triggers caused by an opponent', () => {
    const source = { entity: 1, incarnation: 1 };
    const events = [
      ev(1, { kind: 'turn_started', player: 0, turn_number: 1 }),
      ev(2, { kind: 'attack_group', attackers: [source], defender: { kind: 'player', id: 1 } }, { caused_by: 'attack' }),
      ev(3, { kind: 'triggered', source, controller: 0, stack: 2 }, { caused_by: 'attack' }),
      ev(4, { kind: 'ability_resolved', source, stack: 2 }),
      ev(5, { kind: 'triggered', source, controller: 0, stack: 3 }),
      ev(6, { kind: 'ability_resolved', source, stack: 3 }),
    ];
    const beats = liveWalkStops(buildHistory(events, () => EMPTY, PLAYERS), [], events, PLAYERS);
    expect(beats.map(b => b.seq)).toEqual([6]);
  });

  it('takes 3.6 seconds to reach blocks on Brisk, including the counter but no draw or announcement', () => {
    const object = (entity: number) => ({ entity, incarnation: 1 });
    const events = [
      ev(1, { kind: 'turn_started', player: 1, turn_number: 10 }),
      ev(2, { kind: 'drew', player: 1 }, { rule: 'draw_step' }),
      ev(3, { kind: 'land_played', player: 1, object: object(10) }),
      ev(4, { kind: 'cast', controller: 1, object: object(11), stack: 11 }, { labels: { objects: { '11:1': 'Suki' } } }),
      ev(5, { kind: 'resolved', stack: 11 }),
      ev(6, { kind: 'triggered', source: object(12), controller: 1, stack: 13 }, { cause: 5 }),
      ev(7, { kind: 'ability_resolved', source: object(12), stack: 13 }),
      ev(8, { kind: 'counters', object: object(12), counter: 'plus_one_plus_one', count: 1, total: 3 }, { cause: 7 }),
      ev(9, { kind: 'attack_group', attackers: [12, 14, 15, 16].map(object), defender: { kind: 'player', id: 0 } }),
      ev(10, { kind: 'blocked', attacker: object(12), blockers: [object(19)] }, { caused_by: 'block' }),
    ];
    const boards = [{ first: 7, last: 8, projection: obs('counter') }];
    const beats = liveWalkStops(buildHistory(events, () => EMPTY, PLAYERS), boards, events, PLAYERS);
    expect(beats.map(b => [b.seq, b.briskMs])).toEqual([[3, 500], [5, 1100], [7, 800], [9, 1200]]);
    expect(beats[2].caption).toMatch(/^\+1\/\+1 counter/);
    expect(beats[3].caption).toBe('Heuristic attacked with 4 creatures');
    expect(loadWalkPace()).toBe('brisk');
    expect(beats.map(b => walkDelay(b.briskMs, 'study'))).toEqual([875, 1925, 1400, 2100]);
    expect(walkDelay(500, 'off')).toBe(0);
    expect(unreadWalkStops(beats, 4).map(b => b.seq)).toEqual([7, 9]);
    const board = (...ids: number[]) => ({ opponent: { battlefield: ids.map(id => ({ id, name: 'Suki' })) },
      agent: { player_index: 0 } }) as unknown as Observation;
    expect([...beatTags(beats[1], board(20, 21), board(20)).cards]).toEqual([[21, 'Cast']]);
    expect(beatTags(beats[2], board(), null).cards.get(12)).toBe('+1/+1');
  });

  it('gives combat damage and its deaths one result beat regardless of size', () => {
    const obj = (entity: number) => ({ kind: 'object' as const, id: { entity, incarnation: 1 } });
    const events = [
      ev(1, { kind: 'damage', source: obj(1), target: obj(2), amount: 2 }),
      ev(2, { kind: 'damage', source: obj(2), target: obj(1), amount: 3 }),
      ev(3, { kind: 'damage', source: obj(3), target: obj(4), amount: 2 }),
      ev(4, { kind: 'damage', source: obj(5), target: { kind: 'player', id: 0 }, amount: 2 }),
      ev(5, { kind: 'died', objects: [obj(1).id, obj(4).id] }, { cause: 2, rule: 'lethal_damage' }),
      ...[6, 7, 8, 9, 10].map(id => ev(id, { kind: 'damage', source: obj(id), target: { kind: 'player', id: 0 }, amount: 3 })),
    ];
    const boards = [{ first: 1, last: 4, projection: obs('damage') }, { first: 6, last: 10, projection: obs('lethal') }];
    const beats = liveWalkStops(buildHistory(events, () => EMPTY, PLAYERS), boards, events, PLAYERS);
    expect(beats.map(b => [b.seq, b.briskMs])).toEqual([[5, 1200], [6, 1200]]);
    expect(beats[0].caption).toMatch(/^You took 2 damage · .* died/);
    expect(beats[1].caption).toBe('You took 15 damage');
    const replay = walkStops(buildHistory(events, () => EMPTY, PLAYERS), boards, events);
    expect(replay.map(stop => stop.seqs)).toEqual([[1, 2, 3, 4, 5], [6, 7, 8, 9, 10]]);
    expect(replay[0].seq).toBe(5);
  });

  it('selects the cursor turn or the latest turn with a move for the scrubber', () => {
    const events: PresentationEvent[] = [
      ev(1, { kind: 'turn_started', player: 0, turn_number: 1 }),
      ev(2, { kind: 'land_played', object: { entity: 10, incarnation: 1 }, player: 0 }, {
        caused_by: 'cmd-1',
        labels: { objects: { '10:1': 'Island' } },
      }),
      ev(3, { kind: 'turn_started', player: 1, turn_number: 2 }),
      ev(4, { kind: 'land_played', object: { entity: 11, incarnation: 1 }, player: 1 }, {
        labels: { objects: { '11:1': 'Plains' } },
      }),
      ev(5, { kind: 'turn_started', player: 0, turn_number: 3 }),
      ev(6, { kind: 'drew', player: 0, object: { entity: 12, incarnation: 1 } }, {
        rule: 'draw_step',
        labels: { objects: { '12:1': 'Mountain' } },
      }),
    ];
    const turns = buildHistory(events, () => EMPTY, PLAYERS);
    const stops = liveWalkStops(turns, [], events, PLAYERS);
    // At now (cursor null), scrubber shows Turn 2 (latest turn with a non-draw-step move).
    expect(scrubberStops(stops, null)).toMatchObject({ turn: 2 });
    expect(scrubberStops(stops, null).stops.map(s => s.seq)).toEqual([4]);
    expect(scrubberStops(stops, 1)).toEqual({ turn: 1, stops: [] });
    expect(cursorView(turns, stops, { seq: 2, scope: 'line' }).caption).toBe('You played Island');
    expect(sharedLaterCount(turns, 2, 6)).toBe(2);
  });

  it('computes per-stop deltas for P/T pumps, shrinks, player damage, and life changes', () => {
    const events: PresentationEvent[] = [
      ev(1, { kind: 'pt_changed', objects: [{ entity: 10, incarnation: 0 }, { entity: 11, incarnation: 0 }], power: 1, toughness: 0 }),
      ev(2, { kind: 'pt_changed', objects: [{ entity: 12, incarnation: 0 }], power: -2, toughness: -2 }),
      ev(3, { kind: 'damage', source: { kind: 'object', id: { entity: 10, incarnation: 0 } }, target: { kind: 'player', id: 0 }, amount: 3 }),
      ev(4, { kind: 'life', player: 1, amount: 3, total: 23 }),
      ev(5, { kind: 'life', player: 0, amount: -1, total: 16 }),
      ev(6, { kind: 'life', player: 1, amount: -3, total: 20 }),
    ];
    const proj = { agent: { id: 0, player_index: 0 }, opponent: { id: 1, player_index: 1 } } as unknown as Observation;
    const deltas = computeStopDeltas(events, new Set([1, 2, 3, 4]), proj);
    expect(deltas.objects.get(10)).toEqual([{ kind: 'pump', text: '+1/+0' }]);
    expect(deltas.objects.get(11)).toEqual([{ kind: 'pump', text: '+1/+0' }]);
    expect(deltas.objects.get(12)).toEqual([{ kind: 'damage', text: '−2/−2' }]);
    expect(deltas.players.get(0)).toBe(-3);
    expect(deltas.players.get(1)).toBe(3);

    // Non-damage life loss produces a negative delta; cancelling gain + loss omits zero.
    const drain = computeStopDeltas(events, new Set([5, 4]), proj);
    expect(drain.players.get(0)).toBe(-1);
    expect(drain.players.get(1)).toBe(3);
    const netZero = computeStopDeltas(events, new Set([4, 6]), proj);
    expect(netZero.players.has(1)).toBe(false);
  });
});
describe('the turn an event happened in', () => {
  const events = [
    ev(10, { kind: 'turn_started', player: 1, turn_number: 10 }),
    ev(11, { kind: 'land_played', object: { entity: 1, incarnation: 1 }, player: 1 }),
    ev(12, { kind: 'turn_started', player: 0, turn_number: 11 }),
  ];

  it('is the last turn start at or before it', () => {
    expect(turnAt(events, 11)).toBe(10);
    expect(turnAt(events, 12)).toBe(11);
    expect(turnAt(events, 40)).toBe(11);
  });

  it('is unknown before the first retained turn start', () => {
    expect(turnAt(events, 9)).toBeNull();
  });
});
