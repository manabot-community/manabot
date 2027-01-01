export type Seat = 0 | 1;
export type PrintingMap = Record<string, string>;
export type BasicLand = "Plains" | "Island" | "Swamp" | "Mountain" | "Forest";
export type UpgradeKind = "bragos_favor" | "immediate_action" | "muzzios_preparations" | "unexpected_potential";
export interface CardInstance { instanceId: string; scryfallId: string }
export type BasicInstance =
  | (CardInstance & { land?: never })
  | { instanceId: string; land: BasicLand; scryfallId?: never };
export type UpgradeInstance = (
  | (CardInstance & { kind?: never })
  | { instanceId: string; kind: UpgradeKind; scryfallId?: never }
) & { targetScryfallId: string; targetFaceIndex?: 0 | 1; revealed: boolean };

export interface SeatBuild {
  hand: CardInstance[];
  basics: BasicInstance[];
  sideboard: CardInstance[];
  treasures: number;
  poison: number;
  upgrades: UpgradeInstance[];
}
export type BuildVisibility = "closed" | "open";
export interface BuildListEntry { oracleId: string; name: string; count: number }
export interface BuildList { main: BuildListEntry[]; sideboard: BuildListEntry[] }
export interface OpenBuildLists { agent: BuildList; opponent: BuildList }

export interface PitfightConfig {
  seed: bigint | number | string;
  stage: number;
  builds: [SeatBuild, SeatBuild];
  cardPool?: string[];
  buildVisibility?: BuildVisibility;
  printingMap?: PrintingMap;
}
export type WasmSource = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;
export interface PitfightCatalogInfo { poolSize: number; printingCount: number }
export interface PitfightPoolEntry { oracleId: string; name: string; faces: string[] }
export type PitfightCardInfo = { oracleId: string; scryfallId: string } & (
  | ({ kind: "pool" } & PitfightPoolEntry)
  | { kind: "basic"; land: BasicLand }
  | { kind: "upgrade"; upgradeKind: UpgradeKind }
);

export interface ObjectCandidate {
  decisionFingerprint: string;
  offerId: number;
  role: number;
  candidateId: number;
}
export interface BoundCommand {
  commandId: string;
  expectedRevision: number;
  offerId: number;
  objectPreconditions: ObjectCandidate[];
}
export interface Decision {
  schemaVersion: number;
  actor: Seat;
  revision: number;
  fingerprint: string;
  offers: (Record<string, unknown> & { id: number; label: string; verb: string })[];
  objectCandidates: ObjectCandidate[];
}

// Board rows retain the engine's field names and additional card-specific fields.
type Player = Record<string, unknown> & { life: number; zone_counts: number[] };
type Card = Record<string, unknown> & { id: number; name: string; zone: number };
type Permanent = Record<string, unknown> & { id: number };
export interface Board extends Record<string, unknown> {
  agent: Player;
  opponent: Player;
  agent_cards: Card[];
  opponent_cards: Card[];
  agent_permanents: Permanent[];
  opponent_permanents: Permanent[];
  stack_objects: (Record<string, unknown> & { card: Card | null })[];
  agent_sideboard: (Record<string, unknown> & { candidate_id: number })[];
}
export interface VisibleInstance {
  instanceId: string;
  scryfallId: string | null;
  seat: Seat;
  section: "hand" | "sideboard" | "basic" | "upgrade";
  index: number;
}
export interface PitfightViewerState {
  board: Board;
  buildLists?: OpenBuildLists;
  currentChooser: Seat | null;
  revision: number;
  decision: Decision | null;
  visibleInstances: Partial<Record<string, VisibleInstance>>;
}
export interface PitfightTransition {
  receipt: {
    schemaVersion: number;
    commandId: string;
    beforeRevision: number;
    afterRevision: number;
    publicCommitment: unknown;
    events: string[];
    nextDecision: string | null;
  };
  viewerState: PitfightViewerState;
}
type RevealedUpgrade = VisibleInstance & { kind: UpgradeKind; chosenName: string };
export interface PitfightResult {
  outcome: { kind: "winner"; seat: Seat } | { kind: "draw"; mandatoryLoop: boolean };
  lossReasons: [string | null, string | null];
  survivingTreasures: [number, number];
  finalPoison: [number, number];
  revealedUpgrades: [RevealedUpgrade[], RevealedUpgrade[]];
}

export type PitfightErrorCode =
  | "not_initialized" | "init_failed" | "disposed" | "invalid_pool" | "invalid_seed" | "invalid_build"
  | "unmapped_scryfall_id" | "duplicate_instance_id" | "invalid_seat" | "wrong_seat"
  | "game_over" | "stale_revision" | "unknown_offer" | "malformed_command"
  | "illegal_command" | "invalid_replay";
