<script lang="ts">
  import { loadKeptDecks, reviewedDeckName, saveKeptDeck } from '$lib/kept-decks';
  import type { RecordedDeck } from '$lib/recording';

  let { deck }: { deck: RecordedDeck } = $props();
  let copied = $state<boolean | null>(null);
  let saved = $state<boolean | null>(null);

  async function copyList() {
    try {
      await navigator.clipboard.writeText(deck.source);
      copied = true;
    } catch {
      copied = false;
    }
  }

  $effect(() => {
    if (!copied) return;
    const timer = setTimeout(() => { copied = null; }, 1800);
    return () => clearTimeout(timer);
  });

  function saveList() {
    const [entry] = saveKeptDeck({ name: reviewedDeckName(deck), filename: '', source: deck.source });
    saved = loadKeptDecks().some(item => item.id === entry.id && item.source === entry.source);
  }
</script>

<div class="deck">
  <h3 class="type-title">{deck.name}</h3>
  <div class="flex flex-wrap gap-2">
    <button type="button" class="btn btn-secondary btn-sm" onclick={copyList} aria-live="polite">
      {copied ? 'Copied' : 'Copy list'}
    </button>
    <button type="button" class="btn btn-secondary btn-sm" onclick={saveList} aria-live="polite">
      {saved ? 'Saved to My decks' : 'Save to My decks'}
    </button>
  </div>
  {#if copied === false}
    <label class="type-caption text-ink-2">
      Clipboard unavailable. Copy the list here.
      <textarea class="w-full bg-field text-ink" readonly rows="4" value={deck.source} onfocus={event => event.currentTarget.select()}></textarea>
    </label>
  {/if}
  {#if saved === false}
    <p class="type-caption text-ink-2" role="status">Couldn’t save in this browser. Try copying the list.</p>
  {/if}
  {#each ['main', 'sideboard'] as const as section}
    {@const cards = deck[section]}
    {#if cards.length}
      <table>
        <caption class="type-label text-ink-2">
          {section === 'main' ? 'Main deck' : 'Sideboard'} · {cards.reduce((sum, card) => sum + card.count, 0)}
        </caption>
        <tbody>
          {#each cards as card (card.name)}
            <tr>
              <td class="type-caption text-ink-2">{card.count}</td>
              <th scope="row" class="font-serif font-normal">{card.name}</th>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  {/each}
</div>

<style>
  .deck {
    display: grid;
    gap: var(--space-sm);
    margin-top: var(--space-sm);
    overflow-wrap: anywhere;
  }
  table, caption { text-align: left; }
  caption { padding-bottom: var(--space-xs); }
  td {
    width: 3ch;
    white-space: nowrap;
    text-align: right;
    padding-right: var(--space-sm);
    font-variant-numeric: tabular-nums;
  }
</style>
