import type { Observation, ObjectRenderId, PresentationEvent, PresentationLabels } from '$lib/types';
import { eventObjectName, tellRule } from './tell';
import { playerIndex } from './recent';
import type { Pile, SideView } from './view';

export interface Combatant {
  id: number;
  name: string;
  pt: string;
  death?: string;
  damage: number;
}

export interface Lane {
  attacker: Combatant;
  blockers: Combatant[];
  defender: string;
  defenderDeath?: string;
  hit: number;
}

export interface Exchange {
  lanes: Lane[];
  ids: Set<number>;
  attacking: boolean;
  result: boolean;
  lost: boolean;
}

export function combatHit(event: PresentationEvent): boolean {
  return event.kind.kind === 'damage' && event.kind.source?.kind === 'object'
    && event.cause === undefined && event.sound !== 'damage.fire';
}

/**
 * A draft or a priority stop already has the assignments. For a recorded
 * declaration or result, read the event prefix up to that stop. The kept
 * board may be shared with a later stop, or have lost both creatures.
 */
export function exchangeAt(
  board: Observation,
  events: readonly PresentationEvent[],
  active: ReadonlySet<number>,
  labelsAt: (index: number) => PresentationLabels,
  prior?: Observation | null,
): Exchange | null {
  const field = [...board.agent.battlefield, ...board.opponent.battlefield];
  const permanents = new Map(field.map(p => [p.id, p]));
  const attackers = new Set<number>();
  const blocks = new Map<number, number>();
  const defenders = new Map<number, number>();
  const names = new Map<number, string>();
  const deaths = new Map<number, string>();
  const damage = new Map<number, number>();
  const hits = new Map<number, number>();
  let attacking = board.turn?.active_player_id === board.agent.id;
  let result = false;
  let lost = false;
  let declaration = false;

  if (active.size) {
    const end = events.findLastIndex(event => active.has(event.seq));
    let start = end;
    while (start >= 0) {
      const kind = events[start].kind.kind;
      if (kind === 'turn_started' || kind === 'attack_group') break;
      start--;
    }
    // A split attack can name a different defender for each group.
    while (start > 0 && events[start].kind.kind === 'attack_group' && events[start - 1].kind.kind === 'attack_group') start--;
    const causes = new Set<number>();
    let damageStep = false;
    for (let i = Math.max(0, start); i <= end; i++) {
      const event = events[i];
      const k = event.kind;
      const here = active.has(event.seq);
      const remember = (o: ObjectRenderId) => {
        const name = eventObjectName(event, o, labelsAt(i));
        if (name) names.set(o.entity, name);
      };
      if (k.kind === 'attack_group') {
        declaration ||= here;
        if (k.defender.kind === 'player') attacking = playerIndex(board, k.defender.id) !== board.agent.player_index;
        else if (k.defender.kind === 'object') remember(k.defender.id);
        for (const a of k.attackers) {
          remember(a);
          attackers.add(a.entity);
          if (k.defender.kind === 'object') defenders.set(a.entity, k.defender.id.entity);
        }
      } else if (k.kind === 'blocked') {
        declaration ||= here;
        remember(k.attacker);
        attackers.add(k.attacker.entity);
        for (const b of k.blockers) {
          remember(b);
          blocks.set(b.entity, k.attacker.entity);
        }
      } else if (k.kind === 'damage' && k.source?.kind === 'object' && combatHit(event)) {
        const source = k.source.id.entity;
        if (event.sound === 'combat.damage' && !blocks.has(source) && k.target.kind === 'player') {
          attackers.add(source);
          attacking = playerIndex(board, k.target.id) !== board.agent.player_index;
        }
        if (!attackers.has(source) && !blocks.has(source)) continue;
        causes.add(event.seq);
        damageStep = true;
        if (!here) continue;
        result = true;
        remember(k.source.id);
        if (k.target.kind === 'object') {
          const target = k.target.id.entity;
          damage.set(target, (damage.get(target) ?? 0) + k.amount);
          if (defenders.get(source) === target) hits.set(source, (hits.get(source) ?? 0) + k.amount);
        } else if (k.target.kind === 'player') {
          hits.set(source, (hits.get(source) ?? 0) + k.amount);
          lost ||= k.amount > 0 && playerIndex(board, k.target.id) === board.agent.player_index;
        }
      } else if (k.kind === 'died' && here && (event.cause === undefined ? damageStep : causes.has(event.cause))) {
        for (const o of k.objects) {
          if (!attackers.has(o.entity) && !blocks.has(o.entity) && ![...defenders.values()].includes(o.entity)) continue;
          result = true;
          remember(o);
          deaths.set(o.entity, event.rule ? tellRule(event.rule) : 'died');
          lost ||= attackers.has(o.entity) === attacking;
        }
      } else if (k.kind === 'life' && here) {
        lost ||= k.amount < 0 && playerIndex(board, k.player) === board.agent.player_index;
      } else if (['cast', 'activated', 'land_played', 'resolved', 'ability_resolved'].includes(k.kind)) {
        damageStep = false;
      }
    }
  }

  if (!result && !declaration) {
    attackers.clear();
    blocks.clear();
    for (const p of field) {
      if (p.attacking) {
        attackers.add(p.id);
        attacking = p.controller_id === board.agent.id;
      }
      if (p.blocking !== undefined) blocks.set(p.id, p.blocking);
    }
  }
  if (!attackers.size) return null;
  if (prior) for (const p of [...prior.agent.battlefield, ...prior.opponent.battlefield]) {
    if (!permanents.has(p.id)) permanents.set(p.id, p);
  }
  const ids = new Set<number>();
  function participant(id: number): Combatant {
    ids.add(id);
    const p = permanents.get(id);
    return {
      id, name: p?.name ?? names.get(id) ?? 'Creature',
      pt: p?.power != null && p.toughness != null ? `${p.power}/${p.toughness}` : '',
      death: deaths.get(id), damage: damage.get(id) ?? 0,
    };
  }
  const lanes = new Map<number, Lane>();
  for (const id of attackers) {
    const target = defenders.get(id) ?? permanents.get(id)?.attacked_permanent;
    lanes.set(id, {
      attacker: participant(id), blockers: [], hit: hits.get(id) ?? 0,
      defender: target == null ? '' : permanents.get(target)?.name ?? names.get(target) ?? 'Planeswalker',
      defenderDeath: target == null ? undefined : deaths.get(target),
    });
  }
  for (const [id, target] of blocks) lanes.get(target)?.blockers.push(participant(id));
  return { lanes: [...lanes.values()], ids, attacking, result, lost: result && lost };
}

/** Keep attachments available for inspection and targeting when their host leaves the row. */
export function outsideLanes(side: SideView, exchange: Exchange | null): SideView {
  if (!exchange) return side;
  const { ids } = exchange;
  function remaining(piles: Pile[]): Pile[] {
    return piles.flatMap(pile => {
      const items = pile.items.flatMap(item => ids.has(item.permanent.id) ? item.attached : [item]);
      return items.length ? [{ ...pile, items }] : [];
    });
  }
  return { ...side, creatures: remaining(side.creatures), support: remaining(side.support) };
}
