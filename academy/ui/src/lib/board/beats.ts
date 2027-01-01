/** Play and Replay share one history cursor. Only live play condenses the
 * intervening moves into timed beats. Every line stays selectable by hand. */
import { objectLabelKey } from '$lib/presentation';
import type { Observation, PresentationEvent } from '$lib/types';
import { findBoard, type StepBoard } from './boards';
import {
  flattenHistory,
  lineAtCursor,
  type CursorSelection,
  type FlatHistoryLine,
  type HistoryTurn,
} from './history';
import { combatHit } from './exchange';
import { playerIndex } from './recent';
import { tellCounter, tellPtDelta, type TellPlayers } from './tell';

export interface CursorView {
  stop: WalkStop | null;
  line: FlatHistoryLine | null;
  lineIds: ReadonlySet<string>;
  sourceSeq: number | null;
  subjects: Set<number>;
  seqs: ReadonlySet<number>;
  caption: string;
}

const EMPTY_CURSOR_VIEW: CursorView = {
  stop: null,
  line: null,
  lineIds: new Set(),
  sourceSeq: null,
  subjects: new Set(),
  seqs: new Set(),
  caption: '',
};

/**
 * Resolve what the board, rail and caption focus for `selection`.
 * `scope: 'stop'` (walk, scrubber tick, "Replay turn") keeps every
 * line, subject, seq and caption phrase of the kept board stop intact even
 * when the walk is paused; `scope: 'line'` (clicking a history line, ← →, or
 * a Review sub-step) focuses that exact line.
 */
export function cursorView(
  turns: readonly HistoryTurn[],
  stops: readonly WalkStop[],
  selection: CursorSelection | null,
): CursorView {
  if (selection === null) return EMPTY_CURSOR_VIEW;
  const stop = stops.find(candidate => stopHasSeq(candidate, selection.seq)) ?? null;
  const line = lineAtCursor(turns, selection.seq);
  const useStop = selection.scope === 'stop' && stop !== null;
  const lineIds = useStop
    ? new Set(stop.lineIds)
    : line
      ? new Set([line.line.id])
      : new Set(stop?.lineIds ?? []);
  const subjects = new Set(
    useStop ? stop.subjects : (line?.line.subjects ?? stop?.subjects ?? []),
  );
  const seqs = useStop
    ? new Set(stop.seqs)
    : new Set(line?.line.seqs ?? stop?.seqs ?? [selection.seq]);
  const caption = (useStop ? stop.caption : line?.line.sentence) ?? stop?.caption ?? '';
  return {
    stop,
    line,
    lineIds,
    sourceSeq: line?.line.sourceSeq ?? null,
    subjects,
    seqs,
    caption,
  };
}

export interface StopDelta {
  kind: 'damage' | 'counters' | 'pump';
  text: string;
}

export interface StopDeltas {
  objects: Map<number, StopDelta[]>;
  /** Signed net life delta per player index (`< 0` damage/life loss, `> 0` life gain). */
  players: Map<number, number>;
}

/** Whether `stop` owns cursor `seq` (as its representative seq or a folded event seq). */
export function stopHasSeq(stop: Pick<WalkStop, 'seq' | 'seqs'>, seq: number): boolean {
  return stop.seq === seq || stop.seqs.includes(seq);
}

/** Per-stop damage, life, P/T and counter badges drawn on cards and player plates while walking or looking back. */
export function computeStopDeltas(
  events: readonly PresentationEvent[],
  activeSeqs: ReadonlySet<number>,
  projection: Pick<Observation, 'agent' | 'opponent'>,
): StopDeltas {
  const objects = new Map<number, StopDelta[]>();
  const players = new Map<number, number>();
  if (activeSeqs.size === 0) return { objects, players };
  const objectDamage = new Map<number, number>();
  const addObjectDelta = (id: number, delta: StopDelta, prepend = false): void => {
    const list = objects.get(id) ?? [];
    if (prepend) list.unshift(delta);
    else list.push(delta);
    objects.set(id, list);
  };
  for (const event of events) {
    if (!activeSeqs.has(event.seq)) continue;
    if (event.kind.kind === 'damage') {
      if (event.kind.target.kind === 'object') {
        const id = event.kind.target.id.entity;
        objectDamage.set(id, (objectDamage.get(id) ?? 0) + event.kind.amount);
      } else if (event.kind.target.kind === 'player') {
        const idx = playerIndex(projection, event.kind.target.id);
        if (idx !== null) players.set(idx, (players.get(idx) ?? 0) - event.kind.amount);
      }
    } else if (event.kind.kind === 'life') {
      const idx = playerIndex(projection, event.kind.player);
      if (idx !== null) players.set(idx, (players.get(idx) ?? 0) + event.kind.amount);
    } else if (event.kind.kind === 'counters') {
      addObjectDelta(event.kind.object.entity, { kind: 'counters', text: `${tellCounter(event.kind.counter)} · ${event.kind.total}` });
    } else if (event.kind.kind === 'pt_changed') {
      const text = tellPtDelta(event.kind.power, event.kind.toughness);
      const kind = event.kind.power <= 0 && event.kind.toughness <= 0 ? 'damage' : 'pump';
      for (const obj of event.kind.objects) addObjectDelta(obj.entity, { kind, text });
    }
  }
  for (const [id, amount] of objectDamage) addObjectDelta(id, { kind: 'damage', text: `−${amount}` }, true);
  for (const [idx, delta] of players) {
    if (delta === 0) players.delete(idx);
  }
  return { objects, players };
}

export interface WalkStop {
  /** Cursor on the board that shows the outcome of this stop. */
  seq: number;
  /** All event seqs folded into lines of this stop. */
  seqs: number[];
  /** `HistoryLine.id` values belonging to this stop (highlighted in the rail). */
  lineIds: string[];
  /** Turn number this stop belongs to. */
  turn: number | null;
  /** True when this stop starts a player move (drawn as a heavier scrubber tick). */
  moveStart: boolean;
  /** Sentence caption for this stop's line(s), including any rule. */
  caption: string;
  /** Board objects raised while the cursor rests on this stop. */
  subjects: number[];
  /** True when this stop belongs solely to the person's own move or draw step. */
  yoursOnly: boolean;
}

/** Lines sharing the same exact kept board happen at once. A fallback
 * projection can stand for several distinct steps, so keep those separate. */
function groupLines<T extends FlatHistoryLine>(lines: T[], boards: readonly StepBoard[]): T[][] {
  const groups: T[][] = [];
  let previous: StepBoard | null = null;
  for (const item of lines) {
    const board = findBoard(boards, item.cursor);
    const group = groups.at(-1);
    if (group && board && !board.fallback && board === previous && group[0].turn === item.turn) {
      group.push(item);
    } else {
      groups.push([item]);
    }
    previous = board;
  }
  return groups;
}

function boardStop(group: FlatHistoryLine[]): WalkStop {
  const ids = new Set(group.map(({ line }) => line.id));
  return {
    seq: group[0].cursor,
    seqs: [...new Set(group.flatMap(({ line }) => line.seqs))],
    lineIds: [...ids],
    turn: group[0].turn,
    moveStart: group.some(({ line }) => line.isMove),
    caption: group.filter(({ line, parent }) =>
      line.sentence && !(parent && ids.has(parent.id) && parent.sentence.includes(line.sentence)),
    ).map(({ line }) => line.sentence).join(' · '),
    subjects: [...new Set(group.flatMap(({ line }) => line.subjects))],
    yoursOnly: group.every(({ line, parent, ownerSide }) =>
      line.actor === 'you' || parent?.actor === 'you' || (ownerSide === 'you' && line.rule === 'draw_step')),
  };
}

// Combat damage and its state-based deaths share the post-damage board.
// A fallback recording may have no separate board for the simultaneous hits.
function damageGroups<T extends FlatHistoryLine>(
  groups: T[][],
  eventOf: (item: T) => PresentationEvent | undefined,
  includeSpells: boolean,
): T[][] {
  const joined: T[][] = [];
  for (const group of groups) {
    const previous = joined.at(-1);
    if (previous && previous[0].turn === group[0].turn) {
      const last = eventOf(previous.at(-1)!);
      const sameHits = last && combatHit(last) && group.every(item => {
        const event = eventOf(item);
        return event && combatHit(event) && event.from_revision === last.from_revision;
      });
      const deaths = group.every(item => eventOf(item)?.kind.kind === 'died') && previous.some(item => {
        const event = eventOf(item);
        return event && (includeSpells ? event.kind.kind === 'damage' : combatHit(event));
      });
      if (sameHits || deaths) {
        previous.push(...group);
        continue;
      }
    }
    joined.push(group);
  }
  return joined;
}

/** Recorded playback keeps both seats and the individual boards of spell resolutions. */
export function walkStops(turns: readonly HistoryTurn[], boards: readonly StepBoard[], events: readonly PresentationEvent[] = []): WalkStop[] {
  const bySeq = new Map(events.map(event => [event.seq, event]));
  const eventOf = (item: FlatHistoryLine) => bySeq.get(item.line.seq ?? -1);
  return damageGroups(groupLines(flattenHistory(turns), boards), eventOf, false).map(group => {
    const stop = boardStop(group);
    if (group.some(item => eventOf(item)?.kind.kind === 'died')) stop.seq = group.at(-1)!.cursor;
    return stop;
  });
}

export interface LiveBeat extends WalkStop {
  briskMs: number;
  /** Primary events, excluding absorbed passes, targets and resolutions. */
  events: PresentationEvent[];
}

function beatDuration(events: PresentationEvent[]): number {
  if (events.some(combatHit)) return 1200;
  let ms = 0;
  for (const event of events) {
    const k = event.kind;
    switch (k.kind) {
      case 'land_played': ms = Math.max(ms, 500); break;
      case 'cast': case 'activated': ms = Math.max(ms, 1100); break;
      case 'attack_group': case 'blocked': ms = Math.max(ms, 1200); break;
      case 'died': case 'destroyed': case 'lost': ms = Math.max(ms, 1600); break;
      case 'damage': ms = Math.max(ms, 1000); break;
      default: ms = Math.max(ms, 800);
    }
  }
  return ms;
}

interface LiveLine extends FlatHistoryLine {
  event: PresentationEvent;
}

/** Keep mass combat readable at a glance. The rail still names every hit. */
function beatCaption(group: LiveLine[], players: TellPlayers, full: string): string {
  const first = group[0].event.kind;
  if (first.kind === 'attack_group' && first.attackers.length > 1 && first.defender.kind === 'player' && !group.some(item => combatHit(item.event))) {
    const side = first.defender.id === players.youSeat ? players.opponent : players.you;
    return `${side} attacked with ${first.attackers.length} creatures`;
  }
  if (group.length === 1) return full;
  const deaths: string[] = [];
  const hits = new Map<number, number>();
  for (const { event, line } of group) {
    const k = event.kind;
    if (k.kind === 'died') deaths.push(line.sentence);
    if (k.kind === 'damage' && k.target.kind === 'player') {
      hits.set(k.target.id, (hits.get(k.target.id) ?? 0) + k.amount);
    }
  }
  if (deaths.length || hits.size > 0 && group.every(({ event }) =>
    ['damage', 'attack_group', 'blocked'].includes(event.kind.kind))) {
    const damage = [...hits].map(([target, total]) =>
      `${target === players.youSeat ? players.you : players.opponent} took ${total} damage`);
    return [...damage, ...deaths].join(' · ');
  }
  if (first.kind === 'ability_resolved') return group.slice(1).map(({ line }) => line.sentence).join(' · ');
  return full;
}

/** Leave personal commands and bookkeeping in History. Filter before grouping
 * so a shared board cannot replay a move alongside its reply. */
export function liveWalkStops(
  turns: readonly HistoryTurn[],
  boards: readonly StepBoard[],
  events: readonly PresentationEvent[],
  players: TellPlayers,
): LiveBeat[] {
  const bySeq = new Map(events.map(event => [event.seq, event]));
  const own = new Set<number>();
  const ownCommands = new Set<string>();
  const lines: LiveLine[] = [];
  for (const item of flattenHistory(turns)) {
    const { line, parent } = item;
    const event = line.seq === null ? undefined : bySeq.get(line.seq);
    if (!event) continue;
    // An attack trigger can be a root event of the same command. Keep
    // triggers caused by the opponent (including triggers on your cards).
    const ownMove = line.isMove && (line.side === 'you'
      || (event.kind.kind === 'attack_group' && item.ownerSide === 'you'));
    if (ownMove && event.caused_by) ownCommands.add(event.caused_by);
    const followsOwnMove = parent?.seq != null && own.has(parent.seq);
    const ownEffect = event.kind.kind === 'triggered'
      ? line.side === 'you' && (followsOwnMove || (event.caused_by !== null && ownCommands.has(event.caused_by)))
      : followsOwnMove || (line.sourceSeq !== null && own.has(line.sourceSeq));
    if (ownMove || ownEffect) {
      own.add(event.seq);
      continue;
    }
    if (line.rule === 'draw_step' || event.kind.kind === 'triggered') continue;

    // When the only child is an announcement, show the permanent that
    // entered, just as for a spell that resolved without any children.
    const resolved = event.kind.kind === 'cast' && line.children.every(child =>
      child.seq !== null && bySeq.get(child.seq)?.kind.kind === 'triggered')
      ? line.seqs.find(seq => bySeq.get(seq)?.kind.kind === 'resolved') : undefined;
    lines.push({ ...item, event, cursor: resolved ?? item.cursor });
  }

  const groups = damageGroups(groupLines(lines, boards), item => item.event, true);
  const beats: LiveBeat[] = [];
  for (const group of groups) {
    const cursor = group.some(({ event }) => event.kind.kind === 'died') ? group.at(-1)!.cursor : group[0].cursor;
    const stop = boardStop(group);
    const facts = group.map(item => item.event);
    beats.push({
      ...stop, seq: cursor, events: facts, briskMs: beatDuration(facts),
      caption: beatCaption(group, players, stop.caption),
    });
  }
  return beats;
}

/** An already presented cast can acquire a folded resolution on a later frame. */
export function unreadWalkStops(stops: readonly LiveBeat[], shownSeq: number): LiveBeat[] {
  return stops.filter(stop => stop.events.some(event => event.seq > shownSeq));
}

export function scrubberStops(stops: readonly LiveBeat[], cursorTurn: number | null) {
  const turn = cursorTurn ?? stops.at(-1)?.turn ?? null;
  return { turn, stops: stops.filter(stop => stop.turn === turn) };
}

/**
 * When a line shares a fallback board (dropped past one Command's position cap
 * or a recording without per-line `boards`), count how many later selectable
 * lines share that same board.
 */
export function sharedLaterCount(
  turns: readonly HistoryTurn[],
  cursor: number,
  lastSeq: number,
): number {
  const flat = flattenHistory(turns);
  let count = 0;
  for (const item of flat) {
    if (item.cursor > cursor && item.cursor <= lastSeq) count += 1;
  }
  return count;
}

// ———————————————————————————————————————— Pace

export const WALK_PACES = [
  { id: 'study', label: 'Study' },
  { id: 'brisk', label: 'Brisk' },
  { id: 'off', label: 'Off' },
] as const;
export type WalkPace = typeof WALK_PACES[number]['id'];

export function walkDelay(briskMs: number, pace: WalkPace): number {
  return pace === 'off' ? 0 : pace === 'study' ? briskMs * 1.75 : briskMs;
}

const PACE_STORAGE_KEY = 'academy.table.pace';

export function loadWalkPace(): WalkPace {
  try {
    const raw = typeof localStorage !== 'undefined' ? localStorage.getItem(PACE_STORAGE_KEY) : null;
    if (raw === 'study' || raw === 'brisk' || raw === 'off') return raw;
  } catch { /* Default to Brisk when storage is unavailable. */ }
  return 'brisk';
}

export function saveWalkPace(pace: WalkPace): void {
  try {
    if (typeof localStorage !== 'undefined') localStorage.setItem(PACE_STORAGE_KEY, pace);
  } catch { /* Preference persistence is best-effort. */ }
}

/** Tag only the acting or changed card. Other subjects (such as targets) keep
 * their normal history emphasis. A spell becomes a new entity on entry. */
export function beatTags(beat: LiveBeat | undefined, board: Observation, prior: Observation | null) {
  const cards = new Map<number, string>();
  const spells = new Set<number>();
  const sources: number[] = [];
  for (const event of beat?.events ?? []) {
    const k = event.kind;
    switch (k.kind) {
      case 'land_played': cards.set(k.object.entity, 'Played'); break;
      case 'cast': {
        spells.add(k.object.entity);
        const side = k.controller === board.agent.player_index ? 'agent' : 'opponent';
        const key = objectLabelKey(k.object);
        const definition = event.labels?.object_keys?.[key];
        const name = event.labels?.objects?.[key];
        const existing = new Set(prior?.[side].battlefield.map(p => p.id));
        const entered = board[side].battlefield.filter(p =>
          p.id === k.object.entity || (prior && !existing.has(p.id)
            && (definition ? p.definition_key === definition : name && p.name === name)));
        if (entered.length === 1) cards.set(entered[0].id, 'Cast');
        break;
      }
      case 'activated': cards.set(k.source.entity, 'Activated'); break;
      case 'ability_resolved':
        sources.push(k.source.entity);
        break;
      case 'counters': {
        const counter = tellCounter(k.counter);
        cards.set(k.object.entity, counter.includes(' ') ? 'Counter' : counter);
        break;
      }
      case 'pt_changed': for (const o of k.objects) cards.set(o.entity, tellPtDelta(k.power, k.toughness)); break;
      case 'token_created': for (const o of k.objects) cards.set(o.entity, 'Created'); break;
      case 'attack_group': for (const o of k.attackers) cards.set(o.entity, 'Attacks'); break;
      case 'blocked': for (const o of k.blockers) cards.set(o.entity, 'Blocks'); break;
      case 'damage':
        if (k.source?.kind === 'object') cards.set(k.source.id.entity, 'Hit');
        break;
      case 'died': for (const o of k.objects) cards.set(o.entity, 'Died'); break;
      case 'destroyed': for (const o of k.objects) cards.set(o.entity, 'Destroyed'); break;
    }
  }
  // A counter, pump or token identifies the affected object more precisely.
  if (!cards.size) for (const id of sources) cards.set(id, 'Resolved');
  return { cards, spells };
}
