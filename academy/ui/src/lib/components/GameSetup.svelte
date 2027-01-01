<script lang="ts">
  import { onMount, tick } from 'svelte';
  import gauntlet from '$packs/constructed-gauntlet.json';
  import { policyChoice, type DeckFilePayload, type GameStore, type PlayerChoice } from '$lib/game.svelte';
  import { DECK_CHOICES, ELEMENTAL_DECK_CHOICES, isPoolDeckChoice, poolKeyWithColors, type DeckChoice, type DeckPoolSummary, type PoolDeckChoice } from '$lib/decks';
  import { isKeptDeckChoice, keptDeckChoice, loadKeptDecks, removeKeptDeck, type KeptDeck } from '$lib/kept-decks';
  import { friendlyBotHighlight, friendlyColorCode, hostedRecordSummary, summarizeDeckSource, type HostedGameEntry } from '$lib/hosted-games';
  import { buildHostedSetupUrl, parseHostedSetup, HOSTED_MODES, WUBRG, type HostedSetup } from '$lib/setup-url';
  import type { OpponentCatalog, TrainedOpponent } from '$lib/types';
  import PoolBuilder from './PoolBuilder.svelte';
  import PlayerPicker from './PlayerPicker.svelte';
  import DeckSelector from './DeckSelector.svelte';
  import CoverageExplorer from './CoverageExplorer.svelte';
  import DeckImport from './DeckImport.svelte';
  import DeckImportPanel, { type DeckInspection } from './DeckImportPanel.svelte';
  import DecklistsSelector from './DecklistsSelector.svelte';
  import PitfightSetup from './PitfightSetup.svelte';

  interface Props {
    setup: GameStore;
    onStart: () => void;
    disabled?: boolean;
    applySmartDefaults?: boolean;
    hosted?: boolean;
    recentGames?: HostedGameEntry[];
    onResume?: (id: string) => void;
    onRemoveRecent?: (id: string) => void;
  }
  let {
    setup,
    onStart,
    disabled = false,
    applySmartDefaults = false,
    hosted = false,
    recentGames = [],
    onResume,
    onRemoveRecent,
  }: Props = $props();

  let trained = $state<TrainedOpponent[]>([]);
  let deckPools = $state<DeckPoolSummary[]>([]);
  let sampleTrace = $state<string | null>(null);
  let keptDecks = $state<KeptDeck[]>([]);
  let catalogError = $state<string | null>(null);
  let extension = $state<string | null | undefined>(undefined);
  let defaultOpponentId = $state<string | null>(null);
  let opponentEdited = false;
  let watchSeat1Edited = false;
  let deckEdited = false;
  let decklistsEdited = false;
  let turnOrderEdited = false;
  let tabEdited = false;
  // What Start sends as `deck_import`, so the policy check admits kept decks too.
  const resolvedImport = $derived(setup.resolveDeckImport());
  const pickerSetup = (humanSeat: 0 | 1): Record<string, unknown> => ({
    human_seat: humanSeat,
    hero_deck: setup.decks.hero,
    villain_deck: setup.decks.villain,
    ...(resolvedImport ? { deck_import: resolvedImport } : {}),
  });

  function resolveCatalogChoice(id: string | null | undefined, list: TrainedOpponent[]): PlayerChoice | null {
    if (!id) return null;
    if (id.startsWith('policy:')) return id as PlayerChoice;
    if (id === 'random' || id === 'passive' || id.startsWith('search-')) return id as PlayerChoice;
    const match = list.find(entry => entry.available && (entry.aliases?.includes(id) || entry.sha256 === id));
    return match ? policyChoice(match.sha256) : null;
  }

  $effect(() => {
    if (!hosted) return;
    const controller = new AbortController();
    void fetch('/api/sample-review', { signal: controller.signal })
      .then(response => response.ok ? response.json() : null)
      .then(sample => { sampleTrace = sample?.trace_id ?? null; })
      .catch(() => { /* The optional example never blocks setup. */ });
    return () => controller.abort();
  });

  onMount(() => {
    let active = true;
    keptDecks = loadKeptDecks();
    const oppFetch = fetch('/api/opponents').then(async response => {
      if (!response.ok) throw new Error('Policies could not be loaded.');
      const catalog: OpponentCatalog = await response.json();
      if (!active) return null;
      trained = catalog.opponents;
      catalogError = catalog.catalog_error;
      extension = catalog.extension;
      defaultOpponentId = catalog.default_opponent ?? null;
      return catalog;
    }).catch(error => {
      if (active) catalogError = error.message;
      return null;
    });

    const poolFetch = fetch('/api/deck-pools').then(async response => {
      if (!response.ok) return [] as DeckPoolSummary[];
      const data = await response.json() as { pools?: DeckPoolSummary[] };
      return data.pools ?? [];
    }).catch(() => [] as DeckPoolSummary[]).then(pools => {
      if (!active) return;
      deckPools = pools;
      if (hosted) applyHostedSetup();
    });

    void Promise.all([oppFetch, poolFetch]).then(([catalog]) => {
      if (!active) return;
      const preferred = resolveCatalogChoice(catalog?.default_opponent, catalog?.opponents ?? []);
      if (hosted) {
        if (preferred) setup.setOpponentChoice(preferred);
        return;
      }
      const heuristic = resolveCatalogChoice('heuristic', catalog?.opponents ?? []);
      if (!opponentEdited && preferred && (applySmartDefaults || setup.opponentChoice === 'random')) {
        setup.setOpponentChoice(preferred);
      }
      if (!watchSeat1Edited && setup.watchPlayerChoice === 'random') {
        const watchSeat1 = heuristic ?? preferred;
        if (watchSeat1) setup.watchPlayerChoice = watchSeat1;
      }
      if (applySmartDefaults && !deckEdited && hasTrophyPool) {
        setup.setHeroDeck('pool:held-out');
        setup.setVillainDeck('pool:held-out');
        const chosen = setup.opponentChoice;
        if (!decklistsEdited && !chosen.startsWith('search-')) setup.setDecklists('closed');
      }
    });

    return () => { active = false; };
  });

  type SetupMode = 'play' | 'watch' | 'pitfight';
  const mode = $derived<SetupMode>(setup.pitfight ? 'pitfight' : setup.watchMode ? 'watch' : 'play');
  function setMode(next: SetupMode): void {
    setup.watchMode = next === 'watch';
    if (next === 'pitfight') {
      setup.pitfight ??= { scenario: 'round1', build: 'a', hand: null, basics: null };
      // A Fight has no random seat: it is played first or from the draw.
      if (setup.turnOrder === 'random') setup.turnOrder = 'play';
    } else {
      setup.pitfight = null;
    }
    if (next !== 'watch') setup.humanSeat = setup.turnOrder === 'draw' ? 1 : 0;
  }

  function swapWatchBots(): void {
    opponentEdited = true;
    watchSeat1Edited = true;
    deckEdited = true;
    const prevOpp = setup.opponentChoice;
    setup.opponentChoice = setup.watchPlayerChoice;
    setup.watchPlayerChoice = prevOpp;
    const prevSearch = setup.searchConfig;
    setup.searchConfig = setup.watchSearchConfig;
    setup.watchSearchConfig = prevSearch;
    const prevHero = setup.decks.hero;
    setup.setHeroDeck(setup.decks.villain);
    setup.setVillainDeck(prevHero);
  }

  function applyPreset(kind: 'trophies' | 'elemental'): void {
    opponentEdited = true;
    deckEdited = true;
    decklistsEdited = true;
    setup.deckImport = null;
    if (kind === 'trophies') {
      setup.setHeroDeck('pool:held-out');
      setup.setVillainDeck('pool:held-out');
      const preferred = resolveCatalogChoice(defaultOpponentId, trained);
      if (preferred && !preferred.startsWith('search-')) setup.setOpponentChoice(preferred);
      else if (setup.opponentChoice.startsWith('search-')) setup.setOpponentChoice('random');
      setup.setDecklists('closed');
    } else {
      setup.setHeroDeck('elemental_ur');
      setup.setVillainDeck('elemental_gw');
      setup.setDecklists('open');
    }
  }

  function legacyDeckLabel(choice: DeckChoice): string | null {
    if (isPoolDeckChoice(choice) || isKeptDeckChoice(choice)) return null;
    if (ELEMENTAL_DECK_CHOICES.some(deck => deck.key === choice)) return null;
    return DECK_CHOICES.find(deck => deck.key === choice)?.label ?? null;
  }

  type HostedTab = HostedSetup['tab'];
  type HostedOpponentMode = 'same_pool' | 'mirror' | 'gauntlet' | 'other_pool' | 'saved' | 'import';

  const gauntletDecks = gauntlet.map(deck => ({
    ...deck,
    name: `${deck.archetype} · ${deck.format}`,
  }));
  let gauntletDeck = $state.raw(gauntletDecks[0]);

  const PIP_META: Record<(typeof WUBRG)[number], { name: string; bg: string }> = {
    W: { name: 'White', bg: 'var(--pip-w)' },
    U: { name: 'Blue', bg: 'var(--pip-u)' },
    B: { name: 'Black', bg: 'var(--pip-b)' },
    R: { name: 'Red', bg: 'var(--pip-r)' },
    G: { name: 'Green', bg: 'var(--pip-g)' },
  };
  const FEATURED_SET_ORDER = ['TLA', 'TDM', 'FIN', 'FDN', 'EOE', 'DFT', 'VOW', 'SPM'];

  let hostedTab = $state<HostedTab>('limited');
  let selectedPoolKey = $state<PoolDeckChoice>('pool:held-out');
  let selectedPips = $state<string[]>([]);
  const selectedColor = $derived(
    selectedPips.length === 0
      ? 'any'
      : WUBRG.filter(c => selectedPips.includes(c)).join(''),
  );
  let opponentMode = $state<HostedOpponentMode>('same_pool');
  let opponentModeEdited = false;
  let opponentPoolKey = $state<PoolDeckChoice>('pool:held-out');
  let selectedSavedHeroId = $state<string>('');
  let selectedSavedVillainId = $state<string>('');
  let heroImportPanel = $state<HTMLDivElement>();
  const builders = ['builder', 'sealed'] as const;
  const building = $derived(hostedTab === 'builder' || hostedTab === 'sealed');
  const sealedPools = $derived(deckPools.filter(pool => pool.sealed_count));
  let builtDecks = $state<Record<typeof builders[number], DeckFilePayload | null>>({ builder: null, sealed: null });
  let heroDraft = $state<DeckFilePayload | null>(null);
  let importedHeroInspection = $state<DeckInspection | null>(null);
  const importedHero = $derived(importedHeroInspection?.admitted ? heroDraft : null);
  let importedVillain = $state<DeckFilePayload | null>(null);

  const defaultPool = $derived(deckPools.find(pool => pool.key === 'pool:held-out') ?? deckPools[0]);

  function setTurnOrder(order: HostedSetup['order']): void {
    setup.turnOrder = order;
    if (order !== 'random') setup.humanSeat = order === 'draw' ? 1 : 0;
  }

  function applyHostedSetup(): void {
    const link = parseHostedSetup(window.location.search, poolsByCode);
    setup.hostedMode = link.mode;
    if (!tabEdited) hostedTab = link.tab;
    if (!turnOrderEdited) setTurnOrder(link.order);
    if (defaultPool) {
      selectedPoolKey = (link.set && poolsByCode.get(link.set)?.key) || defaultPool.key;
      opponentPoolKey = defaultPool.key;
    }
    if (!deckEdited) selectedPips = link.colors;
    if (!opponentModeEdited && link.opponent) {
      opponentModeEdited = true;
      if (link.opponent === 'same_pool' || link.opponent === 'mirror') {
        opponentMode = link.opponent;
      } else if (deckPools.length > 1) {
        opponentMode = 'other_pool';
        opponentPoolKey = poolsByCode.get(link.opponent)!.key;
      }
    }
    if (keptDecks[0] && !selectedSavedHeroId) selectedSavedHeroId = keptDecks[0].id;
    syncHostedSetup();
  }

  const setupUrl = $derived.by(() => {
    if (!hosted || hostedTab !== 'limited' || !selectedPool?.set_code) return null;
    if (opponentMode === 'saved' || opponentMode === 'import' || opponentMode === 'gauntlet') return null;
    const opponent = opponentMode === 'other_pool'
      ? deckPools.find(pool => pool.key === opponentPoolKey)?.set_code
      : opponentMode;
    if (!opponent) return null;
    return buildHostedSetupUrl(window.location.origin, {
      set: selectedPool.set_code,
      defaultSet: defaultPool?.set_code ?? undefined,
      mode: setup.hostedMode ?? 'neural',
      colors: selectedPips,
      opponent,
      order: setup.turnOrder,
      tab: hostedTab,
    });
  });

  let copyResult = $state<{ target: string | KeptDeck; copied: boolean } | null>(null);
  async function copy(target: string | KeptDeck): Promise<void> {
    try {
      await navigator.clipboard.writeText(typeof target === 'string' ? target : target.source);
      copyResult = { target, copied: true };
    } catch {
      copyResult = { target, copied: false };
    }
  }

  $effect(() => {
    if (!copyResult) return;
    const { target } = copyResult;
    if (typeof target === 'string' ? target !== setupUrl : hostedTab !== 'saved') {
      copyResult = null;
      return;
    }
    if (!copyResult.copied && typeof target === 'string') return;
    const timer = setTimeout(() => { copyResult = null; }, 2000);
    return () => clearTimeout(timer);
  });

  let coverageOpen = $state(false);
  let formatPills = $state<HTMLDivElement>();

  async function selectCoverageSet(code: string): Promise<void> {
    const pool = poolsByCode.get(code);
    if (!pool) return;
    selectPool(pool.key, 'limited');
    coverageOpen = false;
    await tick();
    formatPills?.querySelector<HTMLButtonElement>('[aria-checked="true"]')?.focus();
  }

  function syncHostedSetup(): void {
    if (!hosted) return;
    setup.watchMode = false;
    setup.pitfight = null;
    setup.dealMode = 'fresh';
    setup.openHands = false;
    setup.hostedMode ??= 'neural';
    setup.setDecklists('open');

    if (hostedTab === 'sealed' && !selectedPool?.sealed_count && sealedPools.length) {
      selectedPoolKey = sealedPools[0].key;
    }
    const heroPoolWithColor = poolKeyWithColors(selectedPoolKey, selectedColor);
    const nextImport: { hero?: DeckFilePayload; villain?: DeckFilePayload } = {};
    let defaultMode: HostedOpponentMode = 'same_pool';

    if (hostedTab === 'limited') {
      setup.setHeroDeck(heroPoolWithColor);
    } else if (hostedTab === 'import' || hostedTab === 'builder' || hostedTab === 'sealed') {
      const deck = hostedTab === 'import' ? importedHero : builtDecks[hostedTab];
      if (deck && hostedHeroReady) nextImport.hero = deck;
      if (hostedTab === 'import' && importedHeroInspection?.admitted) {
        const count = importedHeroInspection.main_count;
        if (count === 60) defaultMode = 'gauntlet';
        else if (count >= 50) defaultMode = 'mirror';
      }
      setup.setHeroDeck(selectedPoolKey);
    } else {
      const savedHero = keptDecks.find(d => d.id === selectedSavedHeroId) ?? keptDecks[0] ?? null;
      if (savedHero) {
        selectedSavedHeroId = savedHero.id;
        if (summarizeDeckSource(savedHero.source).main === 60) defaultMode = 'gauntlet';
        setup.setHeroDeck(keptDeckChoice(savedHero.id));
      } else {
        setup.setHeroDeck(selectedPoolKey);
      }
    }

    if (!opponentModeEdited) opponentMode = defaultMode;
    if (building && opponentMode !== 'mirror') opponentMode = 'same_pool';
    if (opponentMode === 'mirror') {
      setup.setVillainDeck('mirror');
    } else if (opponentMode === 'other_pool') {
      setup.setVillainDeck(opponentPoolKey);
    } else if (opponentMode === 'saved') {
      const savedVillain = keptDecks.find(d => d.id === selectedSavedVillainId) ?? keptDecks[0] ?? null;
      if (savedVillain) {
        selectedSavedVillainId = savedVillain.id;
        setup.setVillainDeck(keptDeckChoice(savedVillain.id));
      } else {
        setup.setVillainDeck(selectedPoolKey);
      }
    } else {
      setup.setVillainDeck(selectedPoolKey);
      if (opponentMode === 'gauntlet') {
        nextImport.villain = {
          name: gauntletDeck.name,
          filename: `${gauntletDeck.archetype}.txt`,
          source: gauntletDeck.lines.join('\n') + '\n',
        };
      } else if (opponentMode === 'import' && importedVillain) {
        nextImport.villain = importedVillain;
      }
    }

    setup.deckImport = Object.keys(nextImport).length > 0 ? nextImport : null;
  }

  function selectHostedTab(next: HostedTab): void {
    tabEdited = true;
    hostedTab = next;
    syncHostedSetup();
  }

  async function editSavedDeck({ name, filename, source }: KeptDeck): Promise<void> {
    heroDraft = { name, filename, source };
    importedHeroInspection = null;
    selectHostedTab('import');
    await tick();
    heroImportPanel?.querySelector('textarea')?.focus();
  }

  function handleHeroImportReady(deck: DeckFilePayload | null, inspection: DeckInspection | null): void {
    heroDraft = deck;
    importedHeroInspection = inspection;
    syncHostedSetup();
  }

  function handleVillainImportReady(deck: DeckFilePayload | null): void {
    importedVillain = deck;
    syncHostedSetup();
  }

  function handleDeleteSaved(id: string): void {
    keptDecks = removeKeptDeck(id);
    if (selectedSavedHeroId === id) selectedSavedHeroId = keptDecks[0]?.id ?? '';
    if (selectedSavedVillainId === id) selectedSavedVillainId = keptDecks[0]?.id ?? '';
    syncHostedSetup();
  }

  function togglePip(color: string): void {
    deckEdited = true;
    selectedPips = selectedPips.includes(color)
      ? selectedPips.filter(c => c !== color)
      : [...selectedPips, color];
    syncHostedSetup();
  }

  function clearPips(): void {
    deckEdited = true;
    selectedPips = [];
    syncHostedSetup();
  }

  function selectPool(key: PoolDeckChoice, tab: HostedTab = hostedTab): void {
    deckEdited = true;
    selectedPoolKey = key;
    selectedPips = [];
    selectHostedTab(tab);
  }

  function poolOptionLabel(pool: DeckPoolSummary): string {
    const base = pool.set_name && pool.set_code ? `${pool.set_name} (${pool.set_code})` : pool.label;
    const fit = pool.policy_fit === 'trained' ? ' · Trained' : '';
    return `${base} · ${pool.count} trophies${fit}`;
  }
  const hostedBot = $derived(trained[0] ?? null);
  const selectedPool = $derived(deckPools.find(pool => pool.key === selectedPoolKey) ?? deckPools[0] ?? null);
  const poolsByCode = $derived(new Map(deckPools.map(p => [p.set_code ?? '', p])));
  const featuredPools = $derived.by(() => {
    const picked: DeckPoolSummary[] = [];
    for (const code of FEATURED_SET_ORDER) {
      const hit = poolsByCode.get(code);
      if (hit) picked.push(hit);
    }
    return picked.length > 0 ? picked : deckPools.slice(0, 8);
  });
  const extraPools = $derived.by(() => {
    const featuredKeys = new Set(featuredPools.map(p => p.key));
    return deckPools.filter(p => !featuredKeys.has(p.key));
  });
  const matchingTrophyCount = $derived(
    selectedPool
      ? selectedColor === 'any'
        ? selectedPool.count
        : (selectedPool.colors?.[selectedColor] ?? 0)
      : 0,
  );
  const hostedHeroReady = $derived.by(() => {
    switch (hostedTab) {
      case 'limited': return matchingTrophyCount > 0;
      case 'builder': return matchingTrophyCount > 0 && builtDecks.builder !== null;
      case 'sealed': return Boolean(selectedPool?.sealed_count && builtDecks.sealed);
      case 'import': return importedHero !== null;
      case 'saved': return keptDecks.some(d => d.id === selectedSavedHeroId);
    }
  });
  const hostedVillainReady = $derived(
    opponentMode === 'import'
      ? importedVillain !== null
      : opponentMode === 'saved'
        ? keptDecks.some(d => d.id === selectedSavedVillainId)
        : true,
  );
  const searchUnavailable = $derived(setup.hostedMode === 'neural_search' && !hostedBot?.supports_search);
  const hostedCanStart = $derived(!disabled && !searchUnavailable && hostedHeroReady && hostedVillainReady);
  const resumableGame = $derived(recentGames.find(game => game.status === 'active') ?? null);
  const record = $derived(hostedRecordSummary(recentGames));
  function formatResult(game: HostedGameEntry): string {
    if (game.status === 'active') return 'In progress';
    if (game.result === 'won') return 'Victory';
    if (game.result === 'lost') return 'Defeat';
    if (game.result === 'draw') return 'Draw';
    return 'Completed';
  }
  function formatWhen(iso: string): string {
    const ms = Date.now() - Date.parse(iso);
    if (!Number.isFinite(ms) || ms < 60_000) return 'Just now';
    const mins = Math.round(ms / 60_000);
    if (mins < 60) return `${mins}m ago`;
    const hours = Math.round(mins / 60);
    if (hours < 24) return `${hours}h ago`;
    return `${Math.round(hours / 24)}d ago`;
  }
  const hasTrophyPool = $derived(deckPools.some(pool => pool.key === 'pool:held-out'));
  const isPoolSelected = $derived(isPoolDeckChoice(setup.decks.hero) || isPoolDeckChoice(setup.decks.villain));
  const startLabel = $derived(
    setup.newGamePending
      ? 'Preparing game…'
      : setup.watchMode
        ? (isPoolSelected ? 'Deal & Watch' : 'Start watching')
        : (hosted ? (hostedTab === 'limited' ? 'Deal & Play' : 'Start game') : isPoolSelected ? 'Deal & Play' : 'Start game'),
  );
</script>

{#snippet deckField(side: 'hero' | 'villain', label: string, onSelect: (next: DeckChoice) => void)}
  {@const imported = setup.deckImport?.[side]}
  {@const current = setup.decks[side]}
  <label class="flex flex-col gap-1">
    <span class="type-label text-ink-2">Deck</span>
    {#if imported}
      <span class="text-sm">Imported · {imported.name ?? imported.filename}</span>
    {:else}
      <select aria-label={label} class="rounded border border-line bg-panel px-2.5 py-1.5 text-sm" value={current}
        onchange={e => { deckEdited = true; onSelect(e.currentTarget.value as DeckChoice); }}>
        {#if deckPools.length > 0}
          <optgroup label="Deck pools">
            {#each deckPools as pool}<option value={pool.key}>{pool.label} ({pool.count} decks)</option>{/each}
          </optgroup>
        {/if}
        <optgroup label="Elemental decks">
          {#each ELEMENTAL_DECK_CHOICES as deck}<option value={deck.key}>{deck.label}</option>{/each}
        </optgroup>
        {#if legacyDeckLabel(current)}
          <option value={current}>{legacyDeckLabel(current)}</option>
        {/if}
        {#if keptDecks.length > 0}
          <optgroup label="Kept lists (this browser)">
            {#each keptDecks as kept (kept.id)}<option value={keptDeckChoice(kept.id)}>{kept.name}</option>{/each}
          </optgroup>
        {/if}
      </select>
    {/if}
  </label>
{/snippet}

<section aria-label="Game setup" class="my-1 min-w-0 space-y-2.5">
  {#if hosted}
    <div class="space-y-6" data-testid="hosted-setup">
      {#if resumableGame && onResume}
        <div class="flex flex-wrap items-center justify-between gap-3 border-b border-line pb-4" data-testid="hosted-resume-card">
          <div class="min-w-0">
            <p class="type-label text-ink-3">Continue where you left off</p>
            <p class="type-title text-ink">
              {resumableGame.heroDeck}
              <span class="type-body text-ink-2">{' · '}{resumableGame.turnOrder === 'draw' ? 'on the draw' : 'on the play'}{' · '}{formatWhen(resumableGame.startedAt)}</span>
            </p>
          </div>
          <button type="button" class="btn btn-primary btn-sm" {disabled} onclick={() => onResume(resumableGame.id)}>Resume game</button>
        </div>
      {/if}

      <div class="space-y-5">
        <header class="space-y-1.5">
          <h2 class="type-display text-display text-ink">Play Magic against Manabot</h2>
          <p class="text-sm text-ink-2">
            Deal a 7-win trophy deck, build from a pool, or bring your own list. Review your decisions with Manabot after the game.
          </p>
          <p class="type-body text-ink-2">
            Limited decks and pools from <a class="underline" href="https://www.17lands.com/public_datasets">17Lands public data</a>
            (<a class="underline" href="https://creativecommons.org/licenses/by/4.0/">CC BY 4.0</a>).
          </p>
        </header>

        <div class="flex flex-wrap gap-5 border-b border-line" role="tablist" aria-label="Deck source">
          {#each [
            ['limited', '17Lands Limited'],
            ['builder', 'Pool builder'],
            ['sealed', 'Sealed pool'],
            ['import', 'Import deck'],
            ['saved', keptDecks.length ? `My decks (${keptDecks.length})` : 'My decks'],
          ] as [tabKey, tabLabel]}
            <button
              type="button"
              role="tab"
              aria-selected={hostedTab === tabKey}
              data-testid={`hosted-tab-${tabKey}`}
              class={`-mb-px border-b-2 pb-2 text-sm transition-colors ${hostedTab === tabKey ? 'border-action font-medium text-ink' : 'border-transparent text-ink-2 hover:text-ink'}`}
              {disabled}
              onclick={() => selectHostedTab(tabKey as HostedTab)}
            >{tabLabel}</button>
          {/each}
        </div>

        {#if hostedTab === 'limited' || hostedTab === 'builder'}
          <div class="space-y-4" data-testid="hosted-limited-panel">
            <div class="space-y-2">
              <div class="flex flex-wrap items-baseline justify-between gap-2">
                <span class="type-label text-ink-2">17Lands format · {deckPools.length} {deckPools.length === 1 ? 'set' : 'sets'}</span>
                {#if extraPools.length > 0}
                  <label class="inline-flex min-w-0 max-w-full items-center gap-1.5">
                    <span class="type-caption shrink-0 text-ink-3">More sets</span>
                    <select
                      aria-label="More 17Lands sets"
                      data-testid="hosted-extra-sets"
                      class="min-w-0 rounded border border-line bg-field px-2 py-1 text-xs text-ink"
                      value={extraPools.some(p => p.key === selectedPoolKey) ? selectedPoolKey : ''}
                      {disabled}
                      onchange={e => {
                        const val = e.currentTarget.value;
                        if (val) selectPool(val as PoolDeckChoice);
                      }}
                    >
                      <option value="">Choose ({extraPools.length})…</option>
                      {#each extraPools as pool (pool.key)}
                        <option value={pool.key}>{poolOptionLabel(pool)}</option>
                      {/each}
                    </select>
                  </label>
                {/if}
              </div>

              <div class="flex flex-wrap gap-2" bind:this={formatPills} role="radiogroup" aria-label="17Lands format" data-testid="hosted-format-pills">
                {#each featuredPools as pool (pool.key)}
                  {@const active = pool.key === selectedPoolKey}
                  <button
                    type="button"
                    role="radio"
                    aria-checked={active}
                    data-testid={`hosted-set-${pool.set_code ?? pool.id}`}
                    class={`inline-flex items-baseline gap-1.5 rounded border px-2.5 py-1.5 text-sm transition-colors ${active ? 'border-action bg-action text-on-action' : 'border-line bg-field text-ink hover:border-line-strong'}`}
                    {disabled}
                    onclick={() => selectPool(pool.key)}
                  >
                    <span class="font-medium">{pool.set_code ?? pool.id}</span>
                    <span>{pool.set_name ?? pool.label}</span>
                    <span class={`type-caption ${active ? 'text-on-action opacity-80' : 'text-ink-3'}`}>
                      {pool.policy_fit === 'trained' ? 'Trained' : pool.count}
                    </span>
                  </button>
                {/each}
                {#if selectedPool && !featuredPools.some(p => p.key === selectedPool.key)}
                  <button
                    type="button"
                    role="radio"
                    aria-checked={true}
                    class="inline-flex items-baseline gap-1.5 rounded border border-action bg-action px-2.5 py-1.5 text-sm text-on-action"
                    {disabled}
                  >
                    <span class="font-medium">{selectedPool.set_code ?? selectedPool.id}</span>
                    <span>{selectedPool.set_name ?? selectedPool.label}</span>
                    <span class="type-caption text-on-action opacity-80">{selectedPool.count}</span>
                  </button>
                {/if}
              </div>
            </div>

            <div class="space-y-1.5">
              <span class="type-label block text-ink-2">Filter your deck by colors (click mana pips, or leave empty for any)</span>
              <div class="flex flex-wrap items-center gap-2" data-testid="hosted-color-pips">
                {#each WUBRG as code (code)}
                  {@const on = selectedPips.includes(code)}
                  <button
                    type="button"
                    aria-pressed={on}
                    aria-label={PIP_META[code].name}
                    title={PIP_META[code].name}
                    data-testid={`pip-${code}`}
                    style:background={PIP_META[code].bg}
                    style:color="var(--pip-ink)"
                    class={`inline-flex h-7 w-7 items-center justify-center rounded-full border-2 text-xs font-semibold transition-transform ${on ? 'border-action -translate-y-0.5 opacity-100' : 'border-transparent opacity-60 hover:opacity-90'}`}
                    {disabled}
                    onclick={() => togglePip(code)}
                  >{code}</button>
                {/each}
                <button
                  type="button"
                  class="btn btn-ghost btn-sm"
                  disabled={disabled || selectedPips.length === 0}
                  onclick={clearPips}
                >Any colors</button>
                {#if selectedPool}
                  <span class={`type-caption ${matchingTrophyCount === 0 ? 'text-warning-text' : 'text-ink-2'}`} data-testid="hosted-color-summary">
                    {#if selectedColor === 'any'}
                      All {selectedPool.count} {selectedPool.set_code ?? ''} trophies
                    {:else if matchingTrophyCount > 0}
                      {friendlyColorCode(selectedColor)} · {matchingTrophyCount} matching {matchingTrophyCount === 1 ? 'trophy' : 'trophies'}
                    {:else}
                      {friendlyColorCode(selectedColor)} · no trophies in {selectedPool.set_code ?? selectedPool.label} — clear a color or pick Any colors
                    {/if}
                  </span>
                {/if}
              </div>
            </div>

            {#if hostedTab === 'builder' && !selectedPool}
              <p class="type-caption text-ink-2">No 17Lands pools available.</p>
            {:else if hostedTab === 'limited' && selectedPool}
              <p class="type-caption text-ink-2" data-testid="hosted-policy-fit">
                {#if selectedPool.policy_fit === 'trained'}
                  Trained on {selectedPool.set_name ?? selectedPool.label} · {friendlyBotHighlight(hostedBot?.summary)}.
                {:else}
                  Zero-shot on {selectedPool.set_name ?? selectedPool.label} · Manabot reads printed card rules directly ({friendlyBotHighlight(hostedBot?.summary)}).
                {/if}
              </p>
            {/if}
          </div>
        {:else if hostedTab === 'sealed'}
          {#if sealedPools.length}
            <label class="flex flex-wrap items-center gap-2">
              <span class="type-label text-ink-2">Sealed set</span>
              <select
                class="max-w-full rounded-sm border border-line bg-field px-2 py-1 text-sm text-ink"
                value={selectedPoolKey}
                {disabled}
                onchange={event => selectPool(event.currentTarget.value as PoolDeckChoice)}
              >
                {#each sealedPools as pool (pool.key)}
                  <option value={pool.key}>{pool.set_name ?? pool.label} ({pool.set_code}) · {pool.sealed_count} pools</option>
                {/each}
              </select>
            </label>
          {:else}
            <p class="type-body text-ink-2">No Sealed pools available.</p>
          {/if}
        {:else if hostedTab === 'import'}
          <div bind:this={heroImportPanel} class="space-y-3" data-testid="hosted-import-panel">
            <DeckImportPanel
              label="Your deck"
              initial={heroDraft}
              {disabled}
              onReady={handleHeroImportReady}
              onSaved={next => { keptDecks = next; }}
            />
          </div>
        {:else}
          <div class="space-y-3" data-testid="hosted-saved-panel">
            {#if keptDecks.length === 0}
              <p class="text-sm text-ink-2">
                No saved decks in this browser yet.
                <button type="button" class="underline text-ink" onclick={() => selectHostedTab('import')}>Import a decklist</button>
                from MTGGoldfish, Moxfield, Archidekt, or 17Lands and save it here.
              </p>
            {:else}
              <ul class="divide-y divide-line">
                {#each keptDecks as deck (deck.id)}
                  {@const counts = summarizeDeckSource(deck.source)}
                  {@const feedback = copyResult?.target === deck ? copyResult : null}
                  <li class="flex flex-wrap items-center gap-2 py-2 first:pt-0 last:pb-0">
                    <label class="flex min-w-0 cursor-pointer items-center gap-2">
                      <input
                        type="radio"
                        name="hosted-saved-hero"
                        checked={selectedSavedHeroId === deck.id}
                        onchange={() => {
                          selectedSavedHeroId = deck.id;
                          syncHostedSetup();
                        }}
                      />
                      <span class="flex min-w-0 flex-wrap items-baseline gap-x-2">
                        <span class="font-medium wrap-anywhere text-ink">{deck.name}</span>
                        <span class="type-caption text-ink-3">{counts.main} main{#if counts.sideboard}{' · '}{counts.sideboard} side{/if}</span>
                      </span>
                    </label>
                    <div class="ml-auto flex items-center gap-1">
                      <button type="button" class="btn btn-ghost btn-sm" {disabled} onclick={() => editSavedDeck(deck)}>Edit</button>
                      <button type="button" class="btn btn-ghost btn-sm min-w-16" aria-live="polite" {disabled} onclick={() => copy(deck)}>
                        {feedback ? (feedback.copied ? 'Copied' : 'Copy failed') : 'Copy'}
                      </button>
                      <button type="button" class="btn btn-ghost btn-sm" {disabled} onclick={() => handleDeleteSaved(deck.id)}>Remove</button>
                    </div>
                  </li>
                {/each}
              </ul>
            {/if}
          </div>
        {/if}

        {#each builders as builder}
          {@const sealed = builder === 'sealed'}
          {#if selectedPool && (sealed ? selectedPool.sealed_count : matchingTrophyCount)}
            {@const colors = sealed ? 'any' : selectedColor}
            {#key poolKeyWithColors(selectedPool.key, colors)}
              <PoolBuilder
                pool={selectedPool}
                {colors}
                {sealed}
                active={hostedTab === builder}
                {disabled}
                onReady={deck => { builtDecks[builder] = deck; syncHostedSetup(); }}
                onSaved={next => { keptDecks = next; selectedSavedHeroId = next[0].id; }}
              />
            {/key}
          {/if}
        {/each}

        <div class="space-y-3 border-t border-line pt-4">
          <div class="flex flex-wrap items-end gap-4">
            <label class="flex min-w-52 flex-col gap-1">
              <span class="type-label text-ink-2">Manabot's deck</span>
              <select
                aria-label="Manabot's deck"
                data-testid="hosted-opponent-deck"
                class="rounded border border-line bg-field px-2.5 py-1.5 text-sm text-ink"
                value={opponentMode}
                {disabled}
                onchange={e => {
                  opponentModeEdited = true;
                  opponentMode = e.currentTarget.value as HostedOpponentMode;
                  if (opponentMode === 'saved' && !selectedSavedVillainId && keptDecks[0]) {
                    selectedSavedVillainId = keptDecks[0].id;
                  }
                  syncHostedSetup();
                }}
              >
                <option value="same_pool">
                  {selectedPool?.set_code ? `Random ${selectedPool.set_code} trophy` : 'Random 17Lands trophy'}
                </option>
                <option value="mirror">Mirror match (same list as yours)</option>
                {#if !building}
                  <option value="gauntlet">Gauntlet</option>
                  {#if deckPools.length > 1}
                    <option value="other_pool">Different 17Lands format…</option>
                  {/if}
                  {#if keptDecks.length > 0}
                    <option value="saved">One of my saved decks…</option>
                  {/if}
                  <option value="import">Import opponent deck…</option>
                {/if}
              </select>
            </label>

            {#if opponentMode === 'gauntlet'}
              <label class="flex min-w-52 max-w-full flex-col gap-1">
                <span class="type-label text-ink-2">Gauntlet opponent</span>
                <select
                  class="rounded border border-line bg-field px-2.5 py-1.5 text-sm text-ink"
                  value={gauntletDeck.name}
                  {disabled}
                  onchange={e => {
                    opponentModeEdited = true;
                    gauntletDeck = gauntletDecks[e.currentTarget.selectedIndex];
                    syncHostedSetup();
                  }}
                >
                  {#each gauntletDecks as deck (deck.name)}
                    <option value={deck.name}>{deck.name}</option>
                  {/each}
                </select>
              </label>
            {:else if opponentMode === 'other_pool'}
              <label class="flex min-w-52 flex-col gap-1">
                <span class="type-label text-ink-2">Opponent format</span>
                <select
                  aria-label="Opponent format"
                  class="rounded border border-line bg-field px-2.5 py-1.5 text-sm text-ink"
                  value={opponentPoolKey}
                  {disabled}
                  onchange={e => {
                    opponentPoolKey = e.currentTarget.value as PoolDeckChoice;
                    syncHostedSetup();
                  }}
                >
                  {#each deckPools as pool (pool.key)}
                    <option value={pool.key}>{poolOptionLabel(pool)}</option>
                  {/each}
                </select>
              </label>
            {:else if opponentMode === 'saved' && keptDecks.length > 0}
              <label class="flex min-w-52 flex-col gap-1">
                <span class="type-label text-ink-2">Saved opponent list</span>
                <select
                  aria-label="Saved opponent list"
                  class="rounded border border-line bg-field px-2.5 py-1.5 text-sm text-ink"
                  value={selectedSavedVillainId}
                  {disabled}
                  onchange={e => {
                    selectedSavedVillainId = e.currentTarget.value;
                    syncHostedSetup();
                  }}
                >
                  {#each keptDecks as deck (deck.id)}
                    <option value={deck.id}>{deck.name}</option>
                  {/each}
                </select>
              </label>
            {/if}

            <div class="flex flex-col gap-1">
              <span class="type-label text-ink-2">Turn order</span>
              <div class="inline-flex overflow-hidden rounded border border-line bg-field" role="group" aria-label="Your turn order">
                {#each [['play', 'Play first'], ['random', 'Random'], ['draw', 'Draw']] as [value, text]}
                  <button type="button"
                    class={`px-3 py-1.5 text-sm ${setup.turnOrder === value ? 'bg-action text-on-action font-medium' : 'text-ink-2 hover:text-ink'} ${value !== 'play' ? 'border-l border-line' : ''}`}
                    aria-pressed={setup.turnOrder === value} {disabled}
                    onclick={() => {
                      turnOrderEdited = true;
                      setTurnOrder(value as HostedSetup['order']);
                    }}>{text}</button>
                {/each}
              </div>
            </div>

            <button
              class="btn btn-primary ml-auto"
              data-testid="hosted-start"
              disabled={!hostedCanStart}
              onclick={() => { syncHostedSetup(); onStart(); }}
            >{startLabel}</button>
          </div>

          {#if opponentMode === 'gauntlet'}
            <p class="type-caption text-ink-3">
              <a class="underline" href={gauntletDeck.source_url} target="_blank" rel="noreferrer">{gauntletDeck.source} · {gauntletDeck.event}</a>
              · <time datetime={gauntletDeck.date}>{gauntletDeck.date}</time>
              · #{gauntletDeck.placement}{gauntletDeck.pilot ? ` · ${gauntletDeck.pilot}` : ''}
              {#if gauntletDeck.source === 'TopDeck.gg'}
                · Data provided by <a class="underline" href="https://topdeck.gg" rel="noreferrer" target="_blank">TopDeck.gg</a>
              {/if}
            </p>
          {:else if opponentMode === 'import'}
            <div class="border-t border-line pt-3">
              <DeckImportPanel
                label="Opponent deck"
                initial={importedVillain}
                {disabled}
                onReady={deck => handleVillainImportReady(deck)}
                onSaved={next => { keptDecks = next; }}
              />
            </div>
          {/if}

          {#if !hostedHeroReady && hostedTab === 'import'}
            <p class="type-caption text-ink-3">
              {importedHeroInspection ? 'Fix or remove unsupported cards above to start.' : 'Fetch a link or paste a decklist above to start.'}
            </p>
          {:else if !hostedVillainReady && opponentMode === 'import'}
            <p class="type-caption text-ink-3">Load a valid opponent deck above to start.</p>
          {/if}
        </div>

        {#if catalogError}
          <p role="alert" class="type-caption text-error-text">{catalogError}</p>
        {/if}

        <div class="flex flex-wrap gap-x-6 gap-y-2 border-t border-line pt-3">
          {#if setupUrl}
            <button type="button" class="-my-2 cursor-pointer self-start text-ink-2 hover:text-ink hover:underline"
              aria-live="polite" onclick={() => setupUrl && copy(setupUrl)}>
              <span class="type-caption block">{copyResult?.copied ? 'Copied link' : 'Copy setup link'}</span>
            </button>
            {#if copyResult && !copyResult.copied}
              <span role="status" class="type-caption text-ink-2">Clipboard unavailable. Copy this <a class="underline" href={setupUrl}>setup link</a>.</span>
            {/if}
          {/if}
          {#if sampleTrace}
            <a class="type-caption text-ink-2 hover:text-ink hover:underline" href={`/replay?trace=${encodeURIComponent(sampleTrace)}&review=1`}>See a reviewed game</a>
          {/if}
          <details bind:open={coverageOpen} class="min-w-0 open:w-full">
            <summary class="type-caption cursor-pointer text-ink-3">Supported sets &amp; cards</summary>
            {#if coverageOpen}
              <CoverageExplorer
                availableSets={[...poolsByCode.keys()]}
                onselectset={disabled ? undefined : selectCoverageSet}
              />
            {/if}
          </details>

          {#if searchUnavailable}
            <p class="type-caption text-ink-2" role="status">Search is unavailable. Choose Neural under Opponent.</p>
          {/if}
          {#if hostedBot || searchUnavailable}
            <details>
              <summary class="type-caption cursor-pointer text-ink-3" data-testid="hosted-opponent">Opponent · Manabot · {HOSTED_MODES[setup.hostedMode ?? 'neural']}</summary>
              <label class="type-caption mt-2 flex items-center gap-2 text-ink-2">
                Opponent mode
                <select class="rounded border border-line bg-paper px-2 py-1 text-ink" {disabled} bind:value={setup.hostedMode}>
                  <option value="neural">{HOSTED_MODES.neural}</option>
                  <option value="neural_search" disabled={!hostedBot?.supports_search}>{HOSTED_MODES.neural_search}</option>
                </select>
              </label>
              <p class="type-caption mt-1 max-w-2xl text-ink-2">
                Both players see both decklists. Search looks one decision ahead across four possible deals.
              </p>
              {#if hostedBot}<p class="type-caption mt-1 text-ink-3">{hostedBot.name}</p>{/if}
              {#if hostedBot?.summary}
                <p class="type-caption mt-1 max-w-2xl text-ink-2">{hostedBot.summary}</p>
              {/if}
            </details>
          {/if}
        </div>
      </div>

      {#if recentGames.length > 0}
        <section class="border-t border-line pt-4" aria-label="Your recent games" data-testid="hosted-recent-games">
          <h3 class="text-ink-3">
            <span class="type-label">Your recent games (this browser)</span>
            {#if record.completed > 0}
              <span class="type-caption">
                {' · '}{record.wins}–{record.losses} vs Manabot{#if record.draws}{' · '}{record.draws} {record.draws === 1 ? 'draw' : 'draws'}{/if}
              </span>
            {/if}
          </h3>
          <ul class="mt-2 divide-y divide-line">
            {#each recentGames.slice(0, 6) as item (item.id)}
              <li class="flex flex-wrap items-center justify-between gap-2 py-2 text-sm">
                <div class="min-w-0">
                  <span class="font-medium text-ink">{item.heroDeck}</span>
                  <span class="text-ink-3">{' · vs Manabot · '}{formatResult(item)}{' · '}{formatWhen(item.startedAt)}</span>
                </div>
                <div class="flex items-center gap-2">
                  {#if item.status === 'active' && onResume}
                    <button type="button" class="btn btn-secondary btn-sm" {disabled} onclick={() => onResume(item.id)}>Resume</button>
                  {/if}
                  <a class="btn btn-ghost btn-sm" href={`/replay?trace=${encodeURIComponent(item.id)}&review=1`}>Review</a>
                  {#if onRemoveRecent}
                    <button type="button" class="btn btn-ghost btn-sm" aria-label="Remove from recent games"
                      {disabled} onclick={() => onRemoveRecent(item.id)}><span class="type-prompt">×</span></button>
                  {/if}
                </div>
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    </div>
  {:else}
  <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="inline-flex overflow-hidden rounded border border-line bg-field" role="group" aria-label="Match mode">
        {#each [['play', 'Play vs Bot'], ['watch', 'Watch Bot vs Bot'], ['pitfight', 'Pitfight']] as [value, text], index}
          <button type="button" class={`px-3 py-1 text-sm font-medium ${index ? 'border-l border-line' : ''} ${mode === value ? 'bg-action text-on-action' : 'text-ink-2 hover:text-ink'}`}
            aria-pressed={mode === value} {disabled} onclick={() => setMode(value as SetupMode)}>{text}</button>
        {/each}
      </div>
      {#if hasTrophyPool && mode !== 'pitfight'}
        <div class="flex flex-wrap items-center gap-2">
          <span class="type-caption text-ink-3">Presets:</span>
          <button type="button" class="btn btn-secondary btn-sm" {disabled} onclick={() => applyPreset('trophies')}>TLA Trophies</button>
          <button type="button" class="btn btn-secondary btn-sm" {disabled} onclick={() => applyPreset('elemental')}>Elemental</button>
        </div>
      {/if}
  </div>

  {#if mode === 'pitfight'}
    <PitfightSetup {setup} {onStart} {disabled} />
  {:else}
  <div class="grid gap-2.5 md:grid-cols-2">
      <fieldset {disabled} class="min-w-0 space-y-2 rounded border border-line bg-field p-2.5">
        <legend class="type-label px-2">{setup.watchMode ? 'Seat 1 · Bot 1' : 'Seat 1 · You'}</legend>
        {@render deckField('hero', 'Seat 1 deck', value => setup.setHeroDeck(value))}
        {#if setup.watchMode}
          <PlayerPicker label="Seat 1 bot" value={setup.watchPlayerChoice} {trained} {extension} {catalogError} {disabled}
            decklists={setup.decklists} manaPayment={setup.manaPayment} manaFloats={setup.manaFloats}
            setup={pickerSetup(0)}
            onChange={value => { watchSeat1Edited = true; setup.watchPlayerChoice = value; }}
            search={setup.watchSearchConfig}
            onSearchChange={value => { setup.watchSearchConfig = value; }} />
        {:else}
          <div class="flex flex-wrap gap-2.5">
            <label class="flex flex-col gap-1">
              <span class="type-label text-ink-2">Mana payment</span>
              <select bind:value={setup.manaPayment} class="rounded border border-line bg-panel px-2.5 py-1.5 text-sm">
                <option value="manual">Manual</option>
                <option value="auto">Automatic</option>
              </select>
            </label>
            <label class="flex flex-col gap-1">
              <span class="type-label text-ink-2">Mana floats</span>
              <select bind:value={setup.manaFloats} class="rounded border border-line bg-panel px-2.5 py-1.5 text-sm">
                <option value="off">Off</option>
                <option value="usable">Only when usable</option>
                <option value="all">All</option>
              </select>
            </label>
          </div>
        {/if}
      </fieldset>

    <fieldset {disabled} class="min-w-0 space-y-2 rounded border border-line bg-field p-2.5">
      <legend class="type-label px-2">{setup.watchMode ? 'Seat 2 · Bot 2' : 'Seat 2 · Opponent'}</legend>
      {@render deckField('villain', 'Seat 2 deck', value => setup.setVillainDeck(value))}
      <PlayerPicker label="Seat 2 bot" value={setup.opponentChoice} {trained} {extension} {catalogError} {disabled}
        decklists={setup.decklists} manaPayment={setup.manaPayment} manaFloats={setup.manaFloats}
        setup={pickerSetup(setup.watchMode ? 0 : setup.humanSeat)}
        onChange={value => { opponentEdited = true; setup.setOpponentChoice(value); }}
        search={setup.searchConfig}
        onSearchChange={value => { setup.searchConfig = value; }} />
    </fieldset>
  </div>

    <div class="flex flex-wrap items-end gap-3 rounded border border-line bg-panel p-2.5">
      {#if !setup.watchMode}
        <div class="flex flex-col gap-1">
          <span class="type-label text-ink-2">Your turn order</span>
          <div class="inline-flex overflow-hidden rounded border border-line bg-field" role="group" aria-label="Your turn order">
            {#each [['play', 'Play first'], ['random', 'Random'], ['draw', 'Draw']] as [value, text]}
              <button type="button"
                class={`px-2.5 py-1 text-sm ${setup.turnOrder === value ? 'bg-action text-on-action font-medium' : 'text-ink-2 hover:text-ink'} ${value !== 'play' ? 'border-l border-line' : ''}`}
                aria-pressed={setup.turnOrder === value} {disabled}
                onclick={() => {
                  setTurnOrder(value as HostedSetup['order']);
                }}>{text}</button>
            {/each}
          </div>
        </div>
      {:else}
        <button type="button" class="btn btn-secondary btn-sm" {disabled} onclick={swapWatchBots}>⇄ Swap bots</button>
      {/if}
      <DecklistsSelector value={setup.decklists} players={setup.watchMode ? [setup.watchPlayerChoice, setup.opponentChoice] : [setup.opponentChoice]} {disabled} onChange={value => { decklistsEdited = true; setup.setDecklists(value); }} />
      <label class="flex flex-col gap-1">
        <span class="type-label text-ink-2">Deal mode</span>
        <select aria-label="Deal mode" class="rounded border border-line bg-field px-2.5 py-1.5 text-sm" bind:value={setup.dealMode}>
          <option value="fresh">Fresh deal</option>
          <option value="repeat">Repeat seed</option>
        </select>
      </label>
      {#if !setup.watchMode}
        <label class="flex items-center gap-2" title="See the opponent's hand face-up while you play. The bot still sees only its own cards; you can turn it off in the game.">
          <input type="checkbox" role="switch" data-testid="setup-open-hands" bind:checked={setup.openHands} {disabled} />
          <span class="type-label text-ink-2">Open hands</span>
        </label>
      {/if}
      {#if setup.dealMode === 'repeat'}
        <label class="flex flex-col gap-1">
          <span class="type-label text-ink-2">Seed</span>
          <input class="w-28 rounded border border-line bg-field px-2.5 py-1.5 text-sm" inputmode="numeric" bind:value={setup.seed} />
        </label>
      {/if}
        <button class="btn btn-primary ml-auto" {disabled} onclick={onStart}>{startLabel}</button>
    </div>
    {#if !setup.deckImport && !isPoolDeckChoice(setup.decks.hero) && !isPoolDeckChoice(setup.decks.villain) && !isKeptDeckChoice(setup.decks.hero) && !isKeptDeckChoice(setup.decks.villain)}
      <details><summary class="cursor-pointer type-caption text-ink-2">Browse bundled decks and cards</summary>
        <DeckSelector hero={setup.decks.hero} villain={setup.decks.villain} {disabled} heroLabel="Seat 1 deck" villainLabel="Seat 2 deck" onHeroChange={value => { deckEdited = true; setup.setHeroDeck(value); }} onVillainChange={value => { deckEdited = true; setup.setVillainDeck(value); }} />
      </details>
    {/if}
    <DeckImport {setup} heroLabel={setup.watchMode ? 'Seat 1 deck' : 'Your deck'} villainLabel={setup.watchMode ? 'Seat 2 deck' : 'Opponent deck'}
      onKeptChange={decks => { keptDecks = decks; }} />
  {/if}
  {/if}
</section>
