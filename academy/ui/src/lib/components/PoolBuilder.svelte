<script lang="ts">
  import { untrack } from 'svelte';
  import { BASIC_COLORS } from '$lib/card-faces.svelte';
  import type { DeckPoolSummary } from '$lib/decks';
  import type { DeckFilePayload } from '$lib/game.svelte';
  import { friendlyColorCode } from '$lib/hosted-games';
  import { loadKeptDecks, reviewedDeckName, saveKeptDeck, type KeptDeck } from '$lib/kept-decks';

  interface PoolCard {
    name: string;
    count: number;
    mana_value: number;
    colors: string[];
    is_land: boolean;
    is_creature: boolean;
  }

  interface Sample {
    name: string;
    colors?: string;
    dropped_copies?: number;
    main: PoolCard[];
    sideboard: PoolCard[];
    source?: string;
  }

  type Row = Omit<PoolCard, 'count'> & { main: number; sideboard: number };
  type Zone = 'main' | 'sideboard';

  interface Props {
    pool: DeckPoolSummary;
    colors: string;
    sealed: boolean;
    active: boolean;
    disabled: boolean;
    onReady: (deck: DeckFilePayload | null) => void;
    onSaved: (decks: KeptDeck[]) => void;
  }

  let { pool, colors, sealed, active, disabled, onReady, onSaved }: Props = $props();
  const heading = $derived(sealed ? 'Build a Sealed deck' : 'Tune a 17Lands pool');
  let sample = $state.raw<Sample | null>(null);
  let rows = $state<Row[]>([]);
  let dealing = $state(true);
  const busy = $derived(disabled || dealing);
  let error = $state(false);
  let saved = $state<boolean | null>(null);

  // GameSetup keys the builder by format and colors. Keep the draft on tab changes.
  $effect(() => {
    if (!active || !dealing) return;
    error = false;
    const controller = new AbortController();
    const query = new URLSearchParams(colors === 'any' ? {} : { colors });
    const endpoint = sealed ? 'sealed' : `sample?${query}`;
    void fetch(`/api/deck-pools/${encodeURIComponent(pool.id)}/${endpoint}`, { signal: controller.signal })
      .then(async response => {
        if (!response.ok) throw new Error();
        const deal: Sample = await response.json();
        if (controller.signal.aborted) return;
        reset(deal);
        sample = deal;
      })
      .catch(() => { if (!controller.signal.aborted) error = true; })
      .finally(() => { if (!controller.signal.aborted) dealing = false; });
    return () => controller.abort();
  });

  function reset(deal: Sample): void {
    const cards = new Map<string, Row>();
    for (const [name, color] of Object.entries(BASIC_COLORS)) {
      cards.set(name, { name, colors: [color], mana_value: 0, is_land: true, is_creature: false, main: 0, sideboard: 0 });
    }
    for (const zone of ['main', 'sideboard'] as const) {
      for (const { count, ...card } of deal[zone]) {
        const row = cards.get(card.name) ?? { ...card, main: 0, sideboard: 0 };
        row[zone] = count;
        cards.set(card.name, row);
      }
    }
    rows = [...cards.values()];
    saved = null;
  }

  function move(row: Row, change: 1 | -1): void {
    row.main += change;
    row.sideboard -= change;
    saved = null;
  }

  function total(cards: Row[], zone: Zone = 'main'): number {
    return cards.reduce((sum, row) => sum + row[zone], 0);
  }

  const basics = $derived(rows.filter(row => Object.hasOwn(BASIC_COLORS, row.name)));
  // Match deck_to_source's name order even after a card changes zones.
  const byName = $derived([...rows].sort((a, b) => a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  const mainCount = $derived(total(rows));
  const sideCount = $derived(total(rows, 'sideboard'));
  const curve = $derived.by(() => {
    const counts = Array<number>(7).fill(0);
    for (const card of rows) {
      if (!card.is_land) counts[Math.min(card.mana_value, 6)] += card.main;
    }
    return counts;
  });
  const byMana = $derived([...byName].sort((a, b) => a.mana_value - b.mana_value));
  const lands = $derived(byMana.filter(row => row.main && row.is_land));
  const groups = $derived([
    { label: 'Creatures', cards: byMana.filter(row => row.main && !row.is_land && row.is_creature) },
    { label: 'Spells', cards: byMana.filter(row => row.main && !row.is_land && !row.is_creature) },
    { label: 'Lands', cards: lands },
  ]);
  const source = $derived.by(() => {
    const lines = byName.filter(row => row.main).map(row => `${row.main} ${row.name}`);
    if (sideCount) {
      lines.push('Sideboard');
      for (const row of byName) if (row.sideboard) lines.push(`${row.sideboard} ${row.name}`);
    }
    return lines.join('\n') + '\n';
  });
  const deck = $derived(!dealing && sample && mainCount === 40
    ? { name: sealed ? sample.name : `Tuned · ${sample.name}`.slice(0, 120), filename: `${pool.id}.txt`, source }
    : null);

  $effect(() => {
    if (!active) return;
    const current = deck;
    untrack(() => onReady(current));
  });

  function save(): void {
    if (!deck) return;
    const [entry] = saveKeptDeck({ ...deck, name: reviewedDeckName(deck) });
    const kept = loadKeptDecks();
    saved = kept.some(item => item.id === entry.id && item.source === entry.source);
    if (saved) onSaved(kept);
  }
</script>

{#snippet cardRow(card: Row, zone: Zone)}
  {@const basic = zone === 'main' && Object.hasOwn(BASIC_COLORS, card.name)}
  {@const destination = zone === 'main' ? (sealed ? 'pool' : 'sideboard') : 'maindeck'}
  <button
    type="button"
    class="flex w-full items-baseline gap-2 py-1 text-left enabled:cursor-pointer enabled:hover:bg-field"
    aria-label={basic ? `${card.main} ${card.name}` : `Move one ${card.name} to ${destination}`}
    title={`${card[zone]} in ${zone === 'main' ? 'maindeck' : 'sideboard'}, ${card.is_land ? 'land' : 'mana value ' + card.mana_value}`}
    disabled={busy || basic}
    onclick={() => move(card, zone === 'main' ? -1 : 1)}
  >
    <span class="type-caption w-5 shrink-0 text-right text-ink-2">{card[zone]}</span>
    <span class="grow font-serif wrap-anywhere">{card.name}</span>
    <span class="type-caption flex items-center gap-1 text-ink-2">
      {#each card.colors as color}
        <span class="inline-flex size-4 items-center justify-center rounded-full"
          style:background={`var(--pip-${color.toLowerCase()})`} style:color="var(--pip-ink)">{color}</span>
      {/each}
      <span class="w-4 text-right">{card.is_land ? '' : card.mana_value}</span>
    </span>
  </button>
{/snippet}

<section hidden={!active} aria-label={heading} class="space-y-4">
  {#if error}
    <p role="alert" class="type-body text-error-text">
      Couldn’t deal this pool.
      {#if !sample}
        <button type="button" class="btn btn-ghost btn-sm" {disabled} onclick={() => dealing = true}>Try again</button>
      {/if}
    </p>
  {:else if !sample}
    <p role="status" class="type-caption text-ink-2">Dealing a 17Lands pool…</p>
  {/if}
  {#if sample}
    {@const original = sample}
    <header class="flex flex-wrap items-center justify-between gap-4 border-t border-line pt-4">
      <div>
        <h3 class="type-title">{heading}</h3>
        {#if sealed}
          <p class="type-caption text-ink-2">Choose 40 cards, including any basic lands.</p>
          {#if sample.dropped_copies}
            <p class="type-caption text-warning-text">{sample.dropped_copies} unsupported {sample.dropped_copies === 1 ? 'copy' : 'copies'} removed.</p>
          {/if}
        {:else}
          <p class="type-caption text-ink-2">{friendlyColorCode(sample.colors ?? '')} · {pool.set_name ?? pool.label}{pool.set_code ? ` (${pool.set_code})` : ''}</p>
        {/if}
      </div>
      <div aria-live="polite">
        <p class="type-heading">Maindeck ({mainCount})</p>
        {#if mainCount !== 40}
          {@const diff = Math.abs(mainCount - 40)}
          <p class="type-caption text-warning-text">{mainCount > 40 ? 'Cut' : 'Add'} {diff} {diff === 1 ? 'card' : 'cards'} to play</p>
        {:else}
          <p class="type-caption text-ink-2">{total(lands)} lands</p>
        {/if}
      </div>
      <table aria-label="Mana curve" class="type-caption text-center">
        <thead class="text-ink-2">
          <tr>
            <th class="type-label pr-2 text-left" scope="col">Mana</th>
            {#each curve as _, i}<th scope="col" class="w-7 font-medium">{i === 6 ? '6+' : i}</th>{/each}
          </tr>
        </thead>
        <tbody>
          <tr>
            <th class="type-label pr-2 text-left text-ink-2" scope="row">Cards</th>
            {#each curve as count}<td class={count ? 'font-medium' : 'text-ink-3'}>{count}</td>{/each}
          </tr>
        </tbody>
      </table>
      <button type="button" class="btn btn-secondary btn-sm" disabled={busy} onclick={() => dealing = true}>
        {dealing ? 'Dealing…' : 'Deal another pool'}
      </button>
    </header>

    <div class="flex flex-wrap items-center justify-between gap-2 border-y border-line py-2" role="group" aria-label="Basic lands">
      {#each basics as land (land.name)}
        <div class="flex items-center">
          <span class="mr-1 font-serif">{land.name}</span>
          <button type="button" class="btn btn-ghost btn-sm disabled:opacity-50" aria-label={`Remove ${land.name}`} disabled={busy || !land.main}
            onclick={() => { land.main--; saved = null; }}>−</button>
          <span class="type-heading w-5 text-center">{land.main}</span>
          <button type="button" class="btn btn-ghost btn-sm" aria-label={`Add ${land.name}`} disabled={busy}
            onclick={() => { land.main++; saved = null; }}>+</button>
        </div>
      {/each}
    </div>

    <div class="grid gap-y-4 sm:grid-cols-2">
      <section class="min-w-0 sm:pr-5" aria-label="Maindeck">
        <h4 class="type-heading pb-2">Maindeck</h4>
        <div class="max-h-80 overflow-y-auto">
          {#if sealed && !mainCount}
            <p class="type-body text-ink-2">Select cards from your pool to add them here.</p>
          {/if}
          {#each groups as group (group.label)}
            {#if group.cards.length}
              <div>
                <h5 class="type-label py-2 text-ink-2">{group.label} ({total(group.cards)})</h5>
                {#each group.cards as card (card.name)}{@render cardRow(card, 'main')}{/each}
              </div>
            {/if}
          {/each}
        </div>
      </section>
      <section class="min-w-0 border-line sm:border-l sm:pl-5" aria-label={sealed ? 'Remaining pool' : 'Sideboard'}>
        <h4 class="type-heading pb-2">{sealed ? 'Remaining pool' : 'Sideboard'} ({sideCount})</h4>
        <div class="max-h-80 overflow-y-auto">
          {#each byMana.filter(card => card.sideboard) as card (card.name)}
            {@render cardRow(card, 'sideboard')}
          {:else}
            <p class="type-caption text-ink-3">No cards in the sideboard.</p>
          {/each}
        </div>
      </section>
    </div>

    <div class="flex flex-wrap items-center gap-2">
      <p class="type-caption mr-auto text-ink-2">Select a card to move one copy. Adjust basic lands above.</p>
      <button type="button" class="btn btn-ghost btn-sm" disabled={busy || (sealed ? !mainCount : source === sample.source)} onclick={() => reset(original)}>{sealed ? 'Clear deck' : 'Reset to 7-win build'}</button>
      <button type="button" class="btn btn-secondary btn-sm" disabled={disabled || !deck} onclick={save} aria-live="polite">
        {saved ? 'Saved to My decks' : 'Save to My decks'}
      </button>
      {#if saved === false}<p class="type-caption text-error-text" role="alert">Couldn’t save in this browser.</p>{/if}
    </div>
  {/if}
</section>
