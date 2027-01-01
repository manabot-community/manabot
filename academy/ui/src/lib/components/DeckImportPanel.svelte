<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { DeckFilePayload } from '$lib/game.svelte';
  import { parseDeckCardLine } from '$lib/hosted-games';
  import { saveKeptDeck, type KeptDeck } from '$lib/kept-decks';

  export interface DeckGroupCard {
    count: number;
    name: string;
    supported: boolean;
  }

  export interface DeckInspection {
    admitted: boolean;
    normalized_source: string;
    name: string | null;
    main_count: number;
    sideboard_count: number;
    supported_copies: number;
    total_copies: number;
    unsupported_cards: string[];
    colors: string[];
    mana_curve: { cmc: string; count: number }[];
    groups?: {
      creatures: DeckGroupCard[];
      spells: DeckGroupCard[];
      lands: DeckGroupCard[];
      sideboard: DeckGroupCard[];
    };
    issues: { line: number | null; section: string | null; card_name: string | null; code: string; message: string }[];
    notes: string[];
  }

  interface DeckPreset {
    id: string;
    name: string;
    description: string;
    source: string;
  }

  interface Props {
    label: string;
    initial?: DeckFilePayload | null;
    disabled?: boolean;
    onReady: (deck: DeckFilePayload | null, inspection: DeckInspection | null) => void;
    onSaved?: (decks: KeptDeck[]) => void;
  }

  let { label, initial = null, disabled = false, onReady, onSaved }: Props = $props();

  let urlInput = $state('');
  let fetchingUrl = $state(false);
  let urlNotice = $state<string | null>(null);
  let urlError = $state<string | null>(null);

  const startDeck = untrack(() => initial);
  let deckName = $state(startDeck?.name ?? '');
  let filename = $state(startDeck?.filename ?? 'deck.txt');
  let rawSource = $state(startDeck?.source ?? '');
  let presets = $state<DeckPreset[]>([]);

  let inspecting = $state(false);
  let inspection = $state<DeckInspection | null>(null);
  let inspectError = $state<string | null>(null);
  let savedMessage = $state<string | null>(null);

  let inspectSeq = 0;
  let debounceTimer: ReturnType<typeof setTimeout> | undefined;

  onMount(() => {
    void fetch('/api/deck-presets')
      .then(async response => {
        if (response.ok) presets = (await response.json()).presets;
      })
      .catch(() => { /* Paste, file and URL imports work without presets. */ });
    if (startDeck) inspectSource(startDeck.source);
    return () => {
      clearTimeout(debounceTimer);
      inspectSeq++;
    };
  });

  function loadPreset(preset: DeckPreset): void {
    urlInput = '';
    urlNotice = null;
    urlError = null;
    deckName = preset.name;
    filename = `${preset.id}.txt`;
    rawSource = preset.source;
    inspectSource(rawSource);
  }

  const curveMax = $derived(
    Math.max(1, ...(inspection?.mana_curve.map(bucket => bucket.count) ?? [1])),
  );

  function emitInspection(next: DeckInspection | null): void {
    inspection = next;
    if (next?.admitted) {
      const resolvedName = deckName.trim() || next.name || filename.replace(/\.(txt|dek)$/i, '') || 'Imported deck';
      onReady(
        { source: next.normalized_source, filename, name: resolvedName },
        next,
      );
    } else {
      onReady(null, next);
    }
  }

  function inspectSource(sourceText: string, delay = 0): void {
    clearTimeout(debounceTimer);
    const seq = ++inspectSeq;
    savedMessage = null;
    inspectError = null;
    emitInspection(null);
    inspecting = Boolean(sourceText.trim());
    if (!inspecting) return;
    if (delay) {
      debounceTimer = setTimeout(() => void runInspect(sourceText, seq), delay);
    } else {
      void runInspect(sourceText, seq);
    }
  }

  async function runInspect(sourceText: string, seq: number): Promise<void> {
    try {
      const response = await fetch('/api/decklists/inspect', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          source: sourceText,
          name: deckName.trim() || null,
          filename,
        }),
      });
      const data = await response.json();
      if (seq !== inspectSeq) return;
      if (!response.ok) {
        throw new Error(typeof data.detail === 'string' ? data.detail : 'Could not inspect decklist.');
      }
      const next = data as DeckInspection;
      if (!deckName.trim() && next.name) deckName = next.name;
      emitInspection(next);
    } catch (error) {
      if (seq === inspectSeq) {
        inspectError = error instanceof Error ? error.message : 'Could not inspect decklist.';
      }
    } finally {
      if (seq === inspectSeq) inspecting = false;
    }
  }

  async function fetchUrl(): Promise<void> {
    const trimmed = urlInput.trim();
    if (!trimmed) return;
    fetchingUrl = true;
    urlNotice = null;
    urlError = null;
    savedMessage = null;
    try {
      const response = await fetch('/api/decks/import-url', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ url: trimmed }),
      });
      const data = await response.json();
      if (!response.ok) {
        throw new Error(typeof data.detail === 'string' ? data.detail : 'Could not fetch deck from that link.');
      }
      if (data.status === 'manual_paste_required') {
        urlNotice = data.message;
        return;
      }
      if (data.status === 'ok') {
        clearTimeout(debounceTimer);
        inspectSeq++;
        inspecting = false;
        inspectError = null;
        rawSource = data.source ?? '';
        deckName = data.name ?? '';
        filename = `${data.provider ?? 'deck'}.txt`;
        urlNotice = `Imported from ${data.provider === 'mtggoldfish' ? 'MTGGoldfish' : data.provider === 'archidekt' ? 'Archidekt' : '17Lands'}.`;
        emitInspection(data.inspection as DeckInspection);
      }
    } catch (error) {
      urlError = error instanceof Error ? error.message : 'Could not fetch deck from that link.';
    } finally {
      fetchingUrl = false;
    }
  }

  async function onFileUpload(event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    if (file.size > 65536) {
      inspectError = 'Decklist exceeds the 64 KiB import limit.';
      return;
    }
    try {
      rawSource = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(await file.arrayBuffer());
      filename = file.name;
      const stem = file.name.replace(/\.(txt|dek)$/i, '').trim();
      if (stem && !['deck', 'hero', 'villain'].includes(stem.toLowerCase())) {
        deckName = stem;
      }
      urlNotice = null;
      urlError = null;
      inspectSource(rawSource);
    } catch {
      inspectError = 'Could not read this file as UTF-8 text.';
    }
  }

  function removeUnsupportedLines(): void {
    if (!inspection?.unsupported_cards.length) return;
    const bad = new Set(inspection.unsupported_cards.map(name => name.toLowerCase()));
    const kept = rawSource.split(/\r?\n/).filter(line => {
      const card = parseDeckCardLine(line);
      if (!card) return true;
      const candidate = card.name
        .replace(/\s+\^[^^]*\^\s*$/, '')
        .replace(/\s+\[[^\]]+\]\s*$/, '')
        .replace(/\s+\([A-Za-z0-9]{2,6}\)(?:\s+[A-Za-z0-9★†-]+)?\s*$/, '')
        .replace(/\s+\*(?:F|E|A|Foil|Etched)\*\s*$/i, '')
        .trim()
        .toLowerCase();
      return !bad.has(candidate);
    });
    rawSource = kept.join('\n').trim() + '\n';
    inspectSource(rawSource);
  }

  function saveDeck(): void {
    if (!inspection?.admitted) return;
    const resolvedName = deckName.trim() || inspection.name || filename.replace(/\.(txt|dek)$/i, '') || 'Saved deck';
    const next = saveKeptDeck({
      name: resolvedName,
      filename,
      source: inspection.normalized_source,
    });
    onSaved?.(next);
    savedMessage = `Saved “${resolvedName}” to My decks.`;
  }

  function onNameInput(name: string): void {
    deckName = name;
    savedMessage = null;
    if (inspection?.admitted) emitInspection(inspection);
  }
</script>

<div class="space-y-3" data-testid="deck-import-panel">
  <div class="space-y-1.5">
    <label class="type-label block text-ink-2" for={`url-${label}`}>Import from link (MTGGoldfish, Archidekt, 17Lands, or Moxfield)</label>
    <div class="flex flex-wrap gap-2">
      <input
        id={`url-${label}`}
        type="url"
        class="min-w-0 flex-1 rounded border border-line bg-field px-2.5 py-1.5 text-sm text-ink"
        placeholder="https://www.mtggoldfish.com/deck/… or archidekt.com or 17lands.com"
        bind:value={urlInput}
        {disabled}
        onkeydown={e => { if (e.key === 'Enter') { e.preventDefault(); void fetchUrl(); } }}
      />
      <button type="button" class="btn btn-secondary btn-sm" disabled={disabled || fetchingUrl || !urlInput.trim()} onclick={() => void fetchUrl()}>
        {fetchingUrl ? 'Fetching…' : 'Fetch'}
      </button>
    </div>
    {#if urlNotice}
      <p role="status" class="type-caption text-ink-2" data-testid="import-url-notice">{urlNotice}</p>
    {/if}
    {#if urlError}
      <p role="alert" class="type-caption text-error-text" data-testid="import-url-error">{urlError}</p>
    {/if}
  </div>

  {#if presets.length}
    <div role="group" aria-label={`${label} presets`} class="type-label flex flex-wrap items-center gap-2 text-ink-2">
      <span>Or start from a 60-card preset:</span>
      {#each presets as preset (preset.id)}
        <button
          type="button"
          class="btn-sm cursor-pointer rounded-sm border border-line bg-panel hover:border-action hover:text-ink aria-current:border-action aria-current:text-ink disabled:opacity-50"
          aria-current={rawSource === preset.source}
          title={preset.description}
          disabled={disabled || fetchingUrl}
          onclick={() => loadPreset(preset)}
        >{preset.name}</button>
      {/each}
    </div>
  {/if}

  <div class="grid gap-5 md:grid-cols-[1.15fr_1fr] md:items-start">
    <div class="space-y-1.5">
      <div class="flex flex-wrap items-baseline justify-between gap-2">
        <label class="type-label text-ink-2" for={`text-${label}`}>Or paste decklist (Moxfield, MTG Arena, MTGGoldfish, Archidekt)</label>
        <label class="type-caption cursor-pointer text-ink-2 underline">
          Load .txt / .dek
          <input type="file" accept=".txt,.dek,text/plain" class="sr-only" {disabled} onchange={onFileUpload} />
        </label>
      </div>
      <div class="flex flex-wrap gap-2">
        <input
          type="text"
          aria-label={`${label} name`}
          class="w-full max-w-xs rounded border border-line bg-field px-2.5 py-1 text-sm text-ink"
          placeholder="Deck name (optional)"
          value={deckName}
          {disabled}
          oninput={event => onNameInput(event.currentTarget.value)}
        />
      </div>
      <textarea
        id={`text-${label}`}
        class="w-full rounded border border-line bg-field p-2.5 font-mono text-sm text-ink"
        rows="9"
        placeholder={"4 Opt (DOM) 60\n4 Lightning Bolt\n20 Island\n12 Mountain\n\nSideboard\n2 Negate"}
        bind:value={rawSource}
        {disabled}
        oninput={event => inspectSource(event.currentTarget.value, 240)}
      ></textarea>
    </div>

    <div class="min-w-0 space-y-3 md:border-l md:border-line md:pl-5">
      {#if inspecting}
        <p role="status" class="type-caption text-ink-3">Checking cards against Managym…</p>
      {:else if inspectError}
        <p role="alert" class="type-caption text-error-text">{inspectError}</p>
      {:else if inspection}
        <div class="space-y-3" data-testid="deck-inspection">
          <div class="flex flex-wrap items-baseline justify-between gap-2">
            <p class="text-sm text-ink">
              <span class="font-medium">{inspection.main_count} main</span>{#if inspection.sideboard_count > 0}<span class="text-ink-2"> · {inspection.sideboard_count} side</span>{/if}
              {#if inspection.colors.length > 0}<span class="text-ink-2"> · {inspection.colors.join('')}</span>{/if}
              <span class={inspection.admitted ? 'text-success-text' : 'text-warning-text'}>
                {' · '}{inspection.admitted ? 'Ready to play' : `${inspection.supported_copies} of ${inspection.total_copies} supported`}
              </span>
            </p>
            {#if inspection.admitted}
              <button type="button" class="btn btn-ghost btn-sm" {disabled} onclick={saveDeck}>Save to My decks</button>
            {/if}
          </div>

          {#if inspection.unsupported_cards.length > 0}
            <div class="space-y-1.5 rounded border border-line-strong bg-field p-2.5">
              <p class="type-caption text-ink-2">
                Not yet supported in Managym: <span class="font-medium text-error-text">{inspection.unsupported_cards.join(', ')}</span>
              </p>
              <button type="button" class="btn btn-secondary btn-sm" {disabled} onclick={removeUnsupportedLines}>
                Remove unsupported lines
              </button>
            </div>
          {:else if !inspection.admitted && inspection.issues.length > 0}
            <ul class="space-y-0.5">
              {#each inspection.issues.slice(0, 6) as issue}
                <li class="type-caption text-error-text">{issue.line ? `Line ${issue.line}: ` : ''}{issue.message}</li>
              {/each}
            </ul>
          {/if}

          {#if inspection.mana_curve.some(bucket => bucket.count > 0)}
            <div class="flex items-end gap-2" aria-label="Mana curve">
              {#each inspection.mana_curve as bucket (bucket.cmc)}
                <div class="flex w-7 flex-col items-center gap-0.5">
                  <span class="type-caption text-ink-3">{bucket.count || ''}</span>
                  <div class="flex h-7 w-full items-end bg-panel-muted">
                    <div class="w-full bg-action" style:height={`${Math.round((bucket.count / curveMax) * 100)}%`}></div>
                  </div>
                  <span class="type-caption text-ink-2">{bucket.cmc}</span>
                </div>
              {/each}
            </div>
          {/if}

          {#if inspection.groups}
            {@const groupEntries = [
              ['Creatures', inspection.groups.creatures],
              ['Spells', inspection.groups.spells],
              ['Lands', inspection.groups.lands],
              ['Sideboard', inspection.groups.sideboard],
            ].filter(([, list]) => list.length > 0) as [string, DeckGroupCard[]][]}
            {#if groupEntries.length > 0}
              <div class="max-h-56 space-y-2.5 overflow-y-auto border-t border-line pt-2.5" data-testid="deck-groups">
                {#each groupEntries as [groupTitle, items] (groupTitle)}
                  {@const totalQty = items.reduce((sum, item) => sum + item.count, 0)}
                  <div class="space-y-0.5">
                    <p class="type-label text-ink-3">{groupTitle} ({totalQty})</p>
                    <ul class="space-y-0.5 text-sm">
                      {#each items as item (item.name)}
                        <li class={item.supported ? 'text-ink' : 'text-error-text'}>
                          <span class="text-ink-3">{item.count}</span> {item.name}{#if !item.supported}<span class="type-caption"> · unsupported</span>{/if}
                        </li>
                      {/each}
                    </ul>
                  </div>
                {/each}
              </div>
            {/if}
          {/if}

          {#if inspection.notes.length > 0}
            <p class="type-caption text-ink-3">{inspection.notes.join(' · ')}</p>
          {/if}
          {#if savedMessage}
            <p role="status" class="type-caption text-ink-2">{savedMessage}</p>
          {/if}
        </div>
      {:else}
        <p class="type-caption text-ink-3">
          {presets.length ? 'Choose a preset, paste a list or fetch a link' : 'Paste a list or fetch a link'} to see the mana curve, grouped cards and Managym coverage.
        </p>
      {/if}
    </div>
  </div>
</div>
