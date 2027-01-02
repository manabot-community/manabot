/** Power/toughness provenance and rules text shared by Academy’s inspection surfaces. */
import { cardRef, type CardRef } from '$lib/card-art';
import type { CardFace } from '$lib/card-faces.svelte';
import type { CardState, ContinuousEffect, ObjectRenderId, PermanentState, SideboardCard } from '$lib/types';
import { tellCounter, type LabelRefs } from './tell';
import type { HistoryLine, HistoryTurn } from './history';
import type { DecisionCard } from '$lib/decision-group';
import { stackKind, type StackItem } from './view';

export interface PtPart {
  label: string;
  power: number;
  toughness: number;
  /** True for the starting value; false for a change to it. */
  base: boolean;
}

export interface PtProvenance {
  power: number;
  toughness: number;
  parts: PtPart[];
}

const DURATIONS: Record<string, string> = {
  EndOfTurn: 'until end of turn',
  EndOfCombat: 'until end of combat',
  UntilNextEndStep: 'until the next end step',
  UntilEndOfYourNextTurn: 'until the end of your next turn',
  UntilSourceCastFromExile: 'until its source card is cast from exile',
  ControllersNextUntapStep: "through its controller's next untap step",
  WhileYouControlAffected: "until the effect's controller loses control of it",
  WhileSourceTapped: 'while its source remains tapped',
  WhileAffectedTapped: 'while it remains tapped',
  UntilYourNextTurn: 'until your next turn',
  YourNextUntapStep: 'through its exerter\'s next untap step',
  WhileYouControlSource: 'while its source is controlled',
  WhileSourceOnBattlefield: 'while its source remains on the battlefield',
  WhileSuspected: 'for as long as it\'s suspected',
};

export function effectLabel(effect: ContinuousEffect): string {
  const counter = /^WhileAffectedHasCounter\((\w+)\)$/.exec(effect.duration);
  let duration = DURATIONS[effect.duration];
  if (counter) {
    const kind = tellCounter(counter[1].replace(/([a-z])([A-Z])/g, '$1_$2').toLowerCase());
    duration = `while it has ${/^[aeiou]/.test(kind) ? 'an' : 'a'} ${kind} counter`;
  }
  const designation = /^WhileAffectedHasDesignation\((\w+)\)$/.exec(effect.duration);
  if (designation) {
    duration = `while it is ${designation[1].replace(/([a-z])([A-Z])/g, '$1 $2').toLowerCase()}`;
  }
  return [effect.source ?? 'An effect', duration].filter(Boolean).join(', ');
}

/** The permanent's P/T as a sum of named parts, or null when it has none. */
export function ptProvenance(permanent: PermanentState, face: CardFace | null): PtProvenance | null {
  // The projection reports 0/0 for a noncreature; only a creature has power and toughness.
  const creature = permanent.types?.is_creature ?? true;
  if (!creature || permanent.power === null || permanent.toughness === null) return null;
  const effects = [...(permanent.effects ?? [])].sort((a, b) => a.timestamp - b.timestamp);
  const parts: PtPart[] = [];
  const set = effects.filter(effect => effect.modification === 'SetBasePt').at(-1);
  const prototype = permanent.prototype_cost != null;
  const printed = prototype ? face?.prototype : face;
  if (set) parts.push({ label: `Set by ${effectLabel(set)}`, power: set.power ?? 0, toughness: set.toughness ?? 0, base: true });
  else if (printed?.power != null && printed.toughness != null) {
    const origin = prototype ? 'Prototype' : 'Printed';
    const label = permanent.copy_of ? `${origin} (copy of ${permanent.copy_of.name})` : origin;
    parts.push({ label, power: printed.power, toughness: printed.toughness, base: true });
  }
  const counters = permanent.plus1_counters;
  if (counters) parts.push({ label: counterTerm('+1/+1', counters), power: counters, toughness: counters, base: false });
  for (const effect of effects) {
    if (effect.modification !== 'ModifyPt') continue;
    parts.push({ label: effectLabel(effect), power: effect.power ?? 0, toughness: effect.toughness ?? 0, base: false });
  }
  if (parts.some(part => part.base)) {
    const power = permanent.power - parts.reduce((sum, part) => sum + part.power, 0);
    const toughness = permanent.toughness - parts.reduce((sum, part) => sum + part.toughness, 0);
    if (power || toughness) parts.push({ label: 'Other effects', power, toughness, base: false });
  }
  return { power: permanent.power, toughness: permanent.toughness, parts };
}

/** "+2/+0", "−1/−1": a P/T change as printed in rules text. */
export function signed(power: number, toughness: number): string {
  const one = (value: number): string => (value < 0 ? `−${-value}` : `+${value}`);
  return `${one(power)}/${one(toughness)}`;
}

/** A keyword or counter kind as a label: `first_strike` reads "First strike". */
export function labelText(name: string): string {
  const words = name.replace(/_/g, ' ');
  return words.charAt(0).toUpperCase() + words.slice(1);
}

export function counterTerm(kind: string, count: number): string {
  return `${count} ${kind.replace(/_/g, ' ')} counter${count === 1 ? '' : 's'}`;
}

/** "2 stun counters", "1 stash counter": counters by kind, positive counts only. */
export function counterTerms(counters: Record<string, number> | undefined): string[] {
  return Object.entries(counters ?? {}).filter(([, n]) => n > 0).map(([kind, n]) => counterTerm(kind, n));
}

const SOURCE_CARD_TYPES = new Set([
  'artifact', 'battle', 'creature', 'enchantment',
  'instant', 'kindred', 'land', 'planeswalker', 'sorcery',
]);

/** Readable source quality phrase for hexproof-from and protection. */
export function sourceQuality(quality: string, playerName?: (id: number) => string): string {
  const seat = /^(opponents of )?player (\d+)$/.exec(quality);
  if (seat && playerName) return `${seat[1] ?? ''}${playerName(Number(seat[2]))}`;
  return SOURCE_CARD_TYPES.has(quality) ? `${quality} sources` : quality;
}

export function cardTurnTerms(card: Pick<CardState,
  'drawn_this_turn' | 'discarded_this_turn' | 'from_battlefield_this_turn' | 'put_into_graveyard_this_turn'
> | null | undefined): string[] {
  const terms: string[] = [];
  if (card?.drawn_this_turn) terms.push('Drawn this turn');
  if (card?.discarded_this_turn) terms.push('Discarded this turn');
  else if (card?.from_battlefield_this_turn) terms.push('Put into the graveyard from the battlefield this turn');
  else if (card?.put_into_graveyard_this_turn) terms.push('Put into the graveyard this turn');
  return terms;
}

/** Play permissions from the inspected card's viewer projection. */
export function permissionTerms(card: Pick<CardState, 'cast_permission' | 'cast_permissions'> | null, permanentName: (id: number) => string, playerName: (id: number) => string): string[] {
  const grants = card?.cast_permissions ?? (card?.cast_permission ? [card.cast_permission] : []);
  return grants.flatMap(grant => {
    const player = playerName(grant.player_id);
    const verb = grant.play_lands ? 'play' : 'cast';
    const terms: string[] = [];
    if (grant.source_permanent_id != null) {
      const source = permanentName(grant.source_permanent_id);
      terms.push(grant.follows_source_controller
        ? `The controller of ${source} may ${verb} this (currently ${player}).`
        : `${player} may ${verb} this while they control ${source}.`);
    }
    // Both exile the spell afterward and word their own window.
    const keyword = (grant.flashback && 'flashback') || (grant.harmonize && 'harmonize');
    if (keyword) {
      const duration = grant.this_turn ? ' this turn' : '';
      const tap = grant.harmonize ? ', tapping up to one creature to reduce the cost' : '';
      terms.push(`${player} may cast this with ${keyword}${duration}${tap}. Exile it when it leaves the stack.`);
    }
    const rest: string[] = [];
    if (grant.cost != null) rest.push(`for ${grant.cost}`);
    if (grant.cost_increase != null) rest.push(`which costs ${grant.cost_increase} more to cast`);
    if (grant.lands_enter_tapped) rest.push('a land played this way enters tapped');
    if (grant.warped) rest.push('warped');
    if (grant.on_adventure) rest.push('as the permanent spell only');
    if (grant.adventure_only) rest.push('as an Adventure');
    if (grant.this_turn && !keyword) rest.push('this turn only');
    if (grant.through_next_turn) rest.push('until the end of their next turn');
    if (grant.until_your_next_end_step) rest.push('until their next end step');
    if (grant.until_next_turn_of != null) rest.push(`until ${playerName(grant.until_next_turn_of)}'s next turn begins`);
    if (grant.group_plays) rest.push(`up to ${grant.group_plays} of its group`);
    else if (grant.one_of) rest.push('only one of its group');
    if (grant.own_turn_only) rest.push('during their own turn only');
    if (grant.after_turn != null) rest.push(`only after turn ${grant.after_turn}`);
    if (grant.flash) rest.push('as though it had flash');
    if (grant.any_mana) rest.push('spending mana of any type');
    if (grant.any_color) rest.push('spending mana as though it were mana of any color');
    if (grant.waterbend) rest.push('paying generic mana by waterbending');
    if (grant.pay_life) rest.push('paying life equal to its mana value instead of its mana cost');
    if (grant.put_lore_counter_on_source) rest.push('a lore counter was put on its source this turn');
    if (grant.foretold) rest.push('foretold, face down');
    if (grant.plotted) rest.push('plotted, during their main phase with an empty stack');
    if (grant.face_down) rest.push('face down, seen only while it may be played');
    if (grant.prepared) rest.push('as a prepared copy kept while linked to its source');
    if (grant.condition) rest.push(`only if ${grant.condition}`);
    if (rest.length || !terms.length) {
      terms.push(`${player} may ${verb} this${rest.length ? ' ' + rest.join(', ') : ''}.`);
    }
    return terms;
  });
}

/** What an inspection shows: a name, its rules text, and the object it reads, if one. */
export interface InspectSubject {
  name: string;
  text: string | null;
  permanent?: PermanentState;
  card?: CardState;
  /** Catalog lookups supplied by a history label or an offered card. */
  faceRef?: CardRef;
  artRef?: CardRef | null;
  /** `name` titles a stack ability with no visible source rather than naming a card. */
  ability?: boolean;
}

function objectInspection(object: PermanentState | CardState): InspectSubject {
  const text = object.text_box ?? null;
  return 'tapped' in object
    ? { name: object.name ?? 'Permanent', text, permanent: object }
    : { name: object.name, text, card: object };
}

/**
 * What a name in a line inspects: the objects it stands for, where they are
 * at the shown stop. Live text requires every subject to be present under
 * that name and agree. A recorded catalog reference supplies the printed
 * face and art when a subject is missing. The board indexes incarnation zero.
 */
export function subjectInspection(
  name: string,
  subjects: readonly ObjectRenderId[],
  permanents: ReadonlyMap<number, PermanentState>,
  cards: ReadonlyMap<number, CardState>,
  { ref, faceRef }: LabelRefs = {},
): InspectSubject {
  const visible = subjects.map(subject => {
    if (subject.incarnation !== 0) return null;
    return permanents.get(subject.entity) ?? cards.get(subject.entity) ?? null;
  });
  const found = visible.map(object => object?.name === name ? object : null);
  const [first] = found;
  if (first && found.length === 1) return objectInspection(first);
  const text = first?.text_box;
  const key = first?.definition_key;
  const result: InspectSubject = { name, text: found.every(object => object?.text_box === text) ? text ?? null : null };
  if (key && found.every(object => object?.definition_key === key && !object.face_down)) {
    result.faceRef = { of: 'key', target: key };
    result.artRef = found.every(object => cardRef(name, object)?.of === 'key') ? result.faceRef : cardRef(name);
  } else if ((ref || faceRef) && (!found.length || found.some(object => !object)) && !visible.some(object => object?.face_down)) {
    result.faceRef = faceRef ?? ref;
    result.artRef = ref ?? cardRef(name);
  }
  return result;
}

/**
 * What a person chose to inspect, kept rather than what it showed: the
 * preview is read again from what is shown now, so a pinned subject never
 * shows a departed object's text, another stop's values, another viewer's
 * private cards or a history line the shown history no longer has. `scope`
 * names where it was chosen: the game and drawn viewer for the board and a
 * decision, the history track and line of play for a history line. Outside
 * that scope it shows nothing, and it shows again when the scope returns.
 */
export type InspectSelection = InspectChoice & { scope: string };

export type InspectChoice =
  /** A stack row, by entry id: its spell or live source, then its own instructions. */
  | { kind: 'stack'; entry: number }
  /** A drawn object by id. */
  | { kind: 'permanent' | 'card'; id: number }
  /** A card name in a shown history line, by line id and segment index: the line names its objects. */
  | { kind: 'line'; line: string; segment: number }
  /**
   * A card outside the game that the shown board presents (a tray candidate
   * such as a Lesson, a declared companion beside its plate) or an arranged
   * library card, by its candidate or group item id, while it is shown.
   */
  | { kind: 'offered'; id: number };

/** A card outside the game the shown board presents, or a grouped panel's card the board does not draw. */
export interface OfferedCard {
  ref?: CardRef;
  /** The sideboard candidate id, or the group item id the panel binds. */
  id: number;
  name: string;
  text: string | null;
}

/** What an inspection reads: the shown stop's stack rows and drawn objects, its history and its decision. */
export interface InspectBoard {
  /** The game and drawn viewer. */
  scope: string;
  stack: readonly StackItem[];
  permanents: ReadonlyMap<number, PermanentState>;
  cards: ReadonlyMap<number, CardState>;
  /** The history track and line of play `history` belongs to. */
  historyScope: string;
  /** The history as the rail shows it now. */
  history: readonly HistoryTurn[];
  /** Outside cards the shown board presents, and the shown grouped panel's cards. */
  offered: readonly OfferedCard[];
}

/**
 * What the shown board presents beyond its drawn objects: outside cards (the
 * tray's sideboard candidates, declared companions) with their rules text,
 * and a grouped decision's items, each by the id it binds. Pass only what is shown.
 */
export function offeredCards(candidates: readonly SideboardCard[], items: readonly DecisionCard[]): OfferedCard[] {
  const outside = new Map(candidates.map(candidate => [candidate.candidate_id, candidate]));
  return [
    ...[...outside.values()].map(candidate => ({
      id: candidate.candidate_id, name: candidate.name, text: candidate.text_box ?? null,
      ref: cardRef(candidate.name, candidate)!,
    })),
    ...items.map(card => ({
      id: card.item.entity, name: card.label, text: null,
      ...(card.definition_key && { ref: { of: 'key' as const, target: card.definition_key } }),
    })),
  ];
}

/** The shown history line with this id, a move or one of its consequences. */
function historyLine(history: readonly HistoryTurn[], id: string): HistoryLine | null {
  for (const turn of history) {
    for (const line of turn.lines) {
      if (line.id === id) return line;
      const child = line.children.find(item => item.id === id);
      if (child) return child;
    }
  }
  return null;
}

/**
 * A stack row's preview: its spell's card (else the spell's recorded name
 * alone), or its ability's source while that exact appearance is visible,
 * else the ability's kind and recorded text.
 */
export function stackInspection(item: StackItem): InspectSubject {
  const object = item.card ?? item.source;
  if (object) return objectInspection(object);
  // A spell whose card an older recording cannot single out keeps its recorded name, never another object's text or ids.
  if (item.announcing || item.entry.kind === 'spell') return { name: item.entry.label, text: null };
  return { name: stackKind(item), text: item.entry.label, ability: true };
}

/**
 * The selection as the shown board has it, or null when it is out of scope or
 * its stack entry or object is not drawn there: a card seen only through a
 * closed optional reveal (Open hands) or before it left must not keep its
 * name in the dock, nor a history name once the shown history lacks its line.
 */
export function inspected(selection: InspectSelection | null, board: InspectBoard): InspectSubject | null {
  if (!selection) return null;
  if (selection.kind === 'line') {
    if (selection.scope !== board.historyScope) return null;
    const segment = historyLine(board.history, selection.line)?.segments[selection.segment];
    return segment?.card ? subjectInspection(segment.card, segment.subjects ?? [], board.permanents, board.cards, segment) : null;
  }
  if (selection.scope !== board.scope) return null;
  switch (selection.kind) {
    case 'stack': {
      const item = board.stack.find(row => row.entry.id === selection.entry);
      return item ? stackInspection(item) : null;
    }
    case 'permanent':
    case 'card': {
      const objects = selection.kind === 'permanent' ? board.permanents : board.cards;
      const object = objects.get(selection.id);
      return object ? objectInspection(object) : null;
    }
    case 'offered': {
      const card = board.offered.find(item => item.id === selection.id);
      if (!card) return null;
      const { ref } = card;
      return { name: card.name, text: card.text, ...(ref && { faceRef: ref, artRef: ref }) };
    }
  }
}
