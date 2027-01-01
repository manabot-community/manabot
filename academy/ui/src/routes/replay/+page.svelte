<script lang="ts">
  /**
   * Replay: any saved game on the board, finished or not, read-only, with a
   * transport bar where live play has its input and the decision strip under
   * it. At a recorded choice the board draws that choice's own frame, every
   * offer on its card and row with the recorded policy beside it; elsewhere
   * the recorded board. At an analysed decision "See its line"
   * draws the analysing policy's own line from there (its first choice, then
   * the policy and the game's opponent to the end of the next turn) on the
   * same board, and "Next key moment" walks the analysis's key moments.
   *
   * The address is the state: `trace`, `position`, `near` (0, 1 or chooser),
   * `view` (acting or spectator), plus `review` to open the sheet at the
   * addressed position or the beginning of the game.
   * The replay store owns the read cursor and Watch production;
   * this page only binds them to the board.
   */
  import { recordedDeckLabel } from '$lib/decks';
  import { HOSTED_MODES } from '$lib/setup-url';
  import { friendlyDeckName } from '$lib/hosted-games';
  import { modeStore } from '$lib/mode.svelte';
  import { goto, replaceState } from '$app/navigation';
  import { page } from '$app/state';
  import { tick, untrack, type Snippet } from 'svelte';
  import WorkStatus from '$lib/components/WorkStatus.svelte';
  import ReviewSheet from '$lib/components/ReviewSheet.svelte';
  import Board from '$lib/board/Board.svelte';
  import Transport from '$lib/board/Transport.svelte';
  import { buildDecisionComparison, buildReviewCurve, buildReviewMoments, keyMomentShortcuts } from '$lib/review-sheet';
  import { buildHistory, hasTrackHistory, legacyMoveHistory, type CursorScope, type HistoryTurn } from '$lib/board/history';
  import { prefersReducedMotion } from '$lib/board/motion';
  import { gameResult } from '$lib/board/result';
  import { shortName } from '$lib/opponent-name';
  import {
    activeRibbonSeat, analysedEvidence, analysedMarks, analysisShownMoves, bottomSeat, choosingSeat, entryPosition, historyAnalysisShown, historyKeyAt, historyMoveMarks, humanSeatAt, moveAt, moveMarks, offerEvidence, perspectiveLabel, perspectiveOf, pilotSeatAt, planReviewJump, positionHeading, positionKeyForEvent, recordedFrame, replayBeatDelayMs, replayLog, reviewTransitionBoards, seatIdentity, sinceRevision, stripMarks, swapHistoryNotes, transitionWalkStops, type Perspective, type ReplayMode,
  } from '$lib/board/replay';
  import { analysisStatus, byEvent, firstChoice, keyMoments, scoreName, type AgentLine, type Analysis, type AnalysisChoices } from '$lib/analysis';
  import { agreement, duration, estimateArc, numberRows, playOrDraw, seatColumnLabel, type GameNumbers } from '$lib/numbers';
  import { createReplayStore } from '$lib/replay.svelte';
  import type { RecordedDecks } from '$lib/recording';
  import { createPresentationPlayer } from '$lib/presentation.svelte';
  import type { PlayerIdentity } from '$lib/player-identity';
  import type { ExperienceFrame } from '$lib/types';

  const replayStore = createReplayStore();
  const presentation = createPresentationPlayer();
  const hosted = $derived(modeStore.mode === 'hosted');
  let perspective = $state<Perspective>(0);
  let replayMode = $state<ReplayMode>('step');
  let stripOpen = $state(page.url.searchParams.get('strip') === '1');
  let reviewSheetOpen = $state(page.url.searchParams.has('review'));
  let reviewToggle = $state<HTMLButtonElement>();
  let loaded = '';
  let lastHistoryKey = '';
  /** Sub-step cursor (event seq) inside a recorded `consequences` transition's kept `boards`. */
  let subCursor = $state<number | null>(null);
  let subScope = $state<CursorScope>('line');
  let beatQueue = $state.raw<number[]>([]);
  let walkingBeats = $state(false);
  let walkHeld = $state(false);
  let pendingSubCursor: number | null = null;
  let pendingAnimateForward = false;

  const current = $derived(replayStore.current);
  const index = $derived(replayStore.index);
  const positions = $derived(index?.positions ?? []);
  const selectedKey = $derived(positions[replayStore.selected]?.key ?? current?.key ?? '');
  const retrySearch = $derived(!!index?.mirror_retry && (index.mirror_retry.code.startsWith('search_') || index.mirror_retry.code.startsWith('mirror_')));
  const atLiveEdge = $derived(replayStore.selected === positions.length - 1 && current?.key === selectedKey);
  // The analysing policy's line from one decision, drawn in place of the recording.
  type LineTrigger = 'see-line' | 'review-see-line' | 'ask-see-line';
  let line = $state.raw<{ line: AgentLine; base: ExperienceFrame; trigger: LineTrigger } | null>(null);
  let lineAt = $state(0);
  let lineBusy = $state(false);
  const locked = $derived(!!line || lineBusy);

  // ———————————————— Seats and names

  // "You" in the move list is the person in a Play game, the log's viewer in an
  // MTG Arena log (whose players are both people), else seat 1.
  const arenaLog = $derived(index?.source_kind === 'mtg_arena_log');
  const heroSeat = $derived<0 | 1>(arenaLog
    ? (index?.starting_human_seat ?? 0)
    : index?.players.find(player => player.kind === 'human')?.seat === 1 ? 1 : 0);
  const seatSwaps = $derived(index?.seat_swaps ?? []);
  const startingHeroSeat = $derived<0 | 1>(index?.starting_human_seat ?? heroSeat);
  const played = $derived(!!index?.players.some(player => player.kind === 'human') && !index?.watch);
  const currentHero = $derived<0 | 1>(played ? humanSeatAt(startingHeroSeat, seatSwaps, current?.event ?? null) : heroSeat);
  const bottom = $derived(bottomSeat(perspective, positions, replayStore.selected));
  const identity = (seat: number): PlayerIdentity => seatIdentity(index, seat);
  // A played game names its person "You"; two players of one name are told apart by seat.
  const nameOf = (seat: number): string => {
    const player = index?.players.find(candidate => candidate.seat === seat);
    if (player?.kind === 'human' && !index?.watch) return 'You';
    const name = identity(seat).compact;
    return name === identity(1 - seat).compact ? `${name} · seat ${seat + 1}` : name;
  };
  // Sentences use the short name ("Heuristic cast…"); the plate keeps its kind.
  const saidOf = (seat: number): string => {
    const name = nameOf(seat);
    if (name === 'You') return name;
    const said = shortName(name);
    return said === shortName(nameOf(1 - seat)) ? `${said} (seat ${seat + 1})` : said;
  };
  const otherSeat = (seat: 0 | 1): 0 | 1 => (seat === 0 ? 1 : 0);
  const pilotAt = (seat: 0 | 1, hero: 0 | 1 = currentHero): 0 | 1 => pilotSeatAt(seat, heroSeat, hero);
  const saidAt = (seat: 0 | 1, hero: 0 | 1 = currentHero): string => saidOf(pilotAt(seat, hero));
  const hostedOpponent = $derived(index?.hosted_mode ? `Manabot (${HOSTED_MODES[index.hosted_mode]})` : 'Manabot');
  const deckOf = (seat: number): string | null => {
    const player = index?.players.find(candidate => candidate.seat === seat);
    if (!player?.deck) return null;
    const raw = recordedDeckLabel(player.deck, player.deck_name);
    return hosted ? friendlyDeckName(raw) : raw;
  };

  // ———————————————— What the board draws

  const transitionBoardsState = $derived(
    current && index
      ? reviewTransitionBoards(current, bottom, index.winner)
      : { boards: [], error: null as string | null },
  );
  interface AskPolicyChoice {
    id: string;
    name: string;
    provider: string;
    recommended: boolean;
    summary: string;
    supports_search?: boolean;
  }
  interface AskOption {
    index: number;
    offer_id: number;
    label: string;
    verb: string;
    probability: number | null;
    prior_probability?: number | null;
    after_score: number | null;
    is_top: boolean;
  }
  interface AskSearchSummary {
    rollouts: number;
    worlds: number;
    depth: number;
    seconds: number;
    budget_seconds: number;
    searched_actions: number[];
    note: string;
  }
  type AskReading =
    | {
        status: 'ok';
        position: string;
        method: string;
        trivial: boolean;
        policy: { id: string; name: string; provider: string; supports_search?: boolean };
        win_chance: number | null;
        value: number | null;
        semantic: string | null;
        decision: import('$lib/analysis').AnalysedDecision;
        frame: ExperienceFrame;
        options: AskOption[];
        search?: AskSearchSummary | null;
        opaque_stack_count: number;
      }
    | {
        status: 'unsupported_cards';
        reason: string;
        unsupported_cards: string[];
        policy: { id: string; name: string; provider: string; supports_search?: boolean };
      }
    | {
        status: 'not_reconstructible' | 'policy_error' | 'unavailable';
        reason: string;
        policy: { id: string; name: string; provider: string; supports_search?: boolean };
      };

  const hasArenaAsk = $derived(index?.arena_ask?.source?.kind === '17lands');
  let askPolicies = $state<AskPolicyChoice[]>([]);
  let askPolicy = $state('');
  let askSearch = $state(false);
  let askReading = $state.raw<AskReading | null>(null);
  let askBusy = $state(false);
  let askError = $state('');
  let askOverlay = $state(true);
  let askRequestSeq = 0;
  const selectedAskPolicy = $derived(askPolicies.find(p => p.id === askPolicy) ?? askPolicies[0] ?? null);

  const askDecisionIndices = $derived.by(() => {
    const keys = index?.arena_ask?.decision_keys;
    if (!keys?.length) return [];
    const wanted = new Set(keys);
    const out: number[] = [];
    positions.forEach((position, i) => {
      if (wanted.has(position.key)) out.push(i);
    });
    return out;
  });
  const prevAskDecision = $derived(askDecisionIndices.findLast(i => i < replayStore.selected) ?? null);
  const nextAskDecision = $derived(askDecisionIndices.find(i => i > replayStore.selected) ?? null);

  const recorded = $derived(current && index ? recordedFrame(current, index, bottom) : null);
  const lineFrame = $derived.by<ExperienceFrame | null>(() => {
    const step = line?.line.steps[lineAt];
    return line && step ? { ...line.base, projection: step.projection, offers: [], prompt: null } : null;
  });
  let linesRead = $state(0);
  const branched = $derived(lineFrame !== null);
  const askFrame = $derived(
    !branched && askOverlay && bottom === heroSeat && askReading?.status === 'ok' && askReading.position === current?.key
      ? askReading.frame
      : null,
  );
  const frame = $derived(lineFrame ?? askFrame ?? recorded);
  const branch = $derived(branched ? `line:${linesRead}` : 'recorded');
  const viewerSeat = $derived<0 | 1>(branched ? (frame!.projection.agent.player_index === 1 ? 1 : 0) : bottom);
  // Who is marked as choosing, and whose hand is out, at the recorded position.
  const gameOver = $derived(frame?.projection.game_over ?? false);
  const seatChoosing = $derived(branched || gameOver ? null : choosingSeat(positions, replayStore.selected));
  // On a policy's line the hand out is its own while the move shown is its own.
  const seatActing = $derived(
    branched ? (line?.line.steps[lineAt]?.actor === 'agent' ? viewerSeat : null)
      : activeRibbonSeat(positions, replayStore.selected, gameOver));
  // ———————————————— Analysis: a policy's reading of your decisions

  let analyses = $state.raw<Analysis[] | null>(null);
  let analysisChoices = $state.raw<AnalysisChoices | null>(null);
  let analysisChoice = $state<string | null>(null);
  let analyseWith = $state('');
  let analysisError = $state('');
  let analysisPoll: ReturnType<typeof setTimeout> | undefined;
  const analysis = $derived(analyses?.find(item => item.id === analysisChoice) ?? analyses?.at(-1) ?? null);
  const analysed = $derived(byEvent(analysis));
  const analysisName = $derived(analysis ? shortName(analysis.policy.name) : '');
  const agreed = $derived(analysis ? agreement(analysis) : null);
  const analysisScoreName = $derived(scoreName(analysis?.decisions.find(decision => firstChoice(decision) !== null)?.semantic ?? null)?.toLowerCase());
  const analysisScale = $derived(analysis && analysisScoreName && agreed
    ? `${analysisName}'s ${analysisScoreName} (%) from your seat · ${agreed.of} of ${analysis.total} decisions`
    : null);
  const analysedHere = $derived(current?.kind === 'choice' && current.event !== undefined ? analysed.get(current.event) ?? null : null);
  const evidence = $derived(
    !branched && askFrame && askReading?.status === 'ok'
      ? analysedEvidence(askFrame, askReading.decision, null, shortName(askReading.policy.name))
      : !branched && current?.decision && recorded
        ? analysedHere ? analysedEvidence(recorded, analysedHere, current.decision.offer_id, analysisName) : offerEvidence(recorded, current.outputs, current.decision.offer_id)
        : null,
  );
  const activeLinePolicyName = $derived(
    analysis ? analysisName : askReading?.status === 'ok' ? shortName(askReading.policy.name) : 'Manabot',
  );

  // ———————————————— The game in numbers

  let numbers = $state.raw<GameNumbers | null>(null);
  const numbersFirstSeat = $derived<0 | 1>(seatSwaps.length ? 0 : heroSeat);
  const numbersRows = $derived(numbers ? numberRows(numbers, numbersFirstSeat) : []);
  const arc = $derived(analysis ? estimateArc(analysis, seatSwaps) : null);

  async function loadDecklists(): Promise<RecordedDecks> {
    const seat = startingHeroSeat;
    const { seats } = await replayStore.api<{ seats: RecordedDecks }>(
      `/api/traces/${encodeURIComponent(loaded)}/decklists`,
    );
    return [seats[seat], seats[otherSeat(seat)]];
  }

  async function loadNumbers(id: string): Promise<void> {
    numbers = null;
    if (!played) return;
    try {
      const read = await replayStore.api<{ numbers: GameNumbers | null }>(`/api/traces/${encodeURIComponent(id)}/numbers`);
      if (replayStore.index?.id === id) numbers = read.numbers;
    } catch { /* Review stands without its numbers. */ }
  }

  const EMPTY_LABELS = { objects: {}, players: {}, stacks: {} };
  const useTrack = $derived(
    index?.watch
      ? (index.track_history ?? hasTrackHistory(presentation.events))
      : hasTrackHistory(index?.history ?? []),
  );
  const entries = $derived(useTrack ? [] : replayLog(positions, startingHeroSeat, saidAt, seatSwaps));
  const history = $derived.by((): { turns: HistoryTurn[]; scope: string } => {
    const recording = `replay:${index?.id ?? ''}`;
    const players = { youSeat: heroSeat, you: saidOf(heroSeat), opponent: saidOf(1 - heroSeat) };
    if (useTrack) {
      const trackEvents = index?.watch ? presentation.events : (index?.history ?? []);
      const labelsFor = index?.watch
        ? (i: number) => presentation.labelsAt(i)
        : () => EMPTY_LABELS;
      const swapOptions = seatSwaps.length > 0 && played
        ? (() => {
            const byRevision = new Map<number, { event: number | null; automatic: boolean }>();
            for (const position of positions) {
              if (position.revision == null) continue;
              const prev = byRevision.get(position.revision);
              byRevision.set(position.revision, {
                event: position.event ?? prev?.event ?? null,
                automatic: position.kind === 'consequences' ? position.automatic : (prev?.automatic ?? false),
              });
            }
            const eventAtRevision = (revision: number): number | null => {
              const exact = byRevision.get(revision);
              if (exact) return exact.event;
              for (const position of positions) {
                if (position.revision != null && position.revision >= revision) return position.event ?? null;
              }
              return null;
            };
            return {
              notes: swapHistoryNotes(seatSwaps, positions, trackEvents),
              playersFor: (event: (typeof trackEvents)[number]) => ({
                youSeat: humanSeatAt(startingHeroSeat, seatSwaps, eventAtRevision(event.from_revision)),
                you: players.you,
                opponent: players.opponent,
              }),
              isAutomatic: (event: (typeof trackEvents)[number]) => {
                const info = byRevision.get(event.from_revision);
                return info ? info.automatic : (event.caused_by === null || event.caused_by.startsWith('authority.auto.'));
              },
            };
          })()
        : {};
      const turns = buildHistory(trackEvents, labelsFor, players, {
        jumpKeyFor: (event, isMove) => positionKeyForEvent(positions, event, isMove),
        // A log records what players did, never which acts were automatic.
        ...(arenaLog ? { isAutomatic: () => false } : {}),
        ...swapOptions,
      });
      return { turns, scope: index?.watch ? presentation.scope : `${recording}:history` };
    }
    const turns = legacyMoveHistory(entries, { you: saidOf(heroSeat), opponent: saidOf(1 - heroSeat) }, new Map(), []);
    return { turns, scope: `${recording}:moves` };
  });
  const currentMove = $derived.by<string | null>(() => {
    if (!useTrack) return moveAt(entries, positions, replayStore.selected);
    const keys = new Set<string>();
    for (const turn of history.turns) {
      for (const item of turn.lines) {
        if (item.jumpKey) keys.add(item.jumpKey);
        for (const child of item.children) if (child.jumpKey) keys.add(child.jumpKey);
      }
    }
    return historyKeyAt(keys, positions, replayStore.selected);
  });
  const transitionStops = $derived(
    current ? transitionWalkStops(history.turns, transitionBoardsState.boards, current) : [],
  );
  const baseMarks = $derived(stripMarks(positions, startingHeroSeat, seatSwaps));
  const marks = $derived(analysis ? analysedMarks(baseMarks, positions, analysed) : baseMarks);
  const marksByMove = $derived(useTrack ? historyMoveMarks(history.turns, positions, startingHeroSeat, analysed, seatSwaps) : moveMarks(entries, positions, analysed));
  const shownMoves = $derived(useTrack ? historyAnalysisShown(history.turns, positions, startingHeroSeat, seatSwaps) : analysisShownMoves(entries, positions));
  const since = $derived(line ? null : sinceRevision(positions, replayStore.selected));

  // ———————————————— Key moments and its line

  const moments = $derived(analysis ? keyMoments(analysis, seatSwaps) : []);
  const momentHere = $derived(current?.kind === 'choice' ? moments.find(moment => moment.event === current.event) ?? null : null);
  const canSeeLine = $derived(!line && analysedHere !== null && firstChoice(analysedHere) !== null);
  const canShowReviewSheet = $derived(Boolean(played && index && !index.watch && !index.pitfight && !hasArenaAsk));
  const reviewMoments = $derived(buildReviewMoments(moments, positions, analysed));
  const momentKeys = $derived(keyMomentShortcuts(reviewMoments, replayStore.selected));
  const prevMoment = $derived(momentKeys['[']);
  const nextMoment = $derived(momentKeys[']']);
  const reviewCurve = $derived(analysis ? buildReviewCurve(marks, replayStore.selected, reviewMoments) : null);
  const decisionOptions = $derived(
    !branched && analysedHere && recorded
      ? buildDecisionComparison(recorded, analysedHere, current?.decision?.offer_id ?? null)
      : [],
  );
  const reviewHeadline = $derived.by(() => {
    if (!index) return 'Review';
    if (index.status !== 'completed') return 'In progress';
    if (index.winner === null) return 'Draw';
    return saidOf(index.winner) === 'You' ? 'Victory' : 'Defeat';
  });
  const reviewSubtitle = $derived.by(() => {
    if (!index) return '';
    return [
      numbers ? `${numbers.turns} ${numbers.turns === 1 ? 'turn' : 'turns'}` : null,
      playOrDraw(heroSeat, startingHeroSeat),
      hosted && index.decklists ? (index.decklists === 'open' ? 'Open decklists' : 'Closed decklists') : null,
      duration(index.started_at, index.ended_at),
    ].filter(Boolean).join(' · ');
  });
  const lineEnd = $derived.by(() => {
    if (!line) return '';
    const { end, winner } = line.line;
    if (end === 'turn') return 'to the end of the next turn';
    if (end === 'limit') return 'until its length limit';
    if (end === 'capacity') return 'until the board exceeded policy capacity';
    const lineSeat = humanSeatAt(startingHeroSeat, seatSwaps, line.line.event);
    return winner === null ? 'to a draw' : winner === lineSeat ? 'to a win for your seat' : `to a win for ${saidOf(1 - heroSeat)}`;
  });

  // An unfinished hosted game's id also grants access to resume it.
  const canShare = $derived(index?.status === 'completed' || modeStore.mode === 'full' && modeStore.loaded);
  const shareUrl = $derived(canShare && index && current
    ? `${page.url.origin}/replay?${new URLSearchParams({ trace: index.id, review: '1', position: current.key })}`
    : null);
  const playOnHref = $derived(canShare && played && index && !index.pitfight
    && current?.kind === 'choice' && current.event !== undefined
    && current.viewer === humanSeatAt(startingHeroSeat, seatSwaps, current.event)
    ? `/?played_from=${encodeURIComponent(index.id)}&event=${current.event}` : null);

  async function seeLine(trigger: LineTrigger): Promise<void> {
    const id = index?.id;
    if (!id || !analysis || !analysedHere || firstChoice(analysedHere) === null || !recorded) return;
    const base = recorded;
    const from = replayStore.selected;
    replayStore.pause(); lineBusy = true; analysisError = '';
    try {
      const read = await replayStore.api<AgentLine>(`/api/traces/${encodeURIComponent(id)}/analyses/${encodeURIComponent(analysis.id)}/line`, { event: analysedHere.event });
      if (replayStore.index?.id !== id || replayStore.selected !== from) return;
      line = { line: read, base, trigger }; lineAt = 0; linesRead += 1;
    } catch (reason) { analysisError = reason instanceof Error ? reason.message : String(reason); }
    finally { lineBusy = false; }
  }
  async function seeAskLine(): Promise<void> {
    const id = index?.id;
    const base = askFrame ?? recorded;
    if (!id || !current || !base || askReading?.status !== 'ok') return;
    const from = replayStore.selected;
    replayStore.pause(); lineBusy = true; askError = '';
    try {
      const read = await replayStore.api<AgentLine>(`/api/traces/${encodeURIComponent(id)}/ask/line`, {
        position: current.key,
        policy: askPolicy || null,
      });
      if (replayStore.index?.id !== id || replayStore.selected !== from) return;
      line = { line: read, base, trigger: 'ask-see-line' }; lineAt = 0; linesRead += 1;
    } catch (reason) { askError = reason instanceof Error ? reason.message : String(reason); }
    finally { lineBusy = false; }
  }
  async function returnFromLine(): Promise<void> {
    const trigger = line?.trigger;
    line = null; lineAt = 0;
    await tick();
    const button = document.querySelector<HTMLButtonElement>(`[data-testid="${trigger}"]`);
    (button ?? document.querySelector<HTMLButtonElement>('[data-testid="see-line"]'))?.focus();
  }

  const ending = $derived(frame && !branched && frame.projection.game_over && index
    ? gameResult(frame, { you: saidAt(viewerSeat), opponent: saidAt(otherSeat(viewerSeat)) }, index.winner)
    : null);

  const status = $derived(!index ? ''
    : replayStore.busy ? 'Reading saved recording…'
      : index.record_stop?.status === 'diverged' ? `Stopped at decision ${index.record_stop.index} · saved recording only`
        : index.status === 'completed' ? `Finished · ${index.winner === null ? 'Draw' : saidOf(index.winner) === 'You' ? 'You win' : `${saidOf(index.winner)} wins`}`
          : index.status === 'active' ? index.watch ? atLiveEdge ? 'Waiting at the live edge' : 'Live Watch · reading saved recording' : 'In progress · the moves so far'
            : 'Stopped · saved recording only');
  const sourceLabel = $derived(
    index?.arena_ask?.source?.kind === '17lands'
      ? `17Lands${index.arena_ask.source.expansion ? ` · ${index.arena_ask.source.expansion}` : ''}`
      : index?.source_kind === 'mtg_arena_log' ? 'MTG Arena log' : index?.source_kind === 'play' ? 'Recorded Play game' : index?.source_kind === 'training' ? 'Training game'
        : index?.source_kind ? 'Evaluation game' : index?.watch && !index.record_stop ? 'Watch' : 'Recorded game',
  );
  const perspectiveText = $derived(!current ? ''
    : current.kind === 'choice' && current.decision
      ? `${current.revealed ? 'Both hands · spectator view' : `Acting view · seat ${current.viewer + 1}`} · chooser seat ${current.decision.viewer + 1}`
      : current.revealed ? 'Both hands · spectator view'
      : `Recorded seat-${current.viewer + 1} view · private post-action views unavailable`);

  // ———————————————— Opening a recording

  $effect(() => {
    const id = page.url.searchParams.get('trace');
    if (!id) { untrack(() => { void goto(hosted ? '/' : '/games', { replaceState: true }); }); return; }
    if (id === loaded) return;
    loaded = id;
    untrack(() => { void open(id); });
  });

  async function open(id: string): Promise<void> {
    lastHistoryKey = '';
    clearTimeout(analysisPoll);
    line = null; lineAt = 0; lineBusy = false;
    analyses = null; analysisChoices = null; analysisChoice = null; analyseWith = ''; analysisError = '';
    askReading = null; askError = ''; askBusy = false;
    let saved: { key?: string; near?: number | 'chooser'; reveal?: boolean; mode?: ReplayMode } = {};
    try { saved = JSON.parse(sessionStorage.getItem(`etude.replay.${id}`) ?? '{}'); } catch { /* Invalid preferences select no private data. */ }
    const params = page.url.searchParams;
    const animateParam = params.get('animate');
    replayMode = animateParam === '1' || animateParam === 'true'
      ? 'animate'
      : animateParam === '0' || animateParam === 'false'
        ? 'step'
        : saved.mode === 'animate'
          ? 'animate'
          : 'step';
    walkingBeats = false;
    beatQueue = [];
    walkHeld = false;
    pendingAnimateForward = false;
    const review = params.has('review');
    const position = params.get('position');
    reviewSheetOpen = review;
    // The address, then what was last chosen here, then the recording's default (both hands in a Watch).
    const view = params.get('view');
    replayStore.reveal = view !== null ? view === 'spectator' : saved.reveal ?? null;
    await replayStore.open(id, position ?? (review ? undefined : saved.key));
    if (review && !position && replayStore.selected !== 0) await replayStore.seek(0);
    const near = params.get('near') ?? (saved.near === undefined ? null : String(saved.near));
    perspective = perspectiveOf(near, replayStore.index ?? { players: [] });
    if (replayStore.index?.arena_ask) {
      await loadAskPolicies();
    } else {
      await Promise.all([loadAnalyses(id, true), loadNumbers(id)]);
    }
  }

  async function loadAskPolicies(): Promise<void> {
    if (askPolicies.length) return;
    try {
      const data = await replayStore.api<{ policies: AskPolicyChoice[]; default: string | null }>('/api/ask/policies');
      askPolicies = data.policies;
      if (!askPolicy && data.default) askPolicy = data.default;
    } catch (reason) {
      askError = reason instanceof Error ? reason.message : String(reason);
    }
  }

  async function fetchAsk(id: string, positionKey: string, policy: string | null, useSearch = false): Promise<void> {
    const seq = ++askRequestSeq;
    askBusy = true;
    askError = '';
    try {
      const result = await replayStore.api<AskReading>(`/api/traces/${encodeURIComponent(id)}/ask`, {
        position: positionKey,
        policy,
        search: useSearch,
        budget_seconds: 10.0,
      });
      if (seq !== askRequestSeq || replayStore.index?.id !== id || replayStore.current?.key !== positionKey) return;
      askReading = result;
    } catch (reason) {
      if (seq === askRequestSeq) {
        askError = reason instanceof Error ? reason.message : String(reason);
        askReading = null;
      }
    } finally {
      if (seq === askRequestSeq) askBusy = false;
    }
  }

  $effect(() => {
    const id = index?.id;
    const key = current?.key;
    const policy = askPolicy || null;
    const useSearch = askSearch;
    if (!hasArenaAsk || !id || !key || branched) return;
    untrack(() => {
      void fetchAsk(id, key, policy, useSearch);
    });
  });

  /**
   * Reads this game's analyses, following one that is running. Opening reads
   * who may analyse it once (it re-executes the game); following reads only the
   * saved analyses. A finished played game with no analysis opens its default
   * one; an unfinished game is analysed only when asked.
   */
  async function loadAnalyses(id: string, opening = false): Promise<void> {
    clearTimeout(analysisPoll);
    const index = replayStore.index;
    // A Pitfight battle has no policy trained for its format to read it.
    if (!index || index.id !== id || index.watch || index.pitfight) { analyses = null; analysisChoices = null; return; }
    const path = `/api/traces/${encodeURIComponent(id)}/analyses`;
    try {
      const choices = opening ? await replayStore.api<AnalysisChoices>(`/api/traces/${encodeURIComponent(id)}/analyses/policies`) : analysisChoices;
      let list = (await replayStore.api<{ analyses: Analysis[] }>(path)).analyses;
      if (opening && !list.length && choices?.default && played && index.status === 'completed') {
        await replayStore.api(path, { policy: choices.default });
        list = (await replayStore.api<{ analyses: Analysis[] }>(path)).analyses;
      }
      if (replayStore.index?.id !== id) return;
      analysisChoices = choices; analyses = list; analysisError = '';
      if (!analyseWith) analyseWith = choices?.default ?? choices?.policies[0]?.sha256 ?? '';
      if (list.some(item => item.status === 'running')) analysisPoll = setTimeout(() => void loadAnalyses(id), 1000);
    } catch (reason) { analysisError = reason instanceof Error ? reason.message : String(reason); }
  }

  async function analyse(policy: string): Promise<void> {
    const id = index?.id;
    if (!id || !policy) return;
    try {
      const started = await replayStore.api<{ id: string }>(`/api/traces/${encodeURIComponent(id)}/analyses`, { policy });
      analysisChoice = started.id;
      await loadAnalyses(id);
    } catch (reason) { analysisError = reason instanceof Error ? reason.message : String(reason); }
  }
  $effect(() => () => clearTimeout(analysisPoll));

  // The presentation track up to this position: load before DOM updates so
  // Animate mode starts on the transition's first beat without flashing its end.
  $effect.pre(() => {
    if (!current || !index) return;
    const key = current.key;
    const kind = current.kind;
    untrack(() => {
      if (key === lastHistoryKey) return;
      lastHistoryKey = key;
      const batches = current.history.map((event, i) => ({ events: [event], labels: current.history_labels[i] }));
      presentation.loadPrefix(batches, `replay:${index.id}:viewer:${current.viewer}`);
      const animateForward = pendingAnimateForward;
      pendingAnimateForward = false;
      walkHeld = false;
      if (kind === 'consequences' && pendingSubCursor !== null) {
        walkingBeats = false;
        beatQueue = [];
        subCursor = pendingSubCursor;
        subScope = 'line';
        pendingSubCursor = null;
      } else if (kind === 'consequences' && replayMode === 'animate' && animateForward && !prefersReducedMotion()) {
        const stops = transitionStops;
        if (stops.length > 0) {
          beatQueue = stops.map(stop => stop.seq);
          subCursor = stops[0].seq;
          subScope = 'stop';
          walkingBeats = true;
        } else {
          walkingBeats = false;
          beatQueue = [];
          subCursor = null;
          subScope = 'line';
        }
      } else {
        walkingBeats = false;
        beatQueue = [];
        subCursor = null;
        subScope = 'line';
        pendingSubCursor = null;
      }
    });
  });

  // The address follows the position, the perspective, the view and the mode.
  $effect(() => {
    if (!current || !index) return;
    const saved = { key: selectedKey, near: perspective, reveal: replayStore.reveal, mode: replayMode };
    const review = reviewSheetOpen;
    untrack(() => {
      sessionStorage.setItem(`etude.replay.${index.id}`, JSON.stringify(saved));
      const url = new URL(location.href);
      url.searchParams.set('trace', index.id); url.searchParams.set('position', saved.key);
      url.searchParams.set('near', String(saved.near)); url.searchParams.set('view', saved.reveal ? 'spectator' : 'acting');
      if (saved.mode === 'animate') url.searchParams.set('animate', '1');
      else url.searchParams.delete('animate');
      if (review) url.searchParams.set('review', '1');
      else url.searchParams.delete('review');
      replaceState(url, {});
    });
  });

  // ———————————————— Transport

  function clearBeats(): void {
    walkingBeats = false;
    beatQueue = [];
    walkHeld = false;
    subCursor = null;
    subScope = 'line';
  }

  function startTransitionWalk(): void {
    const stops = transitionStops;
    if (!stops.length) return;
    beatQueue = stops.map(stop => stop.seq);
    subCursor = stops[0].seq;
    subScope = 'stop';
    walkHeld = false;
    walkingBeats = !prefersReducedMotion();
  }

  function setReplayMode(nextMode: ReplayMode): void {
    if (nextMode === replayMode) return;
    replayMode = nextMode;
    if (nextMode === 'step') {
      clearBeats();
      pendingAnimateForward = false;
    } else if (!replayStore.playing && current?.kind === 'consequences' && transitionStops.length > 0) {
      startTransitionWalk();
    }
  }

  // Beat walk timer in Animate mode: advances through each kept board stop of a
  // `consequences` transition, pausing while the caption or combat table is held.
  $effect(() => {
    const seq = subCursor;
    const speed = replayStore.speed;
    if (replayMode !== 'animate' || !walkingBeats || seq === null || walkHeld) return;
    const timer = setTimeout(() => {
      untrack(() => {
        if (!walkingBeats || subCursor !== seq) return;
        const idx = beatQueue.indexOf(seq);
        if (idx >= 0 && idx + 1 < beatQueue.length) {
          subCursor = beatQueue[idx + 1];
        } else {
          walkingBeats = false;
          beatQueue = [];
          if (replayStore.playing) {
            pendingAnimateForward = true;
            void replayStore.next(true);
          } else {
            subCursor = null;
            subScope = 'line';
          }
        }
      });
    }, replayBeatDelayMs('beat', speed));
    return () => clearTimeout(timer);
  });

  // Playback advances one position per beat; in Animate mode consequences walk
  // their kept board stops above before advancing to the next position.
  $effect(() => {
    if (!replayStore.playing || replayStore.busy || (replayStore.producing && atLiveEdge) || walkingBeats || walkHeld) return;
    let delay = 1000 / replayStore.speed;
    if (replayMode === 'animate') {
      if (current?.kind === 'consequences' && transitionStops.length === 0) {
        delay = replayBeatDelayMs('empty', replayStore.speed);
      } else if (current?.kind === 'choice') {
        const label = current.label ?? '';
        const isPass = label === 'Pass priority' || label.startsWith('Pass ');
        delay = replayBeatDelayMs('choice', replayStore.speed, isPass);
      }
    }
    const timer = setTimeout(() => {
      if (replayMode === 'animate') pendingAnimateForward = true;
      void replayStore.next(true);
    }, delay);
    return () => clearTimeout(timer);
  });
  $effect(() => () => replayStore.cancelReads());

  function seek(selected: number, keepPending = false): void {
    if (!positions.length) return;
    pendingAnimateForward = false;
    if (!keepPending) { clearBeats(); pendingSubCursor = null; }
    void replayStore.seek(Math.max(0, Math.min(positions.length - 1, selected)));
  }
  function next(): void {
    replayStore.pause();
    if (replayMode === 'animate' && walkingBeats && subCursor !== null) {
      const idx = beatQueue.indexOf(subCursor);
      if (idx >= 0 && idx + 1 < beatQueue.length) {
        subCursor = beatQueue[idx + 1];
        return;
      }
      clearBeats();
      return;
    }
    clearBeats();
    pendingSubCursor = null;
    pendingAnimateForward = replayMode === 'animate';
    if (atLiveEdge && index?.mirror_retry) void replayStore.produce(true);
    else void replayStore.next();
  }
  function decision(direction: -1 | 1): void {
    if (hasArenaAsk) {
      const target = direction < 0 ? prevAskDecision : nextAskDecision;
      if (target !== null) seek(target);
      return;
    }
    const at = replayStore.selected;
    const target = direction < 0
      ? positions.findLastIndex((position, i) => i < at && position.kind === 'choice')
      : positions.findIndex((position, i) => i > at && position.kind === 'choice');
    if (target >= 0) seek(target);
  }
  function togglePlaying(): void {
    if (replayStore.playing) {
      replayStore.pause();
      walkingBeats = false;
    } else {
      if (replayMode === 'animate' && current?.kind === 'consequences' && transitionStops.length > 0 && subCursor === null) {
        replayStore.playing = true;
        startTransitionWalk();
      } else {
        clearBeats();
        replayStore.playing = true;
      }
    }
  }
  function jump(id: string, boardSeq: number | null = null): void {
    const key = entryPosition(id);
    const plan = planReviewJump(positions, replayStore.selected, current?.key ?? null, key, boardSeq);
    if (!plan) return;
    if (plan.kind === 'subcursor') {
      replayStore.pause();
      walkingBeats = false;
      beatQueue = [];
      subCursor = plan.seq;
      subScope = 'line';
      return;
    }
    if (plan.pendingSubCursor !== null) {
      pendingSubCursor = plan.pendingSubCursor;
      seek(plan.index, true);
      return;
    }
    seek(plan.index);
  }

  function closeReviewSheet(): void {
    reviewSheetOpen = false;
    reviewToggle?.focus();
  }

  function onKeydown(event: KeyboardEvent): void {
    if (line && !event.metaKey && !event.ctrlKey && !event.altKey) {
      const last = line.line.steps.length - 1;
      if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') { event.preventDefault(); lineAt = Math.max(0, Math.min(last, lineAt + (event.key === 'ArrowLeft' ? -1 : 1))); }
      else if (event.key === 'Escape') { event.preventDefault(); void returnFromLine(); }
      return;
    }
    if (event.metaKey || event.ctrlKey || event.altKey || locked || !index) return;
    const target = event.target;
    if (target instanceof HTMLElement && (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName))) return;
    const control = target instanceof HTMLButtonElement || target instanceof HTMLAnchorElement || (target instanceof HTMLElement && target.tagName === 'SUMMARY');
    if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
      event.preventDefault();
      const direction = event.key === 'ArrowLeft' ? -1 : 1;
      if (event.shiftKey) decision(direction);
      else if (direction < 0) seek(replayStore.selected - 1);
      else next();
    } else if (!event.shiftKey && (event.key === '[' || event.key === ']')) {
      const at = momentKeys[event.key];
      if (at === null || replayStore.busy) return;
      event.preventDefault();
      seek(at);
    } else if (event.key === 'Home') { event.preventDefault(); seek(0); }
    else if (event.key === 'End') { event.preventDefault(); seek(positions.length - 1); }
    else if (event.key === ' ' && !control) { event.preventDefault(); togglePlaying(); }
  }

  function setPerspective(value: string): void {
    perspective = value === 'chooser' ? 'chooser' : value === '1' ? 1 : 0;
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#snippet notices()}
  {#if index?.mirror_retry && !replayStore.error}<p role="alert" class="notice">{index.mirror_retry.message}</p>{/if}
  {#if replayStore.error}<p role="alert" class="notice error">{replayStore.error}</p>{/if}
  {#if index?.record_stop?.reason}<p class="type-caption text-ink-2" style:overflow-wrap="anywhere">{index.record_stop.reason}</p>{/if}
  {#if index?.played_from}
    <p class="type-caption text-ink-2" data-testid="played-from">Played on from <a href={`/replay?trace=${encodeURIComponent(index.played_from.trace_id)}&review=1`}>an earlier game</a>{index.played_from.turn === null ? '' : ` at turn ${index.played_from.turn}`}: the moves before it are that game's.</p>
  {/if}
  {#if seatSwaps.length}
    <p class="type-caption text-ink-2" data-testid="seat-swaps">Swapped sides at {seatSwaps.map(swap => swap.turn == null ? 'start' : `turn ${swap.turn}`).join(', ')}.</p>
  {/if}
  {#if analysisError}<p role="alert" class="notice error">{analysisError}</p>{/if}
  {#if analysis && analysisStatus(analysis)}<p class="type-caption text-ink-2" role="status" data-testid="analysis-status">{analysisStatus(analysis)}</p>{/if}
  {#if analyses && analysisChoices && !analysis && !index?.watch}
    <p class="type-caption text-ink-3" data-testid="analysis-absent">{analysisChoices.unavailable ?? (analysisChoices.policies.length ? 'No analysis yet · Analyse with… in Settings' : 'No analysis: no registered policy can read this game. Install a policy provider (managym.bots) to analyse it.')}</p>
  {/if}
  {#if replayStore.producing && index}
    <section aria-label="Live frontier work" class="type-caption text-ink-2">
      <p>{atLiveEdge ? 'Producing the next decision.' : 'Reading a saved position; bot work belongs to the frontier.'}</p>
      {#if replayStore.workDisconnected}<p role="status">Connection unavailable; checking the same live frontier. No retry has been sent.</p>{/if}
      <WorkStatus work={replayStore.work} connected={!replayStore.workDisconnected} />
    </section>
  {/if}
  {#if line}
    <section class="line" aria-label="Its line" data-testid="agent-line">
      <p class="type-label text-ink-2">{activeLinePolicyName}'s line from here</p>
      <p class="type-caption text-ink-2">One play-out, {lineEnd}: {activeLinePolicyName}'s first choice in your seat, {saidOf(1 - heroSeat)} in theirs. The game as played is unchanged.</p>
      <ol class="line-moves type-caption">
        {#each line.line.steps as step, at (at)}
          <li><button class:current={at === lineAt} aria-current={at === lineAt ? 'step' : undefined} data-testid="line-move" onclick={() => (lineAt = at)}>
            <span class="text-ink-3">{step.actor === 'agent' ? activeLinePolicyName : saidOf(1 - heroSeat)}</span> {step.description}</button></li>
        {/each}
      </ol>
      <p class="line-controls">
        <button class="btn btn-ghost btn-sm" disabled={lineAt === 0} onclick={() => (lineAt -= 1)}>Previous</button>
        <button class="btn btn-ghost btn-sm" disabled={lineAt === line.line.steps.length - 1} onclick={() => (lineAt += 1)}>Next</button>
        <button class="btn btn-secondary btn-sm" data-testid="line-return" onclick={() => void returnFromLine()}>Return to the game</button>
      </p>
    </section>
  {:else if current}
    {#if hasArenaAsk}
      <section class="ask-panel" aria-label="Ask Manabot" data-testid="ask-panel">
        <div class="ask-panel-head">
          <span class="type-label text-ink-2">
            Ask Manabot{#if askReading?.policy} · {shortName(askReading.policy.name)}{/if}
          </span>
          {#if askReading?.status === 'ok' && askReading.win_chance !== null}
            <span class="ask-win" data-testid="ask-win-chance">
              {Math.round(askReading.win_chance * 100)}% {scoreName(askReading.semantic)?.toLowerCase() ?? 'score'}
            </span>
          {/if}
        </div>

        {#if askError}
          <p role="alert" class="type-caption text-error">{askError}</p>
        {:else if askBusy && (!askReading || (askReading.status === 'ok' && askReading.position !== current.key) || (askSearch && askReading.status === 'ok' && !askReading.search))}
          <p role="status" class="type-caption text-ink-2">
            {askSearch ? 'Running search (up to 10s budget)…' : 'Evaluating this board state…'}
          </p>
        {:else if askReading?.status === 'ok'}
          {#if askReading.search}
            <p class="type-caption text-ink-2" data-testid="ask-search-summary">
              Search · {askReading.search.rollouts} rollouts ({askReading.search.worlds} worlds × depth {askReading.search.depth}) in {askReading.search.seconds.toFixed(2)}s
            </p>
          {/if}
          {#if askReading.trivial}
            <p class="type-caption text-ink-2">
              Only one legal action here ({askReading.options[0]?.label ?? 'Pass priority'}).
            </p>
          {:else}
            <ol class="ask-options" data-testid="ask-options">
              {#each askReading.options.slice(0, 6) as option (option.offer_id)}
                {@const pct = option.probability !== null ? Math.round(option.probability * 1000) / 10 : null}
                {@const priorPct = option.prior_probability != null ? Math.round(option.prior_probability * 100) : null}
                <li class:top={option.is_top} data-testid="ask-option">
                  <div class="ask-option-row">
                    <span class="ask-option-label">{option.label}</span>
                    <span class="ask-option-nums">
                      {#if pct !== null}<span class="ask-prob">{pct >= 99.5 || pct < 0.1 ? `${Math.round(pct)}%` : `${pct.toFixed(1)}%`}</span>{/if}
                      {#if priorPct !== null}<span class="text-ink-3">(prior {priorPct}%)</span>{/if}
                      {#if option.after_score !== null}<span class="text-ink-3">→ {Math.round(option.after_score * 100)}%</span>{/if}
                    </span>
                  </div>
                  {#if option.probability !== null}
                    <div class="ask-bar-track" aria-hidden="true">
                      <div class="ask-bar-fill" style:width={`${Math.max(1, Math.min(100, option.probability * 100))}%`}></div>
                    </div>
                  {/if}
                </li>
              {/each}
            </ol>
          {/if}
          {#if askReading.search}
            <p class="type-caption text-ink-3">{askReading.search.note}</p>
          {/if}
        {:else if askReading?.status === 'unsupported_cards'}
          <p class="type-caption text-ink-2" data-testid="ask-unsupported">
            Unsupported cards here: {askReading.unsupported_cards.join(', ')}. You can still watch the full replay.
          </p>
        {:else if askReading}
          <p class="type-caption text-ink-3" data-testid="ask-note">{askReading.reason}</p>
        {/if}

        <div class="ask-controls">
          <button
            type="button"
            class="btn btn-ghost btn-sm"
            data-testid="ask-prev-decision"
            disabled={prevAskDecision === null || replayStore.busy}
            onclick={() => { if (prevAskDecision !== null) seek(prevAskDecision); }}
          >← Prev spot</button>
          <button
            type="button"
            class="btn btn-secondary btn-sm"
            data-testid="ask-next-decision"
            disabled={nextAskDecision === null || replayStore.busy}
            onclick={() => { if (nextAskDecision !== null) seek(nextAskDecision); }}
          >Next spot →</button>
          {#if askReading?.status === 'ok' && !askReading.trivial}
            {#if (askReading.policy.supports_search ?? selectedAskPolicy?.supports_search) && !askReading.search}
              <button
                type="button"
                class="btn btn-secondary btn-sm"
                data-testid="ask-run-search"
                disabled={askBusy || replayStore.busy}
                onclick={() => { if (index && current) void fetchAsk(index.id, current.key, askPolicy || null, true); }}
              >{askBusy ? 'Searching…' : 'Search (10s)'}</button>
            {/if}
            <button
              type="button"
              class="btn btn-secondary btn-sm"
              data-testid="ask-see-line"
              disabled={lineBusy || replayStore.busy}
              onclick={() => void seeAskLine()}
            >{lineBusy ? 'Playing its line…' : 'See its line'}</button>
          {/if}
          {#if selectedAskPolicy?.supports_search}
            <label class="type-caption ask-toggle">
              <input type="checkbox" bind:checked={askSearch} /> Auto-search (10s)
            </label>
          {/if}
          {#if askPolicies.length > 1}
            <select aria-label="Ask policy" class="ask-policy-select type-caption" bind:value={askPolicy}>
              {#each askPolicies as policy (policy.id)}
                <option value={policy.id}>{shortName(policy.name)}</option>
              {/each}
            </select>
          {/if}
          {#if askReading?.status === 'ok'}
            <label class="type-caption ask-toggle">
              <input type="checkbox" bind:checked={askOverlay} /> Card badges
            </label>
          {/if}
          <span class="ask-links type-caption">
            {#if index?.arena_ask?.source?.url}
              <a class="underline text-ink-2" href={index.arena_ask.source.url} target="_blank" rel="noopener noreferrer">17Lands</a> ·
            {/if}
            <a class="underline text-ink-2" href="/ask">Ask another</a>
          </span>
        </div>
      </section>
    {/if}
    {#if current.description}<p class="type-caption text-ink-2" data-testid="position-description">After · {current.description}</p>{/if}
    {#if momentHere}<p class="type-caption text-ink-2" data-testid="key-moment">Key moment · {momentHere.reason}</p>{/if}
    {@const topOption = decisionOptions.find(opt => opt.isTop) ?? null}
    {@const playedOption = decisionOptions.find(opt => opt.isPlayed) ?? null}
    {@const differsHere = Boolean(topOption && playedOption && topOption.offerId !== playedOption.offerId)}
    {#if differsHere && topOption && playedOption}
      <section class="compare-panel" aria-label="Decision comparison" data-testid="decision-comparison">
        <div class="compare-head">
          <span class="type-label text-ink-2">Played vs {analysisName || 'Manabot'}</span>
          {#if moments.length > 0}
            <span class="compare-nav">
              <button type="button" class="btn btn-ghost btn-sm" disabled={prevMoment === null || replayStore.busy} onclick={() => { if (prevMoment !== null) seek(prevMoment); }}>← Prev</button>
              <button type="button" class="btn btn-ghost btn-sm" disabled={nextMoment === null || replayStore.busy} onclick={() => { if (nextMoment !== null) seek(nextMoment); }}>Next →</button>
            </span>
          {/if}
        </div>
        <ol class="compare-options">
          <li class="top">
            <div class="compare-row">
              <span class="compare-label">{topOption.label}</span>
              <span class="compare-nums type-caption">
                {#if topOption.probability !== null}<span class="text-ink font-medium">{Math.round(topOption.probability * 100)}%</span>{/if}
                {#if topOption.afterScore !== null}<span class="text-ink-3">→ {Math.round(topOption.afterScore * 100)}%</span>{/if}
              </span>
            </div>
            <span class="type-caption text-ink-3">{analysisName || 'Manabot'}’s first choice</span>
          </li>
          <li>
            <div class="compare-row">
              <span class="compare-label">{playedOption.label}</span>
              <span class="compare-nums type-caption">
                {#if playedOption.probability !== null}<span class="text-ink font-medium">{Math.round(playedOption.probability * 100)}%</span>{/if}
                {#if playedOption.afterScore !== null}<span class="text-ink-3">→ {Math.round(playedOption.afterScore * 100)}%</span>{/if}
              </span>
            </div>
            <span class="type-caption text-ink-3">Your play</span>
          </li>
        </ol>
      </section>
    {/if}
    {#if canSeeLine || playOnHref}
      <p class="analysis-actions">
        {#if canSeeLine}
          <button class="btn btn-secondary btn-sm" data-testid="see-line" disabled={lineBusy || replayStore.busy} onclick={() => void seeLine('see-line')}>{lineBusy ? 'Playing its line…' : 'See its line'}</button>
        {/if}
        {#if playOnHref}
          <a class="btn btn-secondary btn-sm" data-testid="play-on" href={playOnHref}>Play on from here</a>
        {/if}
      </p>
    {/if}
    {#if !current.decision && current.kind === 'choice'}
      <p class="type-caption text-ink-3">Legal offers not recorded.</p>
    {/if}
    {#if !current.consequences_recorded}<p class="type-caption text-ink-3">Consequences not recorded.</p>{/if}
    {#if current.views_stopped}<p class="type-caption text-ink-3" data-testid="views-stopped">{current.views_stopped}</p>{/if}
  {/if}
{/snippet}

{#snippet bar()}
  {#if canShowReviewSheet}
    <button
      type="button"
      class="btn btn-secondary btn-sm"
      data-testid="toggle-review-sheet"
      bind:this={reviewToggle}
      aria-pressed={reviewSheetOpen}
      onclick={() => (reviewSheetOpen = !reviewSheetOpen)}
    >{reviewSheetOpen ? 'Hide review' : 'Review sheet'}</button>
  {/if}
  <label class="perspective type-caption">
    <span class="sr-only">Perspective</span>
    <select aria-label="Perspective" data-testid="perspective" value={String(perspective)} disabled={locked} onchange={event => setPerspective(event.currentTarget.value)}>
      <option value="chooser">Follow the chooser</option>
      <option value="0">{perspectiveLabel(0, nameOf(0), deckOf(0), seatSwaps.length > 0)}</option>
      <option value="1">{perspectiveLabel(1, nameOf(1), deckOf(1), seatSwaps.length > 0)}</option>
    </select>
  </label>
  {#if current?.can_reveal}
    <label class="type-caption reveal"><input type="checkbox" checked={current.revealed} disabled={locked || replayStore.busy}
      onchange={event => { replayStore.reveal = event.currentTarget.checked; void replayStore.seek(replayStore.selected); }} /> Show both hands</label>
  {/if}
{/snippet}

{#snippet gameSettings()}
      <p class="type-label text-ink-2" data-testid="recording-heading">{sourceLabel}</p>
      <p role="status" class="type-caption text-ink-2" data-testid="recording-status">{status}</p>
      <p class="type-caption text-ink-3" data-testid="replay-perspective">{perspectiveText}</p>
      {#if index?.resumable}<a class="btn btn-secondary btn-sm" data-testid="replay-resume" href={`/?game=${encodeURIComponent(index.id)}`}>Resume this game</a>{/if}
      {#if analyses && analysisChoices && !index?.watch}
        <section class="analysis-menu type-caption" aria-label="Analysis" data-testid="analysis-menu">
          <p class="type-label text-ink-2">Analysis</p>
          {#if analyses.length > 1}
            <label>Shown
              <select aria-label="Shown analysis" value={analysis?.id} onchange={event => (analysisChoice = event.currentTarget.value)}>
                {#each analyses as item, at (item.id)}<option value={item.id}>{at + 1}. {item.policy.name} · {item.status}</option>{/each}
              </select>
            </label>
          {:else if analysis}<p class="text-ink-2">By {analysis.policy.name}</p>{/if}
          {#if analysisChoices.unavailable}<p class="text-ink-3">{analysisChoices.unavailable}</p>
          {:else if analysisChoices.policies.length}
            <div class="analyse-with">
              <select aria-label="Policy to analyse with" bind:value={analyseWith} disabled={analyses.some(item => item.status === 'running')}>
                {#each analysisChoices.policies as policy (policy.sha256)}<option value={policy.sha256}>{policy.name}</option>{/each}
              </select>
              <button class="btn btn-secondary btn-sm" data-testid="analyse-with" disabled={!analyseWith || analyses.some(item => item.status === 'running')}
                onclick={() => void analyse(analyseWith)}>{analysis?.status === 'stopped' && analysis.policy.id === analyseWith ? 'Analyse again' : 'Analyse with…'}</button>
            </div>
          {/if}
        </section>
      {/if}
      {#if played && index}
        <section class="numbers type-caption" aria-label="This game in numbers" data-testid="game-numbers">
          <p class="type-label text-ink-2">This game</p>
          <p class="text-ink-2">{[numbers ? `${numbers.turns} ${numbers.turns === 1 ? 'turn' : 'turns'}` : null, playOrDraw(heroSeat, startingHeroSeat), duration(index.started_at, index.ended_at)].filter(Boolean).join(' · ')}</p>
          {#if numbersRows.length}
            <table>
              <thead><tr><th scope="col"><span class="sr-only">Count</span></th><th scope="col">{seatColumnLabel(numbersFirstSeat, saidOf(numbersFirstSeat), deckOf(numbersFirstSeat), seatSwaps.length > 0)}</th><th scope="col">{seatColumnLabel(otherSeat(numbersFirstSeat), saidOf(otherSeat(numbersFirstSeat)), deckOf(otherSeat(numbersFirstSeat)), seatSwaps.length > 0)}</th></tr></thead>
              <tbody>{#each numbersRows as row (row.label)}<tr><th scope="row">{row.label}</th><td>{row.you}</td><td>{row.opponent}</td></tr>{/each}</tbody>
            </table>
            {#if numbers && !numbers.complete}<p class="text-ink-3">{index.status === 'active' ? 'Counted to the moves so far.' : 'Counted to where the game stopped.'}</p>{/if}
            {#if numbers?.analysis_shown}<p class="text-ink-2" data-testid="analysis-shown-count">Chosen with analysis shown: {numbers.analysis_shown} {numbers.analysis_shown === 1 ? 'decision' : 'decisions'}</p>{/if}
            {#if numbers?.open_hands}<p class="text-ink-2" data-testid="open-hands-count">Played with open hands: {numbers.open_hands} {numbers.open_hands === 1 ? 'decision' : 'decisions'}</p>{/if}
          {:else}<p class="text-ink-3">Counts need the build that recorded this game.</p>{/if}
          {#if analysis && agreed}
            <p data-testid="agreement">Decisions with a choice: {agreed.of} · chose as {analysisName} would: {agreed.same} of {agreed.of}</p>
            {#if arc && analysisScale}<p class="text-ink-2" data-testid="estimate-arc">{analysisName}'s {analysisScoreName} from your seat: {arc.start} at the start · {arc.peak} at its highest · {arc.end} at the end</p>{/if}
          {/if}
        </section>
      {/if}
      {#each [0, 1] as seat (seat)}
        {@const who = identity(seat)}
        {@const runtime = who.runtime ?? who.provenance?.policy}
        <details class="player-status type-caption">
          <summary>Seat {seat + 1} · {nameOf(seat)}</summary>
          <div class="identity" data-testid="player-identity">
            <p>{who.full}</p>
            {#if who.digest}<p>{runtime ? 'Policy ID' : 'SHA-256'}: {who.digest}</p>{/if}
            {#if who.producer}<p>Producer: {who.producer}</p>{/if}
            {#if runtime}
              <p>Runner: {runtime.runner}</p>
              {#each Object.entries(runtime.artifacts) as [role, digest] (role)}<p>{role}: {digest}</p>{/each}
              <p>Config: {JSON.stringify(runtime.config)}</p>
            {/if}
            {#each ['source', 'world', 'model', 'step'] as const as key (key)}
              {@const value = who.provenance?.[key]}
              {#if value != null}<p>{key}: {value}</p>{/if}
            {/each}
          </div>
        </details>
      {/each}
      <button class="btn btn-secondary btn-sm" disabled={locked} onclick={() => { if (replayStore.headUncertain) void replayStore.refreshHead(); else if (index) void replayStore.open(index.id, selectedKey); }}>Refresh saved head</button>
{/snippet}

{#snippet result()}
  {#if ending}
    <div data-testid="game-result-dialog" class="result">
      <p class="type-label text-ink-3">Game over · recorded</p>
      <h2 data-testid="game-result" class="type-display text-display">{ending.headline}</h2>
      <p class="text-ink-2">{ending.how}</p>
      <p class="type-caption text-ink-2">{ending.life}</p>
      <p class="type-caption"><button class="underline" onclick={() => seek(0)}>Review from the start</button> · <a class="underline" href="/">Play</a></p>
    </div>
  {/if}
{/snippet}

{#snippet reviewSidebar()}
  <ReviewSheet
    headline={reviewHeadline}
    subtitle={reviewSubtitle}
    {analysis}
    {analysisName}
    {analysisChoices}
    {agreed}
    {arc}
    scoreLabel={analysisScoreName ? `${analysisName}’s ${analysisScoreName}` : null}
    curve={reviewCurve}
    moments={reviewMoments}
    selectedPosition={replayStore.selected}
    {numbersRows}
    loadDecklists={index?.status === 'completed' ? loadDecklists : undefined}
    youColumnLabel={seatColumnLabel(numbersFirstSeat, saidOf(numbersFirstSeat), deckOf(numbersFirstSeat), seatSwaps.length > 0)}
    opponentColumnLabel={seatColumnLabel(otherSeat(numbersFirstSeat), saidOf(otherSeat(numbersFirstSeat)), deckOf(otherSeat(numbersFirstSeat)), seatSwaps.length > 0)}
    disabled={locked || replayStore.busy}
    onselect={pos => seek(pos)}
    onseeline={canSeeLine ? () => void seeLine('review-see-line') : undefined}
    {lineBusy}
    onanalyse={analyseWith ? () => void analyse(analyseWith) : undefined}
    onclose={closeReviewSheet}
    {shareUrl}
    playAgainHref="/"
  />
{/snippet}

{#snippet bottomEdge(walkInline?: Snippet)}
  {#if index}
    <Transport selected={replayStore.selected} total={positions.length} {marks} playing={replayStore.playing} speed={replayStore.speed} mode={replayMode}
      disabled={locked} producing={replayStore.producing} busy={replayStore.busy} canProduce={index.can_produce && !replayStore.headUncertain} {retrySearch}
      retryBot={!!index.mirror_retry && !retrySearch} line={!stripOpen} center={walkInline} onPrevious={() => seek(replayStore.selected - 1)} onNext={next} onDecision={decision}
      onTogglePlaying={togglePlaying} onScrub={seek} onSpeedChange={speed => (replayStore.speed = speed)} onModeChange={setReplayMode}
      onKeyMoment={!moments.length ? undefined : nextMoment === null ? null : () => seek(nextMoment!)} />
  {/if}
{/snippet}

<h1 class="sr-only">Replay</h1>
{#if index && frame}
  <Board
    {frame}
    {branch}
    yourHand="tucked"
    status={replayStore.busy || atLiveEdge ? status : ''}
    you={{ name: nameOf(pilotAt(viewerSeat)), deck: deckOf(viewerSeat) }}
    opponent={{ name: hosted && index.opponent ? hostedOpponent : nameOf(pilotAt(otherSeat(viewerSeat))), deck: deckOf(otherSeat(viewerSeat)), description: identity(pilotAt(otherSeat(viewerSeat))).description }}
    stops={frame.stops}
    canPassTurn={false}
    {presentation}
    thinking={null}
    choosingSeat={seatChoosing}
    ribbonSeat={seatActing}
    workStarted={null}
    interrupted={false}
    {since}
    heading={branched || !current ? null : positionHeading(current, saidAt, frame.projection.game_over, index?.winner ?? null)}
    {history}
    onjump={locked ? undefined : jump}
    {currentMove}
    cursorSeq={subCursor}
    cursorScope={subScope}
    replayWalk={replayMode === 'animate' && !branched ? {
      walking: walkingBeats,
      stops: transitionStops,
      idleText: current
        ? `Turn ${current.turn ?? frame.projection.turn.turn_number} · ${positionHeading(current, saidAt, frame.projection.game_over, index?.winner ?? null)}`
        : undefined,
      onselect: seq => {
        replayStore.pause();
        walkingBeats = false;
        beatQueue = [];
        subCursor = seq;
        subScope = 'stop';
      },
      onhold: holding => { walkHeld = holding; },
      onreplay: () => {
        replayStore.pause();
        startTransitionWalk();
      },
    } : null}
    stepBoards={transitionBoardsState.boards}
    stepBoardsError={transitionBoardsState.error}
    onclearcursor={clearBeats}
    {evidence}
    moveMarks={marksByMove}
    {shownMoves}
    bottom={bottomEdge}
    strip={index ? { marks, selected: replayStore.selected, open: stripOpen, ontoggle: () => (stripOpen = !stripOpen), onjump: locked ? undefined : seek, scale: analysisScale } : undefined}
    {notices}
    result={ending ? result : undefined}
    menu={{ game: gameSettings }}
    {bar}
    sidebar={canShowReviewSheet && reviewSheetOpen
      ? { content: reviewSidebar, onclose: line ? undefined : closeReviewSheet }
      : undefined}
    brandHref={hosted ? '/' : '/games'}
    showHistoryLink={!hosted}
    historyHref={hosted ? '/' : (page.url.searchParams.get('from')?.startsWith('/games?') ? page.url.searchParams.get('from')! : '/games')}
  />
{:else}
  <main class="mx-auto w-full max-w-[900px] px-4 py-6">
    {#if replayStore.error}<p role="alert">{replayStore.error} <a class="underline" href={hosted ? '/' : '/games'}>{hosted ? 'Back to Play' : 'History'}</a></p>
    {:else}<p role="status">Reading saved recording…</p>{/if}
  </main>
{/if}

<style>
  .notice { padding: 6px 10px; border-radius: var(--radius-sm); border: 1px solid var(--border); background: var(--bg-field); font-size: 14px; }
  .notice.error { border-color: color-mix(in srgb, var(--error) 50%, transparent); background: var(--error-wash); color: var(--error-text); }
  .perspective select { border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--bg-field); padding: 2px 4px; color: var(--text); max-width: 220px; }
  .reveal { display: inline-flex; gap: 4px; align-items: center; color: var(--text-secondary); white-space: nowrap; }
  .result { display: grid; gap: 6px; justify-items: start; }
  .analysis-menu { display: grid; gap: 4px; }
  .analysis-menu select { border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--bg-field); padding: 2px 4px; color: var(--text); max-width: 220px; }
  .analyse-with { display: flex; gap: 6px; align-items: center; }
  .numbers { display: grid; gap: 4px; }
  .analysis-actions, .line-controls { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; }
  .line { display: grid; gap: 6px; }
  .line-moves { display: grid; gap: 1px; max-height: 180px; overflow-y: auto; }
  .line-moves button { text-align: left; padding: 1px 6px; border-radius: var(--radius-sm); width: 100%; }
  .line-moves button.current { background: var(--bg-field); color: var(--text); }
  .numbers table { border-collapse: collapse; font-variant-numeric: tabular-nums; }
  .numbers th, .numbers td { padding: 1px 8px 1px 0; text-align: right; font-weight: 400; }
  .numbers th[scope='row'] { text-align: left; color: var(--text-secondary); }
  .player-status summary { cursor: pointer; }
  .identity { padding: 4px 0 0 12px; overflow-wrap: anywhere; color: var(--text-secondary); }
  .ask-panel {
    display: grid;
    gap: 8px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-strong);
    background: var(--bg-surface);
  }
  .ask-panel-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .ask-win {
    font-variant-numeric: tabular-nums;
    font-size: 12px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: var(--radius-full);
    background: var(--accent-soft);
    color: var(--text);
  }
  .ask-options {
    display: grid;
    gap: 5px;
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .ask-options li {
    display: grid;
    gap: 3px;
    padding: 4px 6px;
    border-radius: var(--radius-sm);
    background: var(--bg-field);
    border: 1px solid var(--border);
  }
  .ask-options li.top {
    border-color: var(--accent);
  }
  .ask-option-row {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 8px;
    font-size: 14px;
  }
  .ask-option-label {
    font-family: var(--font-serif);
    font-weight: 600;
    color: var(--text);
  }
  .ask-option-nums {
    display: inline-flex;
    gap: 6px;
    font-variant-numeric: tabular-nums;
    font-size: 12px;
    white-space: nowrap;
  }
  .ask-prob {
    font-weight: 600;
    color: var(--text);
  }
  .ask-bar-track {
    height: 3px;
    border-radius: var(--radius-full);
    background: var(--bg-muted);
    overflow: hidden;
  }
  .ask-bar-fill {
    height: 100%;
    background: var(--accent);
    border-radius: var(--radius-full);
  }
  .ask-controls {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    align-items: center;
  }
  .ask-policy-select {
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-field);
    padding: 2px 6px;
    color: var(--text);
    max-width: 180px;
  }
  .ask-toggle {
    display: inline-flex;
    gap: 4px;
    align-items: center;
    color: var(--text-secondary);
  }
  .ask-links {
    margin-left: auto;
  }
  .compare-panel {
    display: grid;
    gap: 8px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-surface);
  }
  .compare-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
  }
  .compare-nav {
    display: inline-flex;
    gap: 4px;
  }
  .compare-options {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 6px;
  }
  .compare-options li {
    display: grid;
    gap: 3px;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-field);
  }
  .compare-options li.top {
    border-color: var(--accent);
  }
  .compare-row {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 8px;
  }
  .compare-label {
    font-family: var(--font-serif);
    font-weight: 600;
    font-size: 14px;
    line-height: 20px;
    color: var(--text);
  }
  .compare-nums {
    display: inline-flex;
    gap: 6px;
    white-space: nowrap;
  }
</style>
