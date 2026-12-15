import type { ExperienceFrame, InteractionOffer, SideboardCard } from '../src/lib/types';
import { navigation } from './navigation';

export const KAHEERA = 'Kaheera, the Orphanguard';
const KAHEERA_KEY = 900;
const TEXT = 'Companion — Each creature card in your starting deck is a Cat, Elemental, Nightmare, Dinosaur, or Beast card.';

function offer(id: number, fields: Partial<InteractionOffer>): InteractionOffer {
  return {
    id, actor: 0, verb: 'activate', source: null, label: '', help: null, confirm_label: 'Confirm',
    action_type: 'PRIORITY_ACTIVATE_ABILITY', focus: [], subjects: [], ...fields,
  } as InteractionOffer;
}

export const PASS = offer(1, { verb: 'pass_priority', action_type: 'PRIORITY_PASS_PRIORITY', label: 'Pass priority' });
export const takeCompanion = (id: number, candidate: number): InteractionOffer =>
  offer(id, { label: `Put ${KAHEERA} into your hand for {3}`, focus: [candidate] });

/**
 * A priority frame in which the agent declared Kaheera
 * as its companion: two copies (9042, 9043) and a Plains (9044) in its sideboard.
 * `opponentDeclared` gives the opponent a declared Kaheera revealed outside the game (9052).
 */
export function companionFrame(
  { available = true, offers = [PASS], opponentDeclared = false }:
  { available?: boolean; offers?: InteractionOffer[]; opponentDeclared?: boolean } = {},
): ExperienceFrame {
  const frame = structuredClone(navigation.LEARN.frame);
  const { agent, opponent } = frame.projection;
  const card = (candidate_id: number, owner_id: number, name = KAHEERA, registry_key = KAHEERA_KEY): SideboardCard =>
    ({ candidate_id, owner_id, registry_key, name, text_box: name === KAHEERA ? TEXT : undefined });
  frame.action_space = 'PRIORITY';
  frame.projection.decision_context = undefined;
  frame.projection.stack_objects = [];
  agent.stack = [];
  opponent.stack = [];
  frame.offers = offers;
  frame.projection.definition_names = { ...frame.projection.definition_names, [KAHEERA_KEY]: KAHEERA };
  agent.companion = { definition_id: KAHEERA_KEY, available };
  agent.sideboard = [
    ...(available ? [card(9042, agent.id)] : []), card(9043, agent.id), card(9044, agent.id, 'Plains', 901),
    ...(opponentDeclared ? [card(9052, opponent.id)] : []),
  ];
  if (opponentDeclared) opponent.companion = { definition_id: KAHEERA_KEY, available: true };
  return frame;
}
