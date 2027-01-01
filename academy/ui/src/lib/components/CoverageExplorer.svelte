<script lang="ts">
  import { getAbortSignal } from 'svelte';

  interface Coverage {
    total_cards: number;
    sets: { code: string; name: string; cards: number; has_trophies: boolean }[];
  }

  interface SupportedCard {
    name: string;
    mana_value: number;
    colors: string[];
    is_land: boolean;
    is_creature: boolean;
  }

  let { availableSets, onselectset }: {
    availableSets?: string[];
    onselectset?: (setCode: string) => void;
  } = $props();

  let coverage = $state<Coverage>();
  let coverageFailed = $state(false);
  let query = $state('');
  let cards = $state<SupportedCard[]>();
  let searchFailed = $state(false);

  $effect(() => {
    const signal = getAbortSignal();
    void fetch('/api/coverage', { signal }).then(async response => {
      if (!response.ok) throw new Error();
      coverage = await response.json();
    }).catch(() => {
      if (!signal.aborted) coverageFailed = true;
    });
  });

  $effect(() => {
    const q = query.trim();
    cards = undefined;
    searchFailed = false;
    if (!q) return;

    const signal = getAbortSignal();
    const timer = setTimeout(async () => {
      try {
        const response = await fetch(`/api/coverage/cards?${new URLSearchParams({ q })}`, { signal });
        if (!response.ok) throw new Error();
        const data = await response.json();
        if (!signal.aborted) cards = data.cards;
      } catch {
        if (!signal.aborted) searchFailed = true;
      }
    }, 200);
    return () => clearTimeout(timer);
  });
</script>

<div class="mt-4 space-y-4">
  <input
    type="search"
    aria-label="Search supported cards"
    placeholder={coverage
      ? `Search ${coverage.total_cards.toLocaleString('en-US')} supported cards (e.g. Lightning Bolt, Counterspell)...`
      : 'Search supported cards'}
    bind:value={query}
    class="type-body w-full rounded-sm border border-line bg-field px-3 py-2 text-ink placeholder:text-ink-3"
  />

  {#if query.trim()}
    <div aria-live="polite" class="type-body text-ink-2">
      {#if searchFailed}
        <p>Card search is unavailable. Try again shortly.</p>
      {:else if !cards}
        <p>Searching…</p>
      {:else if !cards.length}
        <p>No matching card implemented in Managym yet.</p>
      {:else}
        <ul aria-label="Matching cards" class="grid max-h-56 gap-x-8 overflow-y-auto md:grid-cols-2">
          {#each cards as card (card.name)}
            <li class="flex flex-wrap items-baseline justify-between gap-x-4 pb-1">
              <span class="type-title text-ink">{card.name}</span>
              <span class="type-caption">
                {card.colors.join('') || 'Colorless'} · {card.is_land ? 'Land' : card.is_creature ? 'Creature' : 'Spell'} · MV {card.mana_value}
              </span>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}

  <div class="border-t border-line pt-4">
    {#if coverage}
      <p class="type-caption mb-2 text-ink-2">
        <span class="type-heading text-ink">{coverage.sets.length} Limited sets</span>
        {#if onselectset && availableSets?.length} · Choose a 17Lands set to play.{/if}
      </p>
      <ul class="grid gap-x-8 md:grid-cols-2">
        {#each coverage.sets as set (set.code)}
          {@const playable = set.has_trophies && (!availableSets || availableSets.includes(set.code))}
          {#snippet entry()}
            <span class="type-label w-8 shrink-0 text-ink-3">{set.code}</span>
            <span class="type-body min-w-0 flex-1 wrap-anywhere">{set.name}</span>
            {#if playable}
              <span class="type-label text-ink-3 group-hover:text-display group-hover:underline">17Lands</span>
            {/if}
            <span class="type-caption text-ink-2">{set.cards} cards</span>
          {/snippet}
          <li>
            {#if playable && onselectset}
              <button
                type="button"
                class="group flex w-full cursor-pointer items-baseline gap-2 rounded-sm px-1 py-1 text-left text-ink hover:bg-action-soft"
                aria-label={`Play ${set.name} (${set.code}) · 17Lands · ${set.cards} cards`}
                onclick={() => onselectset?.(set.code)}
              >
                {@render entry()}
              </button>
            {:else}
              <div class="flex min-h-8 items-baseline gap-2 px-1 py-1 text-ink-2">
                {@render entry()}
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {:else}
      <p class="type-caption text-ink-2">{coverageFailed ? 'Set coverage is unavailable.' : 'Loading supported sets…'}</p>
    {/if}
  </div>
</div>
