import type { ComponentProps } from 'svelte';
import { render } from 'svelte/server';
import { describe, expect, it } from 'vitest';
import { keyMoments, type Analysis } from './analysis';
import type { StripMark } from './board/replay';
import ReviewSheet from './components/ReviewSheet.svelte';
import type { Position } from './recording';
import {
  buildReviewCurve,
  buildReviewMoments,
  formatPhaseStep,
  keyMomentShortcuts,
} from './review-sheet';

const SAMPLE_POSITIONS: Position[] = [
  {
    key: 'choice:0',
    kind: 'choice',
    event: 0,
    turn: 2,
    phase: 'PRECOMBAT_MAIN',
    step: 'PRECOMBAT_MAIN',
    actor: 0,
    automatic: false,
    can_reveal: true,
    label: 'Cast Swamp Stalker',
  },
  {
    key: 'choice:1',
    kind: 'choice',
    event: 1,
    turn: 5,
    phase: 'COMBAT',
    step: 'DECLARE_ATTACKERS',
    actor: 0,
    automatic: false,
    can_reveal: true,
    label: 'Attack with Swamp Stalker',
  },
];

const SAMPLE_ANALYSIS: Analysis = {
  id: 'a1',
  seat: 0,
  policy: {
    id: 'p1',
    name: 'Manabot',
    provider: 'manabot',
    runner: 'torch',
    artifacts: {},
    config: {},
    supports_search: false,
  },
  status: 'complete',
  reason: null,
  total: 2,
  created_at: '2026-12-31T00:00:00Z',
  decisions: [
    {
      event: 0,
      played: 1,
      annotation: { probabilities: [0.8, 0.2], value: 0.02 },
      semantic: 'signed_outcome',
      after: [0.59, 0.44],
    },
    {
      event: 1,
      played: 0,
      annotation: { probabilities: [0.85, 0.15], value: 0.4 },
      semantic: 'signed_outcome',
      after: [0.7, 0.45],
    },
  ],
};

const byEvent = new Map(SAMPLE_ANALYSIS.decisions.map(d => [d.event, d]));
const moments = buildReviewMoments([
  { event: 0, kind: 'differs', reason: 'Differs' },
  { event: 1, kind: 'moved', reason: 'Turning point' },
], [SAMPLE_POSITIONS[0], { ...SAMPLE_POSITIONS[0], kind: 'consequences', key: 'after:0' }, SAMPLE_POSITIONS[1]], byEvent);

describe('key moment shortcuts', () => {
  it('skips intervening positions and stops at the first and last moments', () => {
    expect(keyMomentShortcuts(moments, 0)).toEqual({ '[': null, ']': 2 });
    expect(keyMomentShortcuts(moments, 1)).toEqual({ '[': 0, ']': 2 });
    expect(keyMomentShortcuts(moments, 2)).toEqual({ '[': 0, ']': null });
    expect(keyMomentShortcuts([], 0)).toEqual({ '[': null, ']': null });
  });
});

describe('ReviewSheet', () => {
  function sheet(overrides: Partial<ComponentProps<typeof ReviewSheet>> = {}) {
    return render(ReviewSheet, { props: {
      headline: 'Victory', subtitle: '', analysis: SAMPLE_ANALYSIS, analysisName: 'Manabot',
      analysisChoices: null, agreed: null, arc: null, scoreLabel: null, curve: null,
      moments, selectedPosition: 0, numbersRows: [], youColumnLabel: 'You', opponentColumnLabel: 'Opponent',
      onselect: () => {}, onseeline: () => {}, onclose: () => {}, shareUrl: null, playAgainHref: '/',
      ...overrides,
    } }).body;
  }

  it('offers a continuation only on the selected difference with a line handler', () => {
    const rows = sheet().split('</li>');
    expect(rows[0]).toContain('aria-current="step"');
    expect(rows[0]).toContain('See its line');
    expect(rows[1]).not.toContain('See its line');
    expect(sheet({ selectedPosition: 1 })).not.toContain('See its line');
    expect(sheet({ selectedPosition: 2 })).not.toContain('See its line');
    expect(sheet({ onseeline: undefined })).not.toContain('See its line');
  });

  it('disables the action during a seek or while playing its line', () => {
    expect(sheet({ disabled: true })).toMatch(/<button[^>]*disabled[^>]*>[^<]*See its line/);
    expect(sheet({ lineBusy: true })).toMatch(/<button[^>]*disabled[^>]*>[^<]*Playing its line…/);
  });
});

describe('review-sheet helpers', () => {
  it('formats phase and step identifiers cleanly', () => {
    expect(formatPhaseStep('COMBAT', 'DECLARE_ATTACKERS')).toBe('Declare attackers');
    expect(formatPhaseStep('PRECOMBAT_MAIN', null)).toBe('Main 1');
    expect(formatPhaseStep(null, 'END')).toBe('End step');
  });

  it('enriches key moments with position indices, labels, and deltas', () => {
    const rawMoments = keyMoments(SAMPLE_ANALYSIS);
    const items = buildReviewMoments(rawMoments, SAMPLE_POSITIONS, byEvent);
    expect(items).toHaveLength(1);
    expect(items[0].positionIndex).toBe(0);
    expect(items[0].turn).toBe(2);
    expect(items[0].phaseLabel).toBe('Main 1');
    expect(items[0].playedLabel).toBe('Cast Swamp Stalker');
    expect(items[0].kindLabel).toBe('Differs');
    expect(items[0].deltaPp).toBe(15);
  });

  it('builds curve geometry and clickable moment dots', () => {
    const marks: StripMark[] = [
      { at: 0, key: 'choice:0', turn: 2, turnStart: true, label: 'Cast Swamp Stalker', side: 'you', decision: true, value: 0.44, breakBefore: false },
      { at: 1, key: 'choice:1', turn: 5, turnStart: true, label: 'Attack', side: 'you', decision: true, value: 0.7, breakBefore: false },
    ];
    const items = buildReviewMoments(keyMoments(SAMPLE_ANALYSIS), SAMPLE_POSITIONS, byEvent);
    const curve = buildReviewCurve(marks, 0, items);
    expect(curve).not.toBeNull();
    expect(curve!.dots).toHaveLength(1);
    expect(curve!.cursor?.pct).toBe(44);
  });
});
