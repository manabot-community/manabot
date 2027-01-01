/**
 * Pure view-model helpers for the collapsible Review Sheet (Option B) and the
 * in-board Decision Comparison block.
 *
 * Keeps all framing strictly neutral (`academy/AGENTS.md`): compares what you
 * played beside what the policy favoured on one shared 0–100 scale without
 * grading labels.
 */

import {
  decisionMark,
  firstChoice,
  score,
  type AnalysedDecision,
  type KeyMoment,
} from './analysis';
import { offerText } from './board/prompt';
import type { StripMark } from './board/replay';
import type { Position } from './recording';
import type { ExperienceFrame } from './types';

export interface ReviewMomentItem {
  event: number;
  positionIndex: number;
  turn: number | null;
  phaseLabel: string;
  kind: 'differs' | 'moved';
  kindLabel: string;
  playedLabel: string;
  reason: string;
  yourScore: number | null;
  botScore: number | null;
  deltaPp: number | null;
  sortMagnitude: number;
}

export interface ReviewCurveDot {
  positionIndex: number;
  event: number;
  kind: 'differs' | 'moved';
  x: number;
  y: number;
  score: number;
}

export interface ReviewCurveData {
  width: number;
  height: number;
  midY: number;
  polyline: string;
  area: string;
  cursor: { x: number; y: number; pct: number } | null;
  dots: ReviewCurveDot[];
}

export interface DecisionComparisonOption {
  offerId: number;
  index: number;
  label: string;
  probability: number | null;
  afterScore: number | null;
  isTop: boolean;
  isPlayed: boolean;
}

const STEP_LABELS: Record<string, string> = {
  UNTAP: 'Untap',
  UPKEEP: 'Upkeep',
  DRAW: 'Draw',
  PRECOMBAT_MAIN: 'Main 1',
  BEGIN_COMBAT: 'Combat',
  DECLARE_ATTACKERS: 'Declare attackers',
  DECLARE_BLOCKERS: 'Declare blockers',
  FIRST_STRIKE_DAMAGE: 'Combat damage',
  COMBAT_DAMAGE: 'Combat damage',
  END_COMBAT: 'End of combat',
  POSTCOMBAT_MAIN: 'Main 2',
  END: 'End step',
  CLEANUP: 'Cleanup',
};

const PHASE_LABELS: Record<string, string> = {
  BEGINNING: 'Beginning',
  PRECOMBAT_MAIN: 'Main 1',
  COMBAT: 'Combat',
  POSTCOMBAT_MAIN: 'Main 2',
  ENDING: 'Ending',
};

export function formatPhaseStep(phase: string | null | undefined, step: string | null | undefined): string {
  if (step) {
    const key = step.toUpperCase().replace(/[^A-Z0-9]+/g, '_');
    if (STEP_LABELS[key]) return STEP_LABELS[key];
  }
  if (phase) {
    const key = phase.toUpperCase().replace(/[^A-Z0-9]+/g, '_');
    if (PHASE_LABELS[key]) return PHASE_LABELS[key];
  }
  return step || phase || 'Decision';
}

export function buildReviewMoments(
  moments: readonly KeyMoment[],
  positions: readonly Position[],
  analysed: ReadonlyMap<number, AnalysedDecision>,
): ReviewMomentItem[] {
  const out: ReviewMomentItem[] = [];
  for (const moment of moments) {
    const positionIndex = positions.findIndex(
      position => position.kind === 'choice' && position.event === moment.event,
    );
    if (positionIndex < 0) continue;
    const position = positions[positionIndex];
    const decision = analysed.get(moment.event);
    const mark = decision ? decisionMark(decision) : null;
    const p = decision?.annotation.probabilities ?? null;
    const first = decision ? firstChoice(decision) : null;
    const probGap =
      p && first !== null && decision
        ? Math.max(0, (p[first] ?? 0) - (p[decision.played] ?? 0))
        : 0;
    const yourScore = mark?.yours ?? (decision ? score(decision.annotation.value, decision.semantic) : null);
    const botScore = mark?.its ?? null;
    const deltaPp =
      yourScore !== null && botScore !== null
        ? Math.round((botScore - yourScore) * 100)
        : null;
    const sortMagnitude =
      deltaPp !== null ? Math.abs(deltaPp) / 100 : probGap;

    out.push({
      event: moment.event,
      positionIndex,
      turn: position.turn,
      phaseLabel: formatPhaseStep(position.phase, position.step),
      kind: moment.kind,
      kindLabel: moment.kind === 'differs' ? 'Differs' : 'Turning point',
      playedLabel: position.label?.trim() || 'Choice',
      reason: moment.reason,
      yourScore,
      botScore,
      deltaPp,
      sortMagnitude,
    });
  }
  return out;
}

/** Step in recording order, independent of how the sheet sorts its rows. */
export function keyMomentShortcuts(moments: readonly ReviewMomentItem[], selected: number) {
  return {
    '[': moments.findLast(item => item.positionIndex < selected)?.positionIndex ?? null,
    ']': moments.find(item => item.positionIndex > selected)?.positionIndex ?? null,
  };
}

export function buildReviewCurve(
  marks: readonly StripMark[],
  selected: number,
  moments: readonly ReviewMomentItem[],
  width = 268,
  height = 88,
): ReviewCurveData | null {
  const span = Math.max(1, marks.length - 1);
  const padX = 6;
  const padY = 8;
  const xOf = (at: number): number => padX + (at / span) * (width - padX * 2);
  const yOf = (val: number): number => padY + (1 - Math.max(0, Math.min(1, val))) * (height - padY * 2);

  const pts: { at: number; value: number; x: number; y: number }[] = [];
  for (const mark of marks) {
    if (mark.decision && mark.side === 'you' && mark.value !== null) {
      pts.push({ at: mark.at, value: mark.value, x: xOf(mark.at), y: yOf(mark.value) });
    }
  }
  if (!pts.length) return null;

  const polyline = pts.map(pt => `${pt.x.toFixed(1)},${pt.y.toFixed(1)}`).join(' ');
  const midY = yOf(0.5);
  const area =
    pts.length >= 2
      ? `${pts[0].x.toFixed(1)},${midY.toFixed(1)} ${polyline} ${pts[pts.length - 1].x.toFixed(1)},${midY.toFixed(1)}`
      : '';

  let cursor: ReviewCurveData['cursor'] = null;
  let prev = pts[0];
  let next: (typeof pts)[number] | null = null;
  for (const pt of pts) {
    if (pt.at <= selected) prev = pt;
    else { next = pt; break; }
  }
  if (prev) {
    const val =
      next && next.at > prev.at && selected >= prev.at
        ? prev.value + ((selected - prev.at) / (next.at - prev.at)) * (next.value - prev.value)
        : prev.value;
    cursor = { x: xOf(Math.max(0, Math.min(span, selected))), y: yOf(val), pct: Math.round(val * 100) };
  }

  const byAt = new Map(pts.map(pt => [pt.at, pt.value]));
  const dots: ReviewCurveDot[] = [];
  for (const moment of moments) {
    const val = byAt.get(moment.positionIndex) ?? moment.yourScore;
    if (val === null || val === undefined) continue;
    dots.push({
      positionIndex: moment.positionIndex,
      event: moment.event,
      kind: moment.kind,
      x: xOf(moment.positionIndex),
      y: yOf(val),
      score: val,
    });
  }

  return { width, height, midY, polyline, area, cursor, dots };
}

export function buildDecisionComparison(
  frame: ExperienceFrame,
  decision: AnalysedDecision,
  chosenOfferId: number | null,
  maxItems = 5,
): DecisionComparisonOption[] {
  const probs = decision.annotation.probabilities;
  const topIndex = firstChoice(decision);
  if (!frame.offers.length) return [];

  const all: DecisionComparisonOption[] = frame.offers.map((offer, i) => ({
    offerId: offer.id,
    index: i,
    label: offerText(offer),
    probability: probs && i < probs.length ? probs[i] : null,
    afterScore: i < decision.after.length ? decision.after[i] : null,
    isTop: topIndex === i,
    isPlayed: chosenOfferId !== null ? offer.id === chosenOfferId : decision.played === i,
  }));

  all.sort((a, b) => {
    const pa = a.probability ?? -1;
    const pb = b.probability ?? -1;
    if (pb !== pa) return pb - pa;
    return a.index - b.index;
  });

  const shown = all.slice(0, maxItems);
  const played = all.find(item => item.isPlayed);
  if (played && !shown.some(item => item.offerId === played.offerId)) {
    shown[shown.length - 1] = played;
  }
  return shown;
}
