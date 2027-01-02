<script lang="ts">
  import ManaText from '$lib/board/ManaText.svelte';
  import { analysisStatus, type Analysis, type AnalysisChoices } from '$lib/analysis';
  import type { NumbersRow } from '$lib/numbers';
  import type { RecordedDecks } from '$lib/recording';
  import type { ReviewCurveData, ReviewMomentItem } from '$lib/review-sheet';
  import ReviewDeck from './ReviewDeck.svelte';

  interface Props {
    headline: string;
    subtitle: string;
    analysis: Analysis | null;
    analysisName: string;
    analysisChoices: AnalysisChoices | null;
    agreed: { same: number; of: number } | null;
    arc: { start: string; peak: string; end: string } | null;
    scoreLabel: string | null;
    curve: ReviewCurveData | null;
    moments: readonly ReviewMomentItem[];
    selectedPosition: number;
    numbersRows: readonly NumbersRow[];
    loadDecklists?: () => Promise<RecordedDecks>;
    youColumnLabel: string;
    opponentColumnLabel: string;
    disabled?: boolean;
    onselect: (positionIndex: number) => void;
    onseeline?: () => void;
    lineBusy?: boolean;
    onanalyse?: () => void;
    onclose: () => void;
    shareUrl: string | null;
    playAgainHref: string;
  }

  let {
    headline,
    subtitle,
    analysis,
    analysisName,
    analysisChoices,
    agreed,
    arc,
    scoreLabel,
    curve,
    moments,
    selectedPosition,
    numbersRows,
    loadDecklists,
    youColumnLabel,
    opponentColumnLabel,
    disabled = false,
    onselect,
    onseeline,
    lineBusy = false,
    onanalyse,
    onclose,
    shareUrl,
    playAgainHref,
  }: Props = $props();

  let sortBy = $state<'turn' | 'diff'>('turn');
  let decklists = $state.raw<Promise<RecordedDecks> | null>(null);
  let deckTab = $state(0);
  const deckLabels = ['Yours', 'Manabot’s'];

  function fetchDecklists() {
    if (loadDecklists) decklists = loadDecklists();
  }

  function onDeckKey(event: KeyboardEvent & { currentTarget: HTMLButtonElement }) {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    deckTab = event.key === 'Home' ? 0 : event.key === 'End' ? 1 : 1 - deckTab;
    event.currentTarget.parentElement?.querySelectorAll('button')[deckTab].focus();
  }

  let copyResult = $state<{ url: string; copied: boolean } | null>(null);

  async function copyLink(): Promise<void> {
    const url = shareUrl;
    if (!url) return;
    try {
      await navigator.clipboard.writeText(url);
      copyResult = { url, copied: true };
    } catch {
      copyResult = { url, copied: false };
    }
  }

  $effect(() => {
    if (!copyResult) return;
    if (copyResult.url !== shareUrl) {
      copyResult = null;
      return;
    }
    if (!copyResult.copied) return;
    const timer = setTimeout(() => { copyResult = null; }, 1800);
    return () => clearTimeout(timer);
  });

  const sortedMoments = $derived(
    sortBy === 'diff'
      ? [...moments].sort((a, b) => b.sortMagnitude - a.sortMagnitude || a.positionIndex - b.positionIndex)
      : [...moments],
  );
  const statusText = $derived(analysis ? analysisStatus(analysis) : null);
  const agreementPct = $derived(
    agreed && agreed.of > 0 ? Math.round((agreed.same / agreed.of) * 100) : null,
  );
</script>

<section class="review-sheet" aria-label="Post-game review" data-testid="review-sheet">
  <div class="sheet-block head">
    <div class="head-row">
      <h2 class="type-title text-ink">{headline}</h2>
      <div class="flex items-center">
        {#if shareUrl}
          <button type="button" class="btn btn-ghost btn-sm" {disabled} onclick={copyLink} aria-live="polite">{copyResult?.copied ? 'Copied' : 'Copy link'}</button>
        {/if}
        <button type="button" class="btn btn-ghost btn-sm" onclick={onclose} title="Hide review sheet">Hide</button>
      </div>
    </div>
    {#if copyResult && !copyResult.copied}
      <p class="type-caption text-ink-2" role="status">Clipboard unavailable. Copy this <a class="underline" href={copyResult.url}>review link</a>.</p>
    {/if}
    {#if subtitle}
      <p class="type-caption text-ink-2">{subtitle}</p>
    {/if}

    {#if statusText}
      <p class="type-caption text-ink-2" role="status">{statusText}</p>
    {/if}

    {#if analysis && agreed && agreed.of > 0}
      <p class="type-caption text-ink-2" data-testid="review-agreement">
        Chose as {analysisName} would: <span class="text-ink font-medium">{agreed.same} of {agreed.of}</span>{#if agreementPct !== null}{' '}({agreementPct}%){/if}
      </p>
      {#if arc && scoreLabel}
        <p class="type-caption text-ink-3">
          {scoreLabel}: {arc.start}% → {arc.peak}% peak → {arc.end}%
        </p>
      {/if}
    {:else if !analysis && analysisChoices?.policies.length && onanalyse}
      <button type="button" class="btn btn-secondary btn-sm" {disabled} onclick={onanalyse}>
        Analyse with {analysisChoices.policies[0].name}
      </button>
    {:else if !analysis && analysisChoices?.unavailable}
      <p class="type-caption text-ink-3">{analysisChoices.unavailable}</p>
    {/if}

    {#if curve}
      <div class="curve-wrap">
        <svg
          class="curve-svg"
          viewBox={`0 0 ${curve.width} ${curve.height}`}
          aria-label="Win estimate across decisions"
        >
          <line x1="0" x2={curve.width} y1={curve.midY} y2={curve.midY} class="curve-mid" />
          {#if curve.area}
            <polygon points={curve.area} class="curve-area" />
          {/if}
          <polyline points={curve.polyline} class="curve-line" />
          {#each curve.dots as dot (dot.event)}
            <circle
              cx={dot.x}
              cy={dot.y}
              r={dot.positionIndex === selectedPosition ? 4.5 : 3.2}
              class="curve-dot"
              class:active={dot.positionIndex === selectedPosition}
              class:differs={dot.kind === 'differs'}
              role="button"
              tabindex="0"
              aria-label={`Jump to key moment (${Math.round(dot.score * 100)}%)`}
              onclick={() => { if (!disabled) onselect(dot.positionIndex); }}
              onkeydown={e => { if (!disabled && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); onselect(dot.positionIndex); } }}
            />
          {/each}
          {#if curve.cursor}
            <line x1={curve.cursor.x} x2={curve.cursor.x} y1="4" y2={curve.height - 4} class="curve-cursor-line" />
          {/if}
        </svg>
        {#if curve.cursor}
          <div class="curve-legend type-caption text-ink-3">
            <span>Current spot: {curve.cursor.pct}%</span>
            <span>50% even</span>
          </div>
        {/if}
      </div>
    {/if}
  </div>

  <div class="sheet-block moments-block">
    <div class="section-head">
      <span class="type-label text-ink-2">Key moments{#if moments.length}{' '}({moments.length}){/if}</span>
      {#if moments.length > 1}
        <div class="sort-toggle" role="group" aria-label="Sort key moments">
          <button type="button" class:active={sortBy === 'turn'} onclick={() => (sortBy = 'turn')}>Turn</button>
          <button type="button" class:active={sortBy === 'diff'} onclick={() => (sortBy = 'diff')}>Largest</button>
        </div>
      {/if}
    </div>

    {#if sortedMoments.length > 0}
      <ul class="moment-list" data-testid="review-moments-list">
        {#each sortedMoments as item (item.event)}
          {@const active = item.positionIndex === selectedPosition}
          <li>
            <button
              type="button"
              class="moment-btn"
              class:active
              aria-current={active ? 'step' : undefined}
              data-testid="review-moment-item"
              {disabled}
              onclick={() => onselect(item.positionIndex)}
            >
              <div class="moment-meta type-caption">
                <span>{item.turn !== null ? `Turn ${item.turn}` : 'Opening'} · {item.phaseLabel}</span>
                <span class="moment-kind">{item.kindLabel}</span>
              </div>
              <div class="moment-move" title={item.playedLabel}><ManaText text={item.playedLabel} size={13} /></div>
              <div class="moment-note type-caption">
                {#if item.yourScore !== null && item.botScore !== null && item.kind === 'differs'}
                  <span>{Math.round(item.yourScore * 100)}% → {Math.round(item.botScore * 100)}%</span>
                  {#if item.deltaPp !== null && item.deltaPp !== 0}
                    <span class="delta">{item.deltaPp > 0 ? `+${item.deltaPp}` : item.deltaPp} pp</span>
                  {/if}
                {:else}
                  <span>{item.reason}</span>
                {/if}
              </div>
            </button>
            {#if active && item.kind === 'differs' && onseeline}
              <button
                type="button"
                class="btn btn-ghost btn-sm"
                data-testid="review-see-line"
                disabled={disabled || lineBusy}
                onclick={onseeline}
              >{lineBusy ? 'Playing its line…' : 'See its line'}</button>
            {/if}
          </li>
        {/each}
      </ul>
    {:else if analysis?.status === 'running'}
      <p class="type-caption text-ink-3">Finding key decisions…</p>
    {:else if analysis?.status === 'complete'}
      <p class="type-caption text-ink-3">No large differences or swings found — your choices tracked {analysisName} closely.</p>
    {:else}
      <p class="type-caption text-ink-3">Key moments appear once analysis completes.</p>
    {/if}
  </div>

  {#if numbersRows.length > 0}
    <div class="sheet-block">
      <p class="type-label text-ink-2">This game</p>
      <table class="nums type-caption">
        <thead>
          <tr>
            <th scope="col"><span class="sr-only">Count</span></th>
            <th scope="col">{youColumnLabel}</th>
            <th scope="col">{opponentColumnLabel}</th>
          </tr>
        </thead>
        <tbody>
          {#each numbersRows as row (row.label)}
            <tr>
              <th scope="row">{row.label}</th>
              <td>{row.you}</td>
              <td>{row.opponent}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}

  {#if loadDecklists}
    <details class="sheet-block" ontoggle={event => {
      if (event.currentTarget.open && !decklists) fetchDecklists();
    }}>
      <summary class="type-label text-ink-2 cursor-pointer">Decklists</summary>
      {#if decklists}
        {#await decklists}
          <p class="type-caption text-ink-3" role="status">Loading decklists…</p>
        {:then decks}
          <div class="sort-toggle" role="tablist" aria-label="Decklists">
            {#each deckLabels as label, tab}
              <button
                type="button"
                role="tab"
                id={`deck-tab-${tab}`}
                class:active={deckTab === tab}
                aria-selected={deckTab === tab}
                aria-controls="review-deck"
                tabindex={deckTab === tab ? 0 : -1}
                onclick={() => deckTab = tab}
                onkeydown={onDeckKey}
              >{label}</button>
            {/each}
          </div>
          <div id="review-deck" role="tabpanel" aria-labelledby={`deck-tab-${deckTab}`}>
            {#key decks[deckTab]}
              <ReviewDeck deck={decks[deckTab]} />
            {/key}
          </div>
        {:catch}
          <p class="type-caption text-ink-2" role="status">Couldn’t load decklists.
            <button type="button" class="underline cursor-pointer" onclick={fetchDecklists}>Try again</button>
          </p>
        {/await}
      {/if}
    </details>
  {/if}

  <div class="sheet-block foot">
    <a class="btn btn-secondary btn-sm" href={playAgainHref}>New game</a>
  </div>
</section>

<style>
  .review-sheet {
    display: flex;
    flex-direction: column;
    overflow-y: auto;
    min-height: 0;
    background: var(--bg-surface);
  }
  .sheet-block {
    padding: 12px 14px;
    border-bottom: 1px solid var(--border);
    display: grid;
    gap: 6px;
  }
  .sheet-block:last-child { border-bottom: 0; }
  .head-row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
  }
  .curve-wrap {
    margin-top: 4px;
    display: grid;
    gap: 4px;
  }
  .curve-svg {
    width: 100%;
    height: 84px;
    display: block;
    overflow: visible;
  }
  .curve-mid {
    stroke: var(--border);
    stroke-dasharray: 3 3;
    stroke-width: 1;
  }
  .curve-area {
    fill: var(--accent);
    fill-opacity: 0.08;
  }
  .curve-line {
    fill: none;
    stroke: var(--accent);
    stroke-width: 1.75;
  }
  .curve-cursor-line {
    stroke: var(--border-strong);
    stroke-width: 1;
  }
  .curve-dot {
    fill: var(--bg-field);
    stroke: var(--accent);
    stroke-width: 1.75;
    cursor: pointer;
  }
  .curve-dot.differs { fill: var(--accent); }
  .curve-dot.active { fill: var(--accent); stroke-width: 2.25; }
  .curve-legend {
    display: flex;
    justify-content: space-between;
  }
  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .sort-toggle {
    display: inline-flex;
    gap: 8px;
  }
  .sort-toggle button {
    font-size: 12px;
    line-height: 16px;
    color: var(--text-tertiary);
    border-bottom: 1.5px solid transparent;
    padding-bottom: 1px;
    cursor: pointer;
  }
  .sort-toggle button.active {
    color: var(--text);
    border-bottom-color: var(--accent);
    font-weight: 500;
  }
  .moment-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 4px;
  }
  .moment-btn {
    width: 100%;
    text-align: left;
    padding: 7px 9px;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    background: transparent;
    color: var(--text);
    cursor: pointer;
    display: grid;
    gap: 2px;
  }
  .moment-btn:hover { background: var(--accent-soft); }
  .moment-btn.active {
    background: var(--bg-field);
    border-color: var(--accent);
  }
  .moment-meta {
    display: flex;
    justify-content: space-between;
    gap: 6px;
    color: var(--text-secondary);
  }
  .moment-kind { color: var(--text-tertiary); }
  .moment-move {
    font-family: var(--font-serif);
    font-weight: 600;
    font-size: 14px;
    line-height: 20px;
    color: var(--text);
  }
  .moment-note {
    display: flex;
    gap: 6px;
    color: var(--text-secondary);
  }
  .delta {
    color: var(--info-text);
    font-weight: 500;
  }
  .nums {
    width: 100%;
    border-collapse: collapse;
  }
  .nums th, .nums td {
    padding: 2px 0;
    text-align: right;
    font-weight: 400;
  }
  .nums th[scope='row'] {
    text-align: left;
    color: var(--text-secondary);
  }
  .nums thead th {
    color: var(--text-tertiary);
    border-bottom: 1px solid var(--border);
    padding-bottom: 4px;
  }
  .foot {
    display: flex;
    justify-content: flex-start;
  }
</style>
