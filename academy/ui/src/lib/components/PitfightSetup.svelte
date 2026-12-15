<script lang="ts">
  /**
   * Pitfight setup: one preset Fight, the side the person takes, play or draw,
   * and the bot that takes the other side. The engine owns the presets and
   * checks the person's own build (`/api/pitfight/validate`); the other side's
   * build is never sent to the browser beyond the public preset.
   */
  import { onMount } from 'svelte';
  import { builtinOpponentName } from '$lib/opponent-name';
  import { PITFIGHT_OPPONENTS, type GameStore, type PitfightOpponent } from '$lib/game.svelte';
  import type { PitfightBuild, PitfightBuildKey, PitfightCatalog, PitfightChoice, PitfightScenario, PitfightVerdict } from '$lib/types';

  interface Props {
    setup: GameStore;
    onStart: () => void;
    disabled?: boolean;
  }
  let { setup, onStart, disabled = false }: Props = $props();

  let catalog = $state<PitfightCatalog | null>(null);
  let catalogError = $state<string | null>(null);
  let verdict = $state<PitfightVerdict | null>(null);
  let checking = $state(false);

  onMount(() => {
    let active = true;
    fetch('/api/pitfight/catalog')
      .then(async response => {
        if (!response.ok) throw new Error('The Pitfight presets could not be loaded.');
        const read = await response.json() as PitfightCatalog;
        if (active) catalog = read;
      })
      .catch(error => { if (active) catalogError = error.message; });
    return () => { active = false; };
  });

  const fight = $derived(setup.pitfight as PitfightChoice);
  const scenario = $derived(catalog?.scenarios.find(entry => entry.scenario === fight.scenario) ?? null);
  const preset = $derived<PitfightBuild | null>(scenario?.builds[fight.build] ?? null);
  const hand = $derived(fight.hand ?? preset?.hand ?? []);
  const basics = $derived(fight.basics ?? preset?.basics ?? []);
  const edited = $derived(fight.hand != null || fight.basics != null);

  function choose(next: Partial<PitfightChoice>): void {
    setup.pitfight = { ...fight, ...next };
  }

  function choosePreset(next: { scenario?: PitfightScenario; build?: PitfightBuildKey }): void {
    // Another preset side starts from its own cards.
    setup.pitfight = { scenario: next.scenario ?? fight.scenario, build: next.build ?? fight.build, hand: null, basics: null };
    verdict = null;
  }

  function setCard(kind: 'hand' | 'basics', index: number, name: string): void {
    const cards = [...(kind === 'hand' ? hand : basics)];
    cards[index] = name;
    choose(kind === 'hand' ? { hand: cards, basics: [...basics] } : { hand: [...hand], basics: cards });
  }

  function resetBuild(): void {
    choose({ hand: null, basics: null });
    verdict = null;
  }

  // Each edit is checked by the engine; the newest answer wins.
  let asked = 0;
  $effect(() => {
    if (!edited) return;
    const draft = { scenario: fight.scenario, build: fight.build, hand: [...hand], basics: [...basics] };
    const ask = ++asked;
    checking = true;
    void fetch('/api/pitfight/validate', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(draft) })
      .then(async response => (response.ok ? await response.json() as PitfightVerdict : { valid: false, error: 'The build could not be checked.' }))
      .catch(() => ({ valid: false, error: 'The build could not be checked.' }))
      .then(read => { if (ask === asked) { verdict = read; checking = false; } });
  });

  const invalid = $derived(edited && (checking || verdict?.valid !== true));
  const startLabel = $derived(setup.newGamePending ? 'Preparing battle…' : 'Start battle');
  const sideLine = (build: PitfightBuild): string => build.hand.join(', ');
  const carried = $derived(preset ? [
    preset.treasures ? `${preset.treasures} Treasure${preset.treasures === 1 ? '' : 's'}` : null,
    preset.poison ? `${preset.poison} poison` : null,
    ...preset.upgrades.map(up => `${up.revealed ? 'Upgrade' : 'Face-down Upgrade'} naming ${up.chosen_name}`),
  ].filter(Boolean).join(' · ') : '');
</script>

<section aria-label="Pitfight setup" class="min-w-0 space-y-2.5" data-testid="pitfight-setup">
  {#if catalogError}
    <p role="alert" class="type-caption text-ink-2">{catalogError}</p>
  {:else if !catalog}
    <p role="status" class="type-caption text-ink-2">Loading the Pitfight presets…</p>
  {:else}
    <div class="flex flex-wrap items-end gap-3">
      <div class="flex flex-col gap-1">
        <span class="type-label text-ink-2">Battle</span>
        <div class="inline-flex overflow-hidden rounded border border-line bg-field" role="group" aria-label="Pitfight battle">
          {#each catalog.scenarios as entry, index (entry.scenario)}
            <button type="button" class={`px-2.5 py-1 text-sm ${fight.scenario === entry.scenario ? 'bg-action text-on-action font-medium' : 'text-ink-2 hover:text-ink'} ${index ? 'border-l border-line' : ''}`}
              aria-pressed={fight.scenario === entry.scenario} {disabled}
              onclick={() => choosePreset({ scenario: entry.scenario })}>{entry.label} · Stage {entry.stage}</button>
          {/each}
        </div>
      </div>
      <label class="flex flex-col gap-1">
        <span class="type-label text-ink-2">Opponent</span>
        <select aria-label="Pitfight opponent" class="rounded border border-line bg-panel px-2.5 py-1.5 text-sm" {disabled}
          value={setup.pitfightOpponent} onchange={event => { setup.pitfightOpponent = event.currentTarget.value as PitfightOpponent; }}>
          {#each PITFIGHT_OPPONENTS as opponent}<option value={opponent}>{builtinOpponentName(opponent)}</option>{/each}
        </select>
      </label>
      <div class="flex flex-col gap-1">
        <span class="type-label text-ink-2">Your turn order</span>
        <div class="inline-flex overflow-hidden rounded border border-line bg-field" role="group" aria-label="Your turn order">
          {#each [['play', 'Play first'], ['draw', 'Draw']] as [value, text], index}
            <button type="button" class={`px-2.5 py-1 text-sm ${setup.turnOrder === value ? 'bg-action text-on-action font-medium' : 'text-ink-2 hover:text-ink'} ${index ? 'border-l border-line' : ''}`}
              aria-pressed={setup.turnOrder === value} {disabled}
              onclick={() => { setup.turnOrder = value as 'play' | 'draw'; setup.humanSeat = value === 'draw' ? 1 : 0; }}>{text}</button>
          {/each}
        </div>
      </div>
    </div>

    {#if scenario}
      <fieldset class="grid gap-2 md:grid-cols-2" {disabled}>
        <legend class="type-label px-0.5 text-ink-2">Your build · the bot takes the other</legend>
        {#each (['a', 'b'] as const) as key}
          {@const build = scenario.builds[key]}
          <label class={`build rounded border p-2 ${fight.build === key ? 'border-action bg-panel' : 'border-line bg-field'}`}>
            <span class="flex items-center gap-2">
              <input type="radio" name="pitfight-build" value={key} checked={fight.build === key} onchange={() => choosePreset({ build: key })} />
              <span class="type-label">Build {key.toUpperCase()}</span>
            </span>
            <span class="type-caption block text-ink-2">{sideLine(build)} · {build.basics.join(', ')}</span>
          </label>
        {/each}
      </fieldset>
      {#if carried}<p class="type-caption text-ink-2" data-testid="pitfight-carried">You start with {carried}.</p>{/if}

      <details open={edited}>
        <summary class="cursor-pointer type-caption text-ink-2">Edit your opening hand and basics</summary>
        <div class="mt-2 space-y-2">
          <datalist id="pitfight-pool">{#each catalog.pool as card}<option value={card}></option>{/each}</datalist>
          <div class="flex flex-wrap gap-2">
            {#each hand as card, index (index)}
              <label class="flex flex-col gap-1">
                <span class="type-label text-ink-2">Hand card {index + 1}</span>
                <input class="w-56 rounded border border-line bg-field px-2.5 py-1.5 text-sm" list="pitfight-pool" value={card} {disabled}
                  aria-label={`Hand card ${index + 1}`} onchange={event => setCard('hand', index, event.currentTarget.value.trim())} />
              </label>
            {/each}
          </div>
          <div class="flex flex-wrap gap-2">
            {#each basics as land, index (index)}
              <label class="flex flex-col gap-1">
                <span class="type-label text-ink-2">Basic land {index + 1}</span>
                <select class="rounded border border-line bg-field px-2.5 py-1.5 text-sm" value={land} {disabled}
                  aria-label={`Basic land ${index + 1}`} onchange={event => setCard('basics', index, event.currentTarget.value)}>
                  {#each catalog.basics as basic}<option value={basic}>{basic}</option>{/each}
                </select>
              </label>
            {/each}
          </div>
          {#if preset?.sideboard.length}<p class="type-caption text-ink-3">Your sideboard: {preset.sideboard.join(', ')}. A card appears once across your hand and sideboard.</p>{/if}
          {#if edited}
            <p class="type-caption" role="status" data-testid="pitfight-verdict">
              {#if checking}Checking your build…
              {:else if verdict?.valid}Your build is legal for this battle.
              {:else if verdict}<span class="verdict-error">{verdict.error}</span>{#if verdict.hint}{' '}{verdict.hint}{/if}{/if}
            </p>
            <button type="button" class="btn btn-secondary btn-sm" {disabled} onclick={resetBuild}>Use the preset's cards</button>
          {/if}
        </div>
      </details>
    {/if}

    <div class="flex justify-end">
      <button class="btn btn-primary" data-testid="start-pitfight" disabled={disabled || invalid || !scenario} onclick={onStart}>{startLabel}</button>
    </div>
  {/if}
</section>

<style>
  .build { display: grid; gap: 2px; cursor: pointer; min-width: 0; }
  .verdict-error { color: var(--error-text); }
</style>
