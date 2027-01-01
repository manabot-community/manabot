/**
 * Client-local game history and player-facing labels for hosted play.
 *
 * Hosted play disables global `/api/traces` listing so players never see each
 * other's games. Keeping a short list of this browser's own game IDs in
 * localStorage provides Resume and Post-Game Review with zero sign-in.
 */

export const HOSTED_GAMES_KEY = 'academy.hosted.games';
const MAX_HOSTED_GAMES = 12;

export interface HostedGameEntry {
  id: string;
  startedAt: string;
  heroDeck: string;
  turnOrder: 'play' | 'draw';
  status: 'active' | 'completed';
  result?: 'won' | 'lost' | 'draw';
}

export function hostedRecordSummary(games: readonly HostedGameEntry[]) {
  const record = { wins: 0, losses: 0, draws: 0, completed: 0 };
  for (const game of games) {
    if (game.status !== 'completed') continue;
    record.completed++;
    if (game.result === 'won') record.wins++;
    if (game.result === 'lost') record.losses++;
    if (game.result === 'draw') record.draws++;
  }
  return record;
}

/** Accept the same x4 and 4x quantities as deck import. */
export function parseDeckCardLine(line: string) {
  const match = /^(?:x\s*)?(\d+)(?:\s*x)?\s+(.+)$/i.exec(line.trim());
  if (!match) return null;
  const count = Number(match[1]);
  return Number.isSafeInteger(count) ? { count, name: match[2] } : null;
}

/** Display counts for saved lists. Admission still belongs to deck inspection. */
export function summarizeDeckSource(source: string) {
  const counts = { main: 0, sideboard: 0 };
  let section: keyof typeof counts = 'main';
  for (const line of source.split(/\r?\n/)) {
    const card = parseDeckCardLine(line);
    if (card) {
      counts[section] += card.count;
      continue;
    }
    const heading = line.trim().replace(/:$/, '').toLowerCase();
    if (['sideboard', 'side board', 'companion'].includes(heading)) {
      section = 'sideboard';
    } else if (['deck', 'main', 'mainboard', 'main deck', 'maindeck'].includes(heading)) {
      section = 'main';
    }
  }
  return counts;
}

const MONO_COLORS: Record<string, string> = {
  W: 'Mono-White',
  U: 'Mono-Blue',
  B: 'Mono-Black',
  R: 'Mono-Red',
  G: 'Mono-Green',
};

const PAIR_NAMES: Record<string, string> = {
  WU: 'Azorius',
  WB: 'Orzhov',
  WR: 'Boros',
  WG: 'Selesnya',
  UB: 'Dimir',
  UR: 'Izzet',
  UG: 'Simic',
  BR: 'Rakdos',
  BG: 'Golgari',
  RG: 'Gruul',
};

const TRI_NAMES: Record<string, string> = {
  WUB: 'Esper',
  WUR: 'Jeskai',
  WUG: 'Bant',
  WBR: 'Mardu',
  WBG: 'Abzan',
  WRG: 'Naya',
  UBR: 'Grixis',
  UBG: 'Sultai',
  URG: 'Temur',
  BRG: 'Jund',
};

/** Turn a canonical WUBRG code like "UB" or "W" into a readable Magic color name. */
export function friendlyColorCode(code: string): string {
  if (code === 'Colorless') return 'Colorless';
  if (code.length === 1) return MONO_COLORS[code] ?? code;
  if (code.length === 2) return PAIR_NAMES[code] ? `${PAIR_NAMES[code]} (${code})` : code;
  if (code.length === 3) return TRI_NAMES[code] ? `${TRI_NAMES[code]} (${code})` : code;
  if (code.length === 4) return `4-Color (${code})`;
  return `5-Color (${code})`;
}

/**
 * Turn a trophy pool label like "TLA Trophy · UB · 5f32d9e2" or
 * "TDM Trophy · UR · a1b2c3d4" into a readable Magic deck label.
 */
export function friendlyDeckName(raw: string | null | undefined): string {
  if (!raw) return 'Limited deck';
  const match = /^([A-Z0-9]{2,5}) Trophy · ([WUBRG]+|Colorless) · [a-zA-Z0-9_-]+$/.exec(raw.trim());
  if (!match) return raw;
  const [, setCode, colorCode] = match;
  const colorLabel = friendlyColorCode(colorCode);
  return setCode === 'TLA' ? colorLabel : `${colorLabel} · ${setCode}`;
}

/**
 * Extract a concise strength highlight from a hosted checkpoint summary, e.g.
 * "79.5% vs heuristic", falling back to a plain label when none is present.
 */
export function friendlyBotHighlight(summary: string | null | undefined): string {
  if (!summary) return 'Self-play neural network · Avatar Limited';
  const match = /(\d+(?:\.\d+)?)%\s*(?:±\s*\d+(?:\.\d+)?%\s*)?vs\s+native-v4/i.exec(summary);
  if (match) {
    const pct = Number(match[1]).toFixed(1);
    return `Self-play RL agent · ${pct}% win rate vs heuristic`;
  }
  return 'Self-play neural network · Avatar Limited';
}

function validEntry(value: unknown): value is HostedGameEntry {
  if (!value || typeof value !== 'object') return false;
  const item = value as Partial<HostedGameEntry>;
  return (
    typeof item.id === 'string'
    && item.id.length > 0
    && typeof item.startedAt === 'string'
    && typeof item.heroDeck === 'string'
    && (item.turnOrder === 'play' || item.turnOrder === 'draw')
    && (item.status === 'active' || item.status === 'completed')
  );
}

export function loadHostedGames(): HostedGameEntry[] {
  if (typeof localStorage === 'undefined') return [];
  try {
    const raw = JSON.parse(localStorage.getItem(HOSTED_GAMES_KEY) ?? '[]');
    if (!Array.isArray(raw)) return [];
    return raw.filter(validEntry).slice(0, MAX_HOSTED_GAMES);
  } catch {
    return [];
  }
}

function saveHostedGames(entries: HostedGameEntry[]): void {
  if (typeof localStorage === 'undefined') return;
  try {
    localStorage.setItem(HOSTED_GAMES_KEY, JSON.stringify(entries.slice(0, MAX_HOSTED_GAMES)));
  } catch {
    /* Storage full or blocked; live play still works without recent history. */
  }
}

export function recordHostedGame(entry: Omit<HostedGameEntry, 'startedAt'> & { startedAt?: string }): HostedGameEntry[] {
  const existing = loadHostedGames();
  const previous = existing.find(item => item.id === entry.id);
  const next: HostedGameEntry = {
    id: entry.id,
    startedAt: previous?.startedAt ?? entry.startedAt ?? new Date().toISOString(),
    heroDeck: entry.heroDeck || previous?.heroDeck || 'Limited deck',
    turnOrder: entry.turnOrder,
    status: entry.status,
    ...(entry.result ? { result: entry.result } : previous?.result ? { result: previous.result } : {}),
  };
  const merged = [next, ...existing.filter(item => item.id !== entry.id)].slice(0, MAX_HOSTED_GAMES);
  saveHostedGames(merged);
  return merged;
}

export function removeHostedGame(id: string): HostedGameEntry[] {
  const filtered = loadHostedGames().filter(item => item.id !== id);
  saveHostedGames(filtered);
  return filtered;
}
