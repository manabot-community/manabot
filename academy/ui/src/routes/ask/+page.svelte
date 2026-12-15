<script lang="ts">
  /**
   * Ask Manabot: paste a 17Lands game or draft link, fetch its replay, and
   * open it in Academy Replay with Manabot's policy probabilities and win
   * estimate at every supported decision.
   */
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { onMount } from 'svelte';

  interface ExampleGame {
    title: string;
    subtitle: string;
    expansion: string;
    url: string;
  }

  interface DraftGameChoice {
    match_index: number;
    game_index: number;
    label: string;
    url: string;
    won: boolean;
    on_play: boolean;
    total_turns: number | null;
  }

  interface EventPicker {
    draft_id: string;
    event_name: string;
    expansion: string;
    games: DraftGameChoice[];
  }

  let url = $state('');
  let busy = $state(false);
  let status = $state('');
  let error = $state('');
  let examples = $state<ExampleGame[]>([]);
  let eventPicker = $state<EventPicker | null>(null);
  let autoSubmitted = false;

  onMount(async () => {
    try {
      const response = await fetch('/api/ask/examples');
      if (response.ok) {
        const data = (await response.json()) as { examples: ExampleGame[] };
        examples = data.examples;
      }
    } catch {
      /* Examples are optional convenience shortcuts. */
    }
    const preset = page.url.searchParams.get('url');
    if (preset && !autoSubmitted) {
      autoSubmitted = true;
      url = preset;
      void submitUrl(preset);
    }
  });

  async function submitUrl(rawUrl: string, matchIndex?: number, gameIndex?: number): Promise<void> {
    const trimmed = rawUrl.trim();
    if (!trimmed) {
      error = 'Paste a 17Lands game or draft link first.';
      return;
    }
    busy = true;
    error = '';
    status = 'Fetching 17Lands replay and resolving cards…';
    if (matchIndex === undefined) eventPicker = null;
    try {
      const response = await fetch('/api/ask/17lands', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({
          url: trimmed,
          ...(matchIndex !== undefined && gameIndex !== undefined
            ? { match_index: matchIndex, game_index: gameIndex }
            : {}),
        }),
      });
      const payload = await response.json().catch(() => ({}));
      if (!response.ok) {
        const detail = payload.detail;
        throw new Error(
          typeof detail === 'string'
            ? detail
            : detail?.message ?? `Request failed (${response.status})`,
        );
      }
      if (payload.kind === 'event') {
        eventPicker = payload as EventPicker;
        status = '';
        return;
      }
      const traceId = String(payload.id);
      const initial = payload.initial_position ? `&position=${encodeURIComponent(payload.initial_position)}` : '';
      status = 'Opening Academy view…';
      await goto(`/replay?trace=${encodeURIComponent(traceId)}${initial}`);
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason);
      status = '';
    } finally {
      busy = false;
    }
  }

  function onSubmit(event: SubmitEvent): void {
    event.preventDefault();
    void submitUrl(url);
  }
</script>

<svelte:head>
  <title>Ask Manabot · Academy</title>
</svelte:head>

<main class="ask-page mx-auto w-full max-w-[820px] px-4 py-8">
  <header class="ask-header">
    <p class="type-label text-ink-3">17Lands → Academy</p>
    <h1 class="type-display text-display">Ask Manabot</h1>
    <p class="ask-lead text-ink-2">
      Paste any public 17Lands game or draft link. Academy reconstructs the board in Managym and shows what Manabot's policy would play — action probabilities, expected score, and its continuation line.
    </p>
  </header>

  <section class="ask-card" aria-label="17Lands link">
    <form class="ask-form" onsubmit={onSubmit}>
      <label class="type-label text-ink-2" for="seventeenlands-url">17Lands game or draft URL</label>
      <div class="ask-input-row">
        <input
          id="seventeenlands-url"
          data-testid="seventeenlands-url"
          type="text"
          bind:value={url}
          disabled={busy}
          placeholder="https://www.17lands.com/history/<draft_id>/<match>/<game>"
          autocomplete="off"
          spellcheck="false"
        />
        <button type="submit" class="btn btn-primary" data-testid="ask-submit" disabled={busy || !url.trim()}>
          {busy ? 'Loading…' : 'Ask Manabot'}
        </button>
      </div>
      <p class="type-caption text-ink-3">
        Accepts <code>/history/&lt;id&gt;/&lt;match&gt;/&lt;game&gt;</code>, <code>/details/&lt;id&gt;</code>, or <code>/deck/&lt;id&gt;</code> links. Append <code>#turn=5</code> to jump straight to a turn.
      </p>
    </form>

    {#if status}
      <p role="status" class="ask-status type-caption text-ink-2" data-testid="ask-status">{status}</p>
    {/if}
    {#if error}
      <p role="alert" class="ask-error type-caption" data-testid="ask-error">{error}</p>
    {/if}

    {#if eventPicker}
      <div class="event-picker" data-testid="event-picker">
        <p class="type-label text-ink-2">
          {eventPicker.event_name || 'Draft games'}{eventPicker.expansion ? ` · ${eventPicker.expansion}` : ''}
        </p>
        <p class="type-caption text-ink-3">Choose a game from this draft to open in Academy:</p>
        <ul class="game-list">
          {#each eventPicker.games as game (game.url)}
            <li>
              <button
                type="button"
                class="game-row"
                disabled={busy}
                onclick={() => {
                  url = game.url;
                  void submitUrl(game.url, game.match_index, game.game_index);
                }}
              >
                <span class="game-label">{game.label}</span>
                <span class="type-caption text-ink-3">Open →</span>
              </button>
            </li>
          {/each}
        </ul>
      </div>
    {/if}
  </section>

  {#if examples.length}
    <section class="examples" aria-label="Example 17Lands games">
      <p class="type-label text-ink-2">Try a supported 17Lands game</p>
      <div class="example-grid">
        {#each examples as example (example.url)}
          <button
            type="button"
            class="example-card"
            data-testid="example-game"
            disabled={busy}
            onclick={() => {
              url = example.url;
              void submitUrl(example.url);
            }}
          >
            <span class="example-top">
              <span class="example-set type-label">{example.expansion}</span>
              <span class="type-caption text-ink-3">Open in Academy →</span>
            </span>
            <span class="example-title">{example.title}</span>
            <span class="type-caption text-ink-2">{example.subtitle}</span>
          </button>
        {/each}
      </div>
    </section>
  {/if}
</main>

<style>
  .ask-page {
    display: grid;
    gap: 24px;
  }
  .ask-header {
    display: grid;
    gap: 6px;
  }
  .ask-header h1 {
    line-height: 1.1;
  }
  .ask-lead {
    max-width: 64ch;
    line-height: 1.5;
  }
  .ask-card {
    display: grid;
    gap: 14px;
    padding: 20px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-surface);
  }
  .ask-form {
    display: grid;
    gap: 8px;
  }
  .ask-input-row {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .ask-input-row input {
    flex: 1 1 360px;
    min-width: 0;
    padding: 8px 12px;
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    background: var(--bg-field);
    color: var(--text);
    font-size: 14px;
  }
  .ask-input-row input:focus {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .ask-status {
    padding: 8px 10px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg-field);
  }
  .ask-error {
    padding: 8px 10px;
    border-radius: 6px;
    border: 1px solid color-mix(in srgb, var(--error) 50%, transparent);
    background: var(--error-wash, #fdf1f0);
    color: var(--error-text);
  }
  .event-picker {
    display: grid;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }
  .game-list {
    display: grid;
    gap: 6px;
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .game-row {
    width: 100%;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: 8px 12px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg-field);
    color: var(--text);
    text-align: left;
    cursor: pointer;
    transition: border-color 120ms ease, background 120ms ease;
  }
  .game-row:hover:not(:disabled) {
    border-color: var(--border-strong);
    background: var(--bg-muted);
  }
  .examples {
    display: grid;
    gap: 10px;
  }
  .example-grid {
    display: grid;
    gap: 10px;
    grid-template-columns: repeat(auto-fit, minmax(230px, 1fr));
  }
  .example-card {
    display: grid;
    gap: 6px;
    padding: 14px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-surface);
    color: var(--text);
    text-align: left;
    cursor: pointer;
    transition: border-color 120ms ease, background 120ms ease;
  }
  .example-card:hover:not(:disabled) {
    border-color: var(--border-strong);
    background: var(--bg-muted);
  }
  .example-top {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .example-set {
    padding: 2px 6px;
    border-radius: 4px;
    background: var(--accent-soft);
    color: var(--text);
  }
  .example-title {
    font-family: 'Spectral', serif;
    font-size: 16px;
    font-weight: 600;
    line-height: 1.25;
  }
</style>
