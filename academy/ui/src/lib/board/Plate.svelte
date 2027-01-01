<script module lang="ts">
  import type { PlayerControlView, PlayerState } from '$lib/types';

  const DUNGEONS = ['Lost Mine of Phandelver', 'Dungeon of the Mad Mage', 'Tomb of Annihilation'];
  // Rooms topmost first (CR 309.2b), mirroring managym/state/src/dungeon.rs.
  const DUNGEON_ROOMS = [
    ['Cave Entrance', 'Goblin Lair', 'Mine Tunnels', 'Storeroom', 'Dark Pool', 'Fungi Cavern', 'Temple of Dumathoin'],
    ['Yawning Portal', 'Dungeon Level', 'Goblin Bazaar', 'Twisted Caverns', 'Lost Level', 'Runestone Caverns', "Muiral's Graveyard", 'Deep Mines', "Mad Wizard's Lair"],
    ['Trapped Entry', 'Veils of Fear', 'Oubliette', 'Sandfall Cell', 'Cradle of the Death God'],
  ];

  const PLAYER_EFFECT_STATUSES: Record<string, string> = {
    CantActivatePowerUp: "Can't power up",
    NextCreatureCastFlash: 'Next creature has flash',
    PayLifeToAddMana: 'May pay 1 life to add {C} this turn',
    ExileLibraryInsteadOfPayLife: 'Exiles library cards instead of paying life',
    EachCreatureAttacksAndAvoidsController: 'Creatures must attack other players',
    NothingCanBeCountered: "Spells and abilities can't be countered",
    CantGainLife: "Can't gain life",
    CantDraw: "Can't draw cards",
    LookAtOpponentFaceDownCreatures: 'May look at opponents’ face-down creatures',
    LifeTotalCantChange: "Life total can't change",
    CastOnlyFromHand: 'Can cast spells only from hand',
    CantPlayFromHand: "Can't play cards from hand",
    CastOnlyAsSorcery: 'Can cast spells only at sorcery speed',
    CantCastOrActivate: "Can't cast spells or activate abilities",
    CantCastOrActivateNonmana: "Can't cast spells or activate nonmana abilities",
    HandRevealed: 'Hand revealed',
    AdditionalLandPlay: 'May play an additional land each turn',
    UnlimitedLandPlays: 'May play any number of lands each turn',
    CantLoseAndOpponentsCantWin: "Can't lose the game and opponents can't win",
    DamageLifeFloor: 'Damage that would reduce life below 1 reduces it to 1 instead',
    FirstCoinFlipWins: 'Wins the first coin flip each turn',
    ReuseExhaustOnceEachTurn: 'May reuse an exhaust ability during their turn',
    ExtraPowerUpActivation: 'May activate each power-up ability one more time',
    SeesOpponentsHands: "Sees opponents’ hands",
    DamageCantBePrevented: "Damage can't be prevented",
    NextSpellFree: 'May cast the next matching spell without paying its mana cost',
    NextSpellHasStorm: 'Next matching spell has storm',
    NoMaximumHandSize: 'No maximum hand size',
    ControlledWhileSearchingLibrary: "Controlled by the source’s controller while searching their library",
    SearchedCardsExiled: 'Exiles each card found while searching their library',
    ProtectionFromEverything: 'Protection from everything',
    ProtectionFromOpponents: 'Protection from each opponent',
    Hexproof: 'Hexproof',
    NextSpellCost: 'Next spell costs less',
  };

  const COLOR_NAMES = ['white', 'blue', 'black', 'red', 'green'];

  function playerEffectStatuses(player: PlayerState): string[] {
    const counts = new Map<string, number>();
    for (const { modification, description, color } of player.effects ?? []) {
      if (modification === 'Hexproof' && player.hexproof) continue;
      let status = description;
      if (modification === 'GrantStatic' && status) {
        if (status.startsWith('You: ')) {
          const rule = status.slice(5);
          status = rule.charAt(0).toUpperCase() + rule.slice(1);
        } else if (status.startsWith('You gain ‘') && status.endsWith('’')) {
          status = status.slice('You gain ‘'.length, -1);
        }
      }
      if (color && modification === 'KeepUnspentMana') status ??= `Keeps unspent ${color.toLowerCase()} mana`;
      if (color && modification === 'PayLifeForMana') status ??= `May pay 2 life for each ${color.toLowerCase()} mana`;
      status ??= PLAYER_EFFECT_STATUSES[modification];
      if (!status) continue;
      const stacks = modification === 'NextSpellCost' || modification === 'ModifyDamage'
        || modification === 'AdditionalLandPlay' || modification === 'EntersWithCounters';
      counts.set(status, stacks ? (counts.get(status) ?? 0) + 1 : 1);
    }
    return [...counts].map(([status, count]) => count > 1 ? `${status} ×${count}` : status);
  }
</script>

<script lang="ts">
  /**
   * A player's plate: who they are, life, zones and floating mana. The plate
   * is the player as a target, so offers on the player outline it. A declared
   * companion is a line beside it, with its card while it is outside the game.
   */
  import { floatingTotal, manaText, pooledManaTerms, spendPhrase, spendingText } from '$lib/mana';
  import { poolSymbols } from './payment';
  import { CARD_BACK_URL } from '$lib/card-art';
  import Pips from './Pips.svelte';
  import BoardCard from './BoardCard.svelte';
  import ManaText from './ManaText.svelte';
  import { offerText } from './prompt';
  import type { CardState } from '$lib/types';
  import { zoneCards, type CompanionItem, type ListedZone, type PlacedOffer } from './view';

  interface Props {
    player: PlayerState;
    controls?: PlayerControlView[];
    otherName?: string;
    name: string;
    definitionNames?: Record<string, string>;
    caption: string | null;
    offers: PlacedOffer[];
    live: boolean;
    /** Damage this player was dealt since your last move. */
    damage?: number;
    /** Signed net life change for this player at the active historical/walk stop (`< 0` loss/damage, `> 0` gain). */
    stopLifeDelta?: number;
    /** Set while this player is choosing: "Choosing…" and an accent bar down the plate. */
    choosing?: boolean;
    /** Bring this player's hand ribbon out, or tuck it; null when the board offers neither. */
    handToggle?: { out: boolean; ontoggle: () => void } | null;
    /** Highlighted while hovering a target choice naming this player. */
    pointed?: boolean;
    /** A short half: a smaller life numeral and tighter spacing, so floating mana stays in view without scrolling. */
    compact?: boolean;
    side: 'you' | 'opponent';
    drop?: boolean;
    onactivate: (element: HTMLElement) => void;
    /** Opens a listed zone; the board reads its cards from each shown stop. */
    onzone: (zone: ListedZone, element: HTMLElement) => void;
    ondeck?: () => void;
    deckOpen?: boolean;
    /** The companion this player declared, and its card while it is outside the game. */
    companion?: CompanionItem | null;
    oncompanion?: (element: HTMLElement) => void;
    oncompanionpreview?: (element: HTMLElement | null) => void;
  }

  let { drop = false, player, name, controls = [], otherName = "opponent", definitionNames, caption, offers, live, damage = 0, stopLifeDelta = 0, choosing = false, handToggle = null, pointed = false, compact = false, side, onactivate, onzone, ondeck, deckOpen = false, companion = null, oncompanion, oncompanionpreview }: Props = $props();

  // The command zone (emblems, Pitfight Upgrades) is counted with what this
  // viewer cannot see in it: an opponent's face-down card is a back, never a name.
  const commandCount = $derived(player.zone_counts.COMMAND ?? player.command?.length ?? 0);
  const unseen = $derived(Math.max(0, commandCount - (player.command?.length ?? 0)));
  const ownFaceDown = $derived((player.command ?? []).filter(card => card.face_down).length);
  // The hand's cards are on the board's edge ribbon; the plate counts them.
  type ZoneRow = { count: number | undefined } & (
    { key: 'Hand' | 'Library'; cards: null } | { key: ListedZone; cards: CardState[] }
  );
  const zones = $derived<ZoneRow[]>([
    { key: 'Hand', count: player.zone_counts.HAND, cards: null },
    { key: 'Library', count: player.zone_counts.LIBRARY, cards: null },
    { key: 'Graveyard', count: player.zone_counts.GRAVEYARD, cards: zoneCards(player, 'Graveyard') },
    ...(commandCount ? [{ key: 'Command' as const, count: commandCount, cards: zoneCards(player, 'Command') }] : []),
    { key: 'Exile', count: player.zone_counts.EXILE, cards: zoneCards(player, 'Exile') },
  ]);
  const knownHand = $derived(Object.entries(side === 'opponent' ? player.known_hand ?? {} : {}).flatMap(([id, count]) =>
    definitionNames?.[id] && count > 0 ? [`${count} × ${definitionNames[id]}`] : []));
  const declared = $derived(companion && (companion.available ? `Companion · ${companion.name}` : `Declared companion: ${companion.name}`));
  const taking = $derived(companion?.offers[0] ?? null);
  const companionId = $props.id();
  const total = $derived(floatingTotal(player));
  const pool = $derived(total.some(Boolean) ? manaText(total) : null);
  // Mana that is not plain (restricted, with an effect when spent, or lasting
  // only to end of combat) says so beside the pips; each is part of the total.
  const special = $derived([
    ...(player.restricted_mana ?? []).map(part => ({ mana: part.mana, terms: spendPhrase(spendingText(part)) })),
    ...(player.pooled_mana_classes ?? []).map(pool => ({ mana: pool.mana, terms: pooledManaTerms(pool) })),
  ]);
  /** Floating mana no class line describes: plain mana, by colour. */
  const plain = $derived(total.map((amount, color) => Math.max(0, amount - special.reduce((sum, part) => sum + (part.mana[color] ?? 0), 0))));
  const hasPlain = $derived(plain.some(Boolean));
  const counters = $derived(Object.entries(player.counters ?? {}).map(([kind, count]) => `${count} ${kind}`).join(', '));
  const statuses = $derived.by(() => {
    const lines = playerEffectStatuses(player);
    for (const control of controls) {
      if (control.player !== player.player_index || (control.active && !control.effective)) continue;
      const by = control.controller === player.player_index ? name : otherName;
      const when = control.whole_turn ? 'Next turn' : 'Next combat';
      lines.push(control.active
        ? `Controlled by ${by}`
        : `${when} controlled by ${by}${control.extra_turn_after ? ', then an extra turn' : ''}`);
    }
    if (player.extra_turns) lines.push(`${player.extra_turns} extra turn${player.extra_turns === 1 ? '' : 's'} queued`);
    return lines;
  });
  const dealt = $derived((player.damage_dealt_this_turn ?? []).map(([combat, colors, amount]) => {
    const names = COLOR_NAMES.filter((_, bit) => colors & (1 << bit));
    return `Sources dealt ${amount} ${combat ? 'combat' : 'noncombat'} damage this turn (${names.join(' ') || 'colorless'} then).`;
  }));
  const sources = $derived(player.damage_sources_this_turn
    ? [`${player.damage_sources_this_turn} source${player.damage_sources_this_turn === 1 ? '' : 's'} dealt damage this turn.`]
    : []);
  const label = $derived([name, `${player.life} life`, declared ?? '', player.hexproof ? 'hexproof' : '', player.speed ? `speed ${player.speed}` : '', player.spells_cast_from_hand ? `${player.spells_cast_from_hand} ${player.spells_cast_from_hand === 1 ? 'spell' : 'spells'} cast from hand this turn` : '', player.ring_temptations ? `Ring tempted ${player.ring_temptations}` : '', player.monarch ? 'monarch' : '', player.citys_blessing ? 'city’s blessing' : '', counters, ...statuses, ...dealt, ...sources]
    .filter(Boolean).join(', ') + (offers.length ? ` — ${offers.map(placed => `${placed.offer.label} (${placed.number})`).join('; ')}` : ''));
</script>

<section class="plate" class:choosing class:compact aria-label={name === 'You' ? 'Your plate' : `${name}'s plate`} data-testid="player-plate" data-player-index={player.player_index} data-plate-side={side}>
  <button
    type="button"
    class="who"
    class:legal={live && offers.length > 0}
    class:pointed
    aria-disabled={!offers.length}
    data-offer-count={offers.length}
    aria-label={label}
    data-drop={drop || undefined}
    data-testid="player-target"
    onclick={event => onactivate(event.currentTarget)}
  >
    <span class="type-title text-display block truncate">{name}</span>
    {#if caption}<span class="type-caption caption text-ink-2">{caption}</span>{/if}
    <span class="life">
      <span class="numeral">{player.life}</span>
      {#if choosing && !damage && !stopLifeDelta}
        <span class="type-label choosing" data-testid="plate-choosing">Choosing…</span>
      {:else}
        <span class="type-caption text-ink-2">life</span>
      {/if}
      {#if damage}{#key damage}<span class="dealt" data-testid="player-damage">−{damage}<span class="sr-only"> since your last move</span></span>{/key}{:else if stopLifeDelta !== 0}{#key stopLifeDelta}<span class="dealt" class:gain={stopLifeDelta > 0} data-testid="stop-delta" data-delta-kind={stopLifeDelta > 0 ? 'gain' : 'damage'}>{stopLifeDelta > 0 ? `+${stopLifeDelta}` : `−${Math.abs(stopLifeDelta)}`}</span>{/key}{/if}</span>
  </button>
  {#if companion}
    <div class="companion" data-testid="plate-companion">
      {#if companion.candidate}
        <BoardCard id={companionId} name={companion.name} width={compact ? 28 : 44} shape="field" bar="none" offered={companion.candidate} offers={companion.offers} {live} travel={false}
          onactivate={oncompanion} onpreview={oncompanionpreview} />
        <label for={companionId} class="type-caption companion-line">
          {#if taking}{#if live}<kbd>{taking.number}</kbd>{' '}{/if}<ManaText text={offerText(taking.offer)} size={12} />{:else}{declared}{/if}
        </label>
      {:else}
        <span class="type-caption companion-line" class:history={!companion.available}
          data-testid={companion.available ? undefined : 'plate-companion-history'}>{declared}</span>
      {/if}
    </div>
  {/if}
  <ul class="zones">
    {#each zones as zone (zone.key)}
      {@const zoneLabel = zone.count == null ? zone.key : `${zone.key}: ${zone.count}`}
      <li data-graveyard-side={zone.key === 'Graveyard' ? side : undefined}>
        {#if zone.cards && zone.cards.length}
          {@const key = zone.key}
          <button type="button" class="zone-open" onclick={event => onzone(key, event.currentTarget)}
            aria-label={`${zoneLabel}. Show cards`}>
            <span>{zone.key}</span><b>{zone.count}</b>
          </button>
        {:else if zone.key === 'Hand' && handToggle}
          <button type="button" class="zone-open" aria-pressed={handToggle.out} onclick={handToggle.ontoggle}
            data-testid="hand-toggle" aria-label={`${zoneLabel}. ${handToggle.out ? 'Tuck hand' : 'Show hand'}`}>
            <span>{handToggle.out ? 'Tuck hand' : 'Show hand'}</span><b>{zone.count}</b>
          </button>
        {:else if zone.key === 'Library' && ondeck}
          <button type="button" class="zone-open" aria-pressed={deckOpen} onclick={ondeck}
            data-testid={`plate-deck-toggle-${side}`}
            aria-label={`${zoneLabel}. Toggle deck tracker`}>
            <span>{zone.key}</span><b>{zone.count}</b>
          </button>
        {:else if zone.key === 'Command' && unseen}
          <span>{zone.key}</span>
          <span class="face-down" data-testid="plate-face-down" role="img" aria-label={`${unseen} face-down ${unseen === 1 ? 'card' : 'cards'} in the command zone`}>
            {#each Array.from({ length: unseen }) as _, index (index)}<span class="command-back" style:background-image={`url('${CARD_BACK_URL}')`}></span>{/each}
          </span><b>{zone.count}</b>
        {:else}
          <span>{zone.key}</span><b>{zone.count}</b>
        {/if}
      </li>
    {/each}
  </ul>
  {#if ownFaceDown}<p class="type-caption text-ink-2" data-testid="plate-own-face-down">{ownFaceDown} face down — only you see {ownFaceDown === 1 ? 'it' : 'them'}</p>{/if}
  {#if knownHand.length}
    <details class="type-caption"><summary>Known hand cards</summary><ul>{#each knownHand as card}<li>{card}</li>{/each}</ul></details>
  {/if}
  <p class="type-caption pool" class:empty={!pool} data-testid="mana-pool">
    {#if pool}
      <span class="text-ink-3" aria-hidden="true">Floating</span><span class="sr-only">Floating: {pool}</span>
      {#if hasPlain}<span aria-hidden="true"> <Pips cost={poolSymbols(plain)} size={16} /></span>{/if}
      <!-- Each class of mana is its pips and what sets it apart; with no plain mana the first joins the Floating line. -->
      {#each special as part, index (index)}
        <span class="pool-class" class:own-line={index > 0 || hasPlain} data-testid="mana-pool-class">{' '}<span aria-hidden="true"><Pips cost={poolSymbols(part.mana)} size={14} /></span><span class="sr-only">{manaText(part.mana)}{' '}</span>{part.terms}</span>
      {/each}
      {#each player.pooled_mana_sources ?? [] as part, index (index)}
        {@const definition = part.source.definition}
        {@const source = (definition != null && definitionNames?.[definition]) || 'unnamed source'}
        <span class="pool-class own-line" data-testid="mana-pool-source"><span aria-hidden="true"><Pips cost={poolSymbols(part.mana)} size={14} /></span><span class="sr-only">{manaText(part.mana)}{' '}</span> from {source}</span>
      {/each}
    {:else}No floating mana{/if}
  </p>
  <div class="effects">
    {#if player.hexproof}<span class="type-caption">Hexproof</span>{/if}
    {#if player.speed}<span class="type-caption" data-testid="player-speed">Speed {player.speed}</span>{/if}
    {#if player.venture_marker}<span class="type-caption" data-testid="player-venture">{DUNGEONS[player.venture_marker[0]]}, {DUNGEON_ROOMS[player.venture_marker[0]][player.venture_marker[1]]}</span>{/if}
    {#if player.completed_dungeons}<span class="type-caption" data-testid="player-completed-dungeons">Completed {DUNGEONS.filter((_, bit) => (player.completed_dungeons ?? 0) >> bit & 1).join(', ')}</span>{/if}
    {#if player.spells_cast_from_hand}<span class="type-caption" data-testid="player-spells-cast-from-hand">{player.spells_cast_from_hand} cast from hand this turn</span>{/if}
    {#if player.names_cast?.length}<span class="type-caption" data-testid="player-names-cast">Cast {player.names_cast.join(', ')}</span>{/if}
    {#if player.monarch}<span class="type-caption" data-testid="player-monarch">Monarch</span>{/if}
    {#if player.ring_temptations}<span class="type-caption" data-testid="player-ring">Ring tempted {player.ring_temptations}</span>{/if}
    {#if player.citys_blessing}<span class="type-caption" data-testid="player-citys-blessing">City’s blessing</span>{/if}
    {#if counters}<span class="type-caption">{counters}</span>{/if}
    {#each statuses as status}<span class="type-caption">{status}</span>{/each}
    {#each dealt as line (line)}<span class="type-caption" data-testid="player-damage-dealt">{line}</span>{/each}
  </div>
</section>

<style>
  .plate { position: relative; display: flex; flex-direction: column; gap: 4px; min-width: 0; min-height: 0; overflow-y: auto; overflow-anchor: none; padding: 10px 10px 8px; }
  /* A short half scrolls the plate; its parts keep their height rather than overlap. */
  .plate > * { flex-shrink: 0; }
  .who { display: block; text-align: left; border-radius: var(--radius-sm); padding: 2px 4px; margin: -2px -4px; background: none; border: 0; color: inherit; }
  .who[aria-disabled=true] { cursor: default; }
  .who.legal { box-shadow: 0 0 0 2px var(--legal); cursor: pointer; }
  .who.pointed { outline: 2px dashed var(--damage); outline-offset: 2px; box-shadow: 0 0 0 2px var(--accent); }
  /* Kind and deck wrap to a second line rather than cut a long deck name. */
  .caption { overflow-wrap: anywhere; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; }
  .who .choosing { color: var(--warning-text); }
  .effects { overflow-wrap: anywhere; }
  .effects > span { display: block; }
  /* The seat choosing: a bar down its plate's outer edge. */
  .plate.choosing::before { content: ''; position: absolute; left: 0; top: 0; bottom: 0; width: 3px; background: var(--accent); }
  .life { display: flex; align-items: baseline; gap: 6px; margin-top: 2px; }
  .numeral { font-family: var(--font-serif); font-size: 40px; font-weight: 600; line-height: 44px; color: var(--text); font-variant-numeric: lining-nums tabular-nums; }
  .plate.compact { gap: 2px; padding: 6px 10px 4px; }
  .plate.compact .numeral { font-size: 28px; line-height: 32px; }
  .zones { display: grid; grid-template-columns: 1fr; gap: 0; margin: 0; padding-top: 4px; border-top: 1px solid color-mix(in srgb, var(--border) 70%, transparent); }
  .zones > li, .zone-open {
    display: flex; justify-content: space-between; gap: 4px; padding: 1px 4px; border-radius: var(--radius-sm);
    font-family: var(--font-sans); font-size: 12px; line-height: 16px; color: var(--text-secondary); min-width: 0;
  }
  .zones > li:has(.zone-open) { padding: 0; }
  .zone-open { width: 100%; height: 18px; min-height: 0; cursor: pointer; text-decoration: underline dotted color-mix(in srgb, currentColor 40%, transparent); text-underline-offset: 3px; }
  .zone-open:hover, .zone-open:focus-visible { background: var(--bg-field); color: var(--text); }
  .zones span { overflow: hidden; text-overflow: ellipsis; }
  .zones b { font-weight: 600; color: var(--text); font-variant-numeric: tabular-nums; }
  /* Floating mana reads as one wrapped sentence: the label, plain pips, then each class of mana. */
  .pool { color: var(--text-secondary); overflow-wrap: anywhere; }
  .pool :global(.pips) { display: inline-flex; vertical-align: -3px; margin-right: 2px; }
  .dealt {
    align-self: center; margin-left: auto; padding: 0 5px; border-radius: var(--radius-sm);
    font: 600 16px/24px var(--font-sans); color: var(--bg); background: var(--damage);
    animation: land var(--motion-move) var(--motion-move-ease);
  }
  .dealt.gain { background: var(--gain); }
  @keyframes land { from { transform: translateY(-40%) scale(1.2); opacity: 0; } }
  @media (prefers-reduced-motion: reduce) { .dealt { animation: none; } }
  .pool.empty { color: var(--text-secondary); }
  /* A compact plate has no line to spare for an empty pool. */
  .plate.compact .pool.empty { display: none; }
  .pool-class.own-line { display: block; }
  .face-down { display: flex; align-items: center; gap: 3px; margin-left: auto; }
  .command-back {
    width: 22px; height: 31px; flex: none; border: 1px solid var(--border-strong); border-radius: var(--radius-card);
    background: var(--bg-surface) center / cover no-repeat;
    box-shadow: inset 0 0 0 2px var(--bg-surface), inset 0 0 0 3px var(--border-strong);
  }
  .companion { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .companion-line { min-width: 0; overflow-wrap: anywhere; }
  label.companion-line { cursor: pointer; }
  .companion-line.history { color: var(--text-secondary); }
</style>
