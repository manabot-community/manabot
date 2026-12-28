import init, { Battle, pool_json, printing_count, resolve_json } from "./wasm/managym_pitfight_wasm.js";
import type {
  BoundCommand, Decision, PitfightCardInfo, PitfightCatalogInfo, PitfightConfig, PitfightErrorCode,
  PitfightPoolEntry, PitfightResult, PitfightTransition, PitfightViewerState,
  PrintingMap, Seat, WasmSource,
} from "./types.js";
export type * from "./types.js";

export class PitfightError extends Error {
  constructor(readonly code: PitfightErrorCode) {
    super(`Pitfight: ${code}`);
    this.name = "PitfightError";
  }
}

let catalog: PitfightCatalogInfo | undefined;
export async function initPitfight(
  source: WasmSource = new URL("./wasm/managym_pitfight_wasm_bg.wasm", import.meta.url),
): Promise<PitfightCatalogInfo> {
  try {
    // wasm-bindgen shares in-flight initialization and clears rejected promises.
    await init({ module_or_path: source });
    return catalog ??= Object.freeze({
      poolSize: JSON.parse(pool_json()).length,
      printingCount: printing_count(),
    });
  } catch {
    throw new PitfightError("init_failed");
  }
}

function requireInit() {
  if (!catalog) throw new PitfightError("not_initialized");
}

// Only the Rust binding's Result errors cross this boundary as strings.
function invoke<T>(call: () => T): T {
  try {
    return call();
  } catch (error) {
    if (typeof error === "string") throw new PitfightError(error as PitfightErrorCode);
    throw error;
  }
}

function encode(input: unknown, code: PitfightErrorCode): string {
  try {
    const value = JSON.stringify(input);
    if (value !== undefined) return value;
  } catch {}
  throw new PitfightError(code);
}

export function listPitfightPool(): PitfightPoolEntry[] {
  requireInit();
  return JSON.parse(pool_json());
}

export function resolvePitfightCard(scryfallId: string, printingMap: PrintingMap = {}): PitfightCardInfo | null {
  requireInit();
  if (typeof scryfallId !== "string") return null;
  return JSON.parse(resolve_json(scryfallId, encode(printingMap, "invalid_build")));
}

function seed64(value: PitfightConfig["seed"]): bigint {
  if (typeof value === "string" && /^[0-9]+$/.test(value)) value = BigInt(value);
  if (typeof value === "number" && Number.isSafeInteger(value)) value = BigInt(value);
  if (typeof value !== "bigint" || value < 0n || value > 0xffffffffffffffffn) {
    throw new PitfightError("invalid_seed");
  }
  return value;
}

function checkSeat(seat: Seat) {
  if (seat !== 0 && seat !== 1) throw new PitfightError("invalid_seat");
}

type NativeView = Omit<PitfightViewerState, "decision"> & {
  decision: null | (Omit<Decision, "schemaVersion" | "objectCandidates"> & {
    schema_version: number;
    object_candidates: {
      decision_fingerprint: string; offer_id: number; role: number; candidate_id: number;
    }[];
  });
};

function project({ decision, ...view }: NativeView): PitfightViewerState {
  if (!decision) return { ...view, decision: null };
  const { schema_version, object_candidates, ...frame } = decision;
  return {
    ...view,
    decision: {
      ...frame,
      schemaVersion: schema_version,
      objectCandidates: object_candidates.map(c => ({
        decisionFingerprint: c.decision_fingerprint, offerId: c.offer_id,
        role: c.role, candidateId: c.candidate_id,
      })),
    },
  };
}

function commandJson(command: BoundCommand): string {
  // Let Battle check the chooser before reporting malformed input.
  if (!Array.isArray(command?.objectPreconditions) || Object.keys(command).length !== 4) return "{}";
  return encode({
    command_id: command.commandId,
    expected_revision: command.expectedRevision,
    offer_id: command.offerId,
    answers: [],
    object_preconditions: command.objectPreconditions.map(c => ({
      decision_fingerprint: c?.decisionFingerprint, offer_id: c?.offerId,
      role: c?.role, candidate_id: c?.candidateId,
    })),
  }, "malformed_command");
}

export class PitfightMatch {
  #battle?: Battle;
  private constructor(battle: Battle) { this.#battle = battle; }

  static create(config: PitfightConfig): PitfightMatch {
    requireInit();
    if (!config) throw new PitfightError("invalid_build");
    const { seed, ...submission } = config;
    const exact = seed64(seed);
    const raw = encode(submission, "invalid_build");
    return new PitfightMatch(invoke(() => Battle.create(exact, raw)));
  }

  static fromReplayJson(replayJson: string, builds: PitfightConfig["builds"], printingMap: PrintingMap = {}): PitfightMatch {
    requireInit();
    if (typeof replayJson !== "string") throw new PitfightError("invalid_replay");
    const raw = encode(builds, "invalid_replay");
    const map = encode(printingMap, "invalid_replay");
    return new PitfightMatch(invoke(() => Battle.restore(replayJson, raw, map)));
  }

  get #live(): Battle {
    if (!this.#battle) throw new PitfightError("disposed");
    return this.#battle;
  }

  isGameOver(): boolean { return this.#live.game_over(); }
  currentChooser(): Seat | null { return (this.#live.chooser() as Seat | undefined) ?? null; }
  revision(): number { return Number(invoke(() => this.#live.revision())); }
  stateDigest(): string { return invoke(() => this.#live.state_digest()); }
  exportReplayJson(): string { return invoke(() => this.#live.replay_json()); }
  result(): PitfightResult | null { return JSON.parse(this.#live.result_json()); }

  viewerState(seat: Seat): PitfightViewerState {
    checkSeat(seat);
    return project(JSON.parse(invoke(() => this.#live.view_json(seat))));
  }

  applyCommand(seat: Seat, command: BoundCommand): PitfightTransition {
    checkSeat(seat);
    const raw = commandJson(command);
    const { receipt, viewerState } = JSON.parse(invoke(() => this.#live.apply_json(seat, raw)));
    return {
      viewerState: project(viewerState),
      receipt: {
        schemaVersion: receipt.schema_version,
        commandId: receipt.command_id,
        beforeRevision: receipt.before_revision,
        afterRevision: receipt.after_revision,
        events: receipt.events,
        publicCommitment: receipt.public_commitment,
        nextDecision: receipt.next_decision,
      },
    };
  }

  dispose(): void {
    this.#battle?.free();
    this.#battle = undefined;
  }
  [Symbol.dispose](): void { this.dispose(); }
}
