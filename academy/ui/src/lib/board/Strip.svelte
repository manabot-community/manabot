<script lang="ts">
  /**
   * The game's decisions as one line under the board, drawn while open; its
   * toggle sits in the stop bar's row (`Board`), so a folded strip costs the
   * board no height. Where a chooser's value was recorded it is a point on that
   * chooser's line; turns are ruled and numbered. With an analysis the strip is
   * a chart: taller, a 0–100% axis with gridlines, and hovering names the
   * nearest point (its turn, where it was, its score). As playback moves, the
   * curve and shaded area fill up to the current position with a live tracking
   * dot and current score readout. In a recording the open strip is the
   * recording's one navigable line (`onjump`): a slider over it, so a click,
   * a drag or the arrow keys move to a position. Live play has no past
   * positions to show yet, so its marks only count.
   */
  import { labelledTurns, type StripMark } from './replay';
  import ManaText from './ManaText.svelte';

  interface Props {
    marks: StripMark[];
    selected: number | null;
    onjump?: (at: number) => void;
    /** Why marks cannot be opened, when they cannot. */
    note?: string | null;
    /** With an analysis: the caption, and values are 0–1 scores on a fixed 0–100 axis. */
    scale?: string | null;
    /** Docked under a board that keeps a hand's depth clear: a shorter chart. */
    compact?: boolean;
    /** Close the decisions strip. */
    onclose?: () => void;
  }

  let { marks, selected, onjump, note = null, scale = null, compact = false, onclose }: Props = $props();

  const decisions = $derived(marks.filter(mark => mark.decision));
  const values = $derived(decisions.map(mark => mark.value).filter((value): value is number => value !== null));
  const HEIGHT = $derived(scale !== null ? (compact ? 54 : 74) : values.length ? (compact ? 48 : 58) : 36);
  // An analysis's scores sit on a fixed 0–100 axis. Recorded values keep their
  // own scale: probabilities on [0, 1], signed values on [-1, 1], else their range.
  const range = $derived.by(() => {
    if (scale !== null) return { low: 0, high: 1 };
    if (!values.length) return null;
    const low = Math.min(...values), high = Math.max(...values);
    if (low >= 0 && high <= 1) return { low: 0, high: 1 };
    if (low >= -1 && high <= 1) return { low: -1, high: 1 };
    return { low, high: high === low ? low + 1 : high };
  });
  const hasAxis = $derived(scale !== null || (range !== null && ((range.low === 0 && range.high === 1) || (range.low === -1 && range.high === 1))));
  const axisTicks = $derived.by(() => {
    if (!hasAxis || !range) return [] as { value: number; label: string }[];
    if (range.low === 0 && range.high === 1) {
      return [{ value: 1, label: '100%' }, { value: 0.5, label: '50%' }, { value: 0, label: '0%' }];
    }
    return [{ value: 1, label: '+1' }, { value: 0, label: '0' }, { value: -1, label: '−1' }];
  });
  const midValue = $derived(range ? (range.low + range.high) / 2 : 0);
  const gridValues = $derived(range ? [range.low + (range.high - range.low) * 0.25, range.low + (range.high - range.low) * 0.75] : []);

  const span = $derived(Math.max(1, marks.length - 1));
  const x = (at: number): number => (at / span) * 1000;
  const y = (value: number): number => range ? 5 + (1 - (value - range.low) / (range.high - range.low)) * (HEIGHT - 10) : HEIGHT / 2;

  type SegmentPoint = { at: number; value: number; px: number; py: number };
  const sideGroups = (side: 'you' | 'opponent'): SegmentPoint[][] => {
    const groups: SegmentPoint[][] = [[]];
    for (const mark of marks) {
      if (mark.breakBefore && groups[groups.length - 1].length > 0) groups.push([]);
      if (mark.decision && mark.side === side && mark.value !== null) {
        groups[groups.length - 1].push({ at: mark.at, value: mark.value, px: x(mark.at), py: y(mark.value) });
      }
    }
    return groups.filter(group => group.length > 0);
  };
  const toPoints = (group: SegmentPoint[]): string => group.map(pt => `${pt.px},${pt.py}`).join(' ');
  const toArea = (group: SegmentPoint[], baseY: number): string => {
    if (group.length < 2) return '';
    const first = group[0], last = group[group.length - 1];
    return `${first.px},${baseY} ${toPoints(group)} ${last.px},${baseY}`;
  };

  const yourGroups = $derived(sideGroups('you'));
  const yourSegments = $derived(yourGroups.length ? yourGroups.map(toPoints) : ['']);
  const yourAreas = $derived(range ? yourGroups.map(group => toArea(group, y(midValue))).filter(Boolean) : []);
  const yourPointCount = $derived(decisions.filter(mark => mark.side === 'you' && mark.value !== null).length);
  // Show a single perspective on the chart: only fall back to the opponent's recorded values when the bottom seat has none.
  const theirSegments = $derived(yourGroups.length === 0 ? sideGroups('opponent').map(toPoints) : []);

  const playedX = $derived(selected !== null && marks[selected] ? x(selected) : 1000);

  // Live interpolated reading at the current playback position along the primary curve.
  const activeReading = $derived.by(() => {
    if (selected === null || !marks[selected] || !range) return null;
    const pts = yourGroups.flat();
    if (!pts.length) return null;
    let prev: SegmentPoint | null = null;
    let next: SegmentPoint | null = null;
    for (const pt of pts) {
      if (pt.at <= selected) prev = pt;
      else { next = pt; break; }
    }
    if (!prev && !next) return null;
    let value: number;
    if (prev && next && next.at > prev.at) {
      const t = (selected - prev.at) / (next.at - prev.at);
      value = prev.value + (next.value - prev.value) * t;
    } else {
      value = (prev ?? next)!.value;
    }
    const label = range.low === 0 && range.high === 1
      ? `${Math.round(value * 100)}%`
      : `${value >= 0 ? '+' : ''}${value.toFixed(2)}`;
    return { left: (selected / span) * 100, top: y(value), value, label };
  });

  const turn = $derived(selected !== null ? marks[selected]?.turn ?? null : null);

  // Hover: the valued decision nearest the pointer, named with its score.
  const valued = $derived(decisions.filter(mark => mark.value !== null && (yourGroups.length === 0 || mark.side === 'you')));
  let hover = $state<{ mark: StripMark; left: number } | null>(null);
  function track(event: PointerEvent): void {
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    if (!valued.length || box.width === 0) { hover = null; return; }
    const at = ((event.clientX - box.left) / box.width) * span;
    const mark = valued.reduce((best, item) => Math.abs(item.at - at) < Math.abs(best.at - at) ? item : best);
    hover = { mark, left: (mark.at / span) * 100 };
  }
  const readout = (mark: StripMark): string => scale !== null
    ? `${mark.label} · ${Math.round(mark.value! * 100)}%`
    : `${mark.label} · ${mark.value!.toFixed(2)}`;
</script>

<section class="strip" aria-label="Decisions" data-testid="decision-strip" data-open="true">
  {#if values.length || note || scale !== null || onclose}
    <div class="header">
      {#if values.length || note || scale !== null}
        <p class="caption type-caption text-ink-3" data-testid="strip-caption">{#if scale !== null}{scale}{:else if values.length}Value recorded at {values.length} of {decisions.length} decisions{/if}{#if note}<span class="note">{note}</span>{/if}</p>
      {/if}
      {#if activeReading}
        <span class="current-score type-caption" data-testid="strip-current">{scale !== null ? `Win est. ${activeReading.label}` : `Eval ${activeReading.label}`}</span>
      {/if}
      {#if onclose}
        <button type="button" class="close type-caption" aria-label="Close decisions" title="Close (Esc)" onclick={onclose}>×</button>
      {/if}
    </div>
  {/if}
  <div class="plot" class:chart={hasAxis}>
  {#if hasAxis}
    <div class="axis type-caption text-ink-3" aria-hidden="true" style:height={`${HEIGHT}px`}>
      {#each axisTicks as tick (tick.label)}<span style:top={`${y(tick.value)}px`}>{tick.label}</span>{/each}
    </div>
  {/if}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="lane" class:jumps={!!onjump} onpointermove={track} onpointerleave={() => (hover = null)}>
  <svg class="line" style:height={`${HEIGHT}px`} viewBox={`0 0 1000 ${HEIGHT}`} preserveAspectRatio="none" aria-hidden="true">
    <defs>
      <clipPath id="strip-played-clip">
        <rect x="0" y="0" width={playedX} height={HEIGHT} />
      </clipPath>
    </defs>
    {#if range}
      {#each gridValues as grid (grid)}<line class="grid" x1="0" x2="1000" y1={y(grid)} y2={y(grid)} />{/each}
      <line class="zero" data-testid={scale !== null ? 'strip-midline' : undefined} x1="0" x2="1000" y1={y(midValue)} y2={y(midValue)} />
    {/if}
    {#each marks as mark (mark.key)}
      {#if mark.turnStart}<line class="turn" x1={x(mark.at)} x2={x(mark.at)} y1="0" y2={HEIGHT} />{/if}
      {#if mark.breakBefore}<line class="swap" data-testid="strip-swap" x1={x(mark.at)} x2={x(mark.at)} y1="0" y2={HEIGHT} />{/if}
    {/each}
    {#each theirSegments as seg, idx (idx)}
      <polyline class="value theirs" points={seg} />
    {/each}
    {#each yourSegments as seg, idx (idx)}
      <polyline class="value future" points={seg} data-testid={idx === 0 ? 'strip-value' : undefined} data-points={idx === 0 ? yourPointCount : undefined} />
    {/each}
    <g clip-path="url(#strip-played-clip)">
      {#each yourAreas as area, idx (idx)}
        <polygon class="area" points={area} />
      {/each}
      {#each yourSegments as seg, idx (idx)}
        {#if seg}<polyline class="value played" points={seg} />{/if}
      {/each}
    </g>
    {#if scale !== null}
      {#each valued as mark (mark.key)}<circle class="point" class:theirs={mark.side === 'opponent'} class:past={selected !== null && mark.at <= selected} cx={x(mark.at)} cy={y(mark.value!)} r="1.75" />{/each}
    {/if}
    {#each decisions as mark (mark.key)}
      {#if mark.differs && mark.value !== null}<circle class="differs" cx={x(mark.at)} cy={y(mark.value)} r="2.5"><title>{mark.label} · chose otherwise</title></circle>{/if}
    {/each}
    {#if selected !== null && marks[selected]}<line class="here" x1={x(selected)} x2={x(selected)} y1="0" y2={HEIGHT} />{/if}
    {#if hover}<line class="hover" x1={x(hover.mark.at)} x2={x(hover.mark.at)} y1="0" y2={HEIGHT} />{/if}
  </svg>
  {#if activeReading}
    <span class="active-dot" data-testid="strip-active-dot" style:left={`${activeReading.left}%`} style:top={`${activeReading.top}px`}></span>
  {/if}
  {#if hover}
    <span class="dot" style:left={`${hover.left}%`} style:top={`${y(hover.mark.value!)}px`}></span>
    <p class="readout type-caption" data-testid="strip-readout" class:flip={hover.left > 60} class:low={scale !== null && (hover.mark.value ?? 0) > 0.5} style:left={`${hover.left}%`}><ManaText text={readout(hover.mark)} size={12} /></p>
  {/if}
  {#if onjump && selected !== null}
    <input type="range" class="seek" aria-label="Replay position" min="0" max={Math.max(0, marks.length - 1)} value={selected}
      aria-valuetext={`Position ${selected + 1} of ${marks.length}${turn !== null ? `, turn ${turn}` : ''}`}
      oninput={event => onjump(Number(event.currentTarget.value))} />
  {/if}
  </div>
  </div>
  <div class="turns" class:chart={hasAxis} aria-hidden="true">
    {#each labelledTurns(marks, 0.02) as mark (mark.key)}<span style:left={`${(mark.at / span) * 100}%`}>{mark.turn ?? ''}</span>{/each}
  </div>
</section>

<style>
  .strip { padding: 4px 12px 2px; }
  .header { display: flex; align-items: baseline; gap: 10px; margin: 0 0 2px; }
  .caption { display: flex; flex: 1 1 auto; min-width: 0; gap: 12px; margin: 0; white-space: nowrap; overflow: hidden; }
  .current-score { flex: none; font-variant-numeric: tabular-nums; font-weight: 600; color: var(--info-text, var(--accent)); background: var(--info-wash); padding: 1px 7px; border-radius: var(--radius-sm); }
  .close { flex: none; margin-left: auto; padding: 0 5px; border-radius: var(--radius-sm); color: var(--text-tertiary); font-size: 14px; line-height: 20px; }
  .close:hover, .close:focus-visible { color: var(--text); background: var(--bg-field); }
  .note { margin-left: auto; }
  .lane { position: relative; border-radius: var(--radius-sm); }
  .lane:focus-within { outline: 2px solid var(--accent); outline-offset: 1px; }
  .plot { display: flex; gap: 6px; }
  .plot > .lane { flex: 1; min-width: 0; }
  .axis { position: relative; width: 34px; flex: none; }
  .axis span { position: absolute; right: 0; transform: translateY(-50%); font-variant-numeric: tabular-nums; line-height: 1; }
  .line { display: block; width: 100%; background: var(--bg-field); border: 1px solid var(--border); border-radius: var(--radius-sm); }
  .grid { stroke: var(--border); stroke-width: 1; vector-effect: non-scaling-stroke; opacity: .7; }
  .hover { stroke: var(--border-strong); stroke-width: 1; vector-effect: non-scaling-stroke; }
  .dot { position: absolute; width: 7px; height: 7px; margin: -3.5px 0 0 -3.5px; border-radius: 50%; background: var(--info-text, var(--accent)); pointer-events: none; }
  .active-dot { position: absolute; width: 10px; height: 10px; margin: -5px 0 0 -5px; border-radius: 50%; background: var(--info-text, var(--accent)); border: 2px solid var(--bg-field); pointer-events: none; z-index: 1; }
  /* Inside the plot, on the side away from the point, so it covers neither the caption nor the line. */
  .readout.low { top: auto; bottom: 4px; }
  .readout { position: absolute; top: 4px; transform: translateX(-6px); margin: 0; padding: 2px 8px; white-space: nowrap; pointer-events: none;
    background: var(--bg-surface, var(--bg-field)); color: var(--text); border: 1px solid var(--border-strong); border-radius: var(--radius-sm); z-index: 2; }
  .readout.flip { transform: translateX(calc(-100% + 6px)); }
  .turns.chart { margin-left: 40px; }
  /* The slider is the line's input: invisible, the full lane, a hairline thumb so
     a click lands on the position drawn under it. */
  .seek { position: absolute; inset: 0; width: 100%; height: 100%; margin: 0; opacity: 0; cursor: pointer; }
  .seek::-webkit-slider-thumb { appearance: none; width: 1px; height: 88px; }
  .seek::-moz-range-thumb { width: 1px; height: 88px; border: 0; }
  .turn { stroke: var(--border); stroke-width: 1; vector-effect: non-scaling-stroke; }
  .swap { stroke: var(--accent); stroke-width: 1.25; stroke-dasharray: 2 2; opacity: .8; vector-effect: non-scaling-stroke; }
  .zero { stroke: var(--border-strong); stroke-dasharray: 3 3; vector-effect: non-scaling-stroke; }
  .area { fill: var(--info); opacity: .2; }
  .value { fill: none; stroke: var(--info-text, var(--accent)); stroke-width: 1.5; vector-effect: non-scaling-stroke; }
  .value.future { opacity: .28; }
  .value.played { stroke-width: 2.5; }
  .value.theirs { stroke: var(--text-tertiary); opacity: .35; }
  /* Every read decision is a dot, so one reading alone still shows. */
  .point { fill: var(--info-text, var(--accent)); opacity: .35; }
  .point.past { opacity: 1; }
  .point.theirs { fill: var(--text-tertiary); }
  /* Where you and the policy chose differently: a neutral fact, not a fault. */
  .differs { fill: var(--text-secondary); vector-effect: non-scaling-stroke; }
  .here { stroke: var(--info-text, var(--accent)); stroke-width: 2; vector-effect: non-scaling-stroke; }
  .turns { position: relative; height: 14px; }
  .turns span { position: absolute; transform: translateX(2px); font: 400 12px/16px var(--font-sans); color: var(--text-tertiary); }
</style>
