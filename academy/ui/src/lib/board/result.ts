/**
 * What the result card says when a game ends: who won, how, and the life
 * totals, read from the final frame. It reads only facts the frame carries;
 * when the frame does not say why the game ended (a concession, an empty
 * library), it names the turn and life totals and nothing more. The game's
 * numbers come from its re-execution (`$lib/numbers`).
 */
import type { ExperienceFrame, PitfightResult } from '$lib/types';

export interface GameResult {
  /** "You win", "Heuristic · scripted wins", "Draw". */
  headline: string;
  /** How it ended: "Heuristic · scripted went to −2 life on turn 9". */
  how: string;
  /** The final life totals: "You 14 · Heuristic · scripted −2". */
  life: string;
}

const signed = (life: number): string => (life < 0 ? `−${-life}` : String(life));

export function gameResult(
  frame: ExperienceFrame,
  names: { you: string; opponent: string },
  winner: number | null,
): GameResult {
  const { agent, opponent, turn } = frame.projection;
  const nameOf = (index: number): string => (index === agent.player_index ? names.you : names.opponent);
  const headline = winner === null ? 'Draw' : winner === agent.player_index ? (names.you === 'You' ? 'You win' : `${names.you} wins`) : `${names.opponent} wins`;
  const loser = winner === null ? null : winner === agent.player_index ? opponent : agent;
  const on = `on turn ${turn.turn_number}`;
  const how = loser === null ? `Neither player won, ${on}`
    // At an empty library, 0 life may not be what ended it: a player can be
    // exempt from losing to it (CR 704.5a) and then draw from nothing.
    : loser.life <= 0 && loser.library_count !== 0 ? `${nameOf(loser.player_index)} went to ${signed(loser.life)} life ${on}`
      : `${nameOf(loser.player_index)} lost ${on}`;
  const life = `${names.you} ${signed(agent.life)} · ${names.opponent} ${signed(opponent.life)}`;
  return { headline, how, life };
}

const LOSS_REASONS: Record<string, string> = {
  life_total: 'went to 0 life',
  poison: 'got 10 poison counters',
  deck_empty: 'drew from an empty library',
  instructed_loss: 'lost to a card’s instruction',
};

/** What a Pitfight result card adds: the engine's `FightResult`, read from the person's seat. */
export interface FightFacts {
  /** "Heuristic got 10 poison counters", or how a draw ended; null when no loss is recorded. */
  how: string | null;
  /** "Poison: You 3 · Heuristic 10". */
  poison: string;
  /** "Treasures left: You 2 · Heuristic 0". */
  treasures: string;
  /** Each face-up Upgrade: "You: Immediate Action (Great Sable Stag)". */
  upgrades: string[];
  /** "Heuristic kept 1 Upgrade face down", counted from the board, never named. */
  hidden: string | null;
}

const UPGRADES: Record<string, string> = {
  bragos_favor: 'Brago’s Favor',
  immediate_action: 'Immediate Action',
  muzzios_preparations: 'Muzzio’s Preparations',
  unexpected_potential: 'Unexpected Potential',
};
const upgradeName = (kind: string, chosen: string): string => `${UPGRADES[kind] ?? kind} (${chosen})`;

export function fightFacts(
  result: PitfightResult,
  heroSeat: number,
  names: { you: string; opponent: string },
  /** Each seat's Upgrades on the final board (`zone_counts.COMMAND`), face down ones included. */
  commandCounts: [number, number],
): FightFacts {
  const villain = 1 - heroSeat;
  const nameOf = (seat: number): string => (seat === heroSeat ? names.you : names.opponent);
  const pair = (values: readonly number[]): string => `${names.you} ${values[heroSeat]} · ${names.opponent} ${values[villain]}`;
  const losers = [heroSeat, villain].filter(seat => result.loss_reasons[seat]);
  const how = 'draw' in result.outcome
    ? (result.outcome.draw.mandatory_loop ? 'A draw: a mandatory loop neither player could stop' : losers.length === 2 ? 'A draw: both players lost at once' : 'A draw')
    : losers.length ? losers.map(seat => `${nameOf(seat)} ${LOSS_REASONS[result.loss_reasons[seat] ?? ''] ?? `lost (${result.loss_reasons[seat]})`}`).join('; ') : null;
  const upgrades = [heroSeat, villain].flatMap(seat => result.revealed_upgrades[seat].map(up => `${nameOf(seat)}: ${upgradeName(up.kind, up.chosen_name)}`));
  const hiddenCount = Math.max(0, commandCounts[villain] - result.revealed_upgrades[villain].length);
  const hidden = hiddenCount ? `${names.opponent} kept ${hiddenCount} Upgrade${hiddenCount === 1 ? '' : 's'} face down` : null;
  return { how, poison: `Poison: ${pair(result.final_poison)}`, treasures: `Treasures left: ${pair(result.surviving_treasures)}`, upgrades, hidden };
}
