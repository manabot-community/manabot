<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { Combatant, Exchange } from './exchange';
  import { region } from './region';

  let { exchange, card, you, opponent, blocking, legal, drop, onplace, recording, oncontinue }: {
    exchange: Exchange;
    card: Snippet<[Combatant]>;
    you: string;
    opponent: string;
    blocking: boolean;
    legal: ReadonlySet<number>;
    drop: ReadonlySet<number>;
    onplace: (id: number, element: HTMLElement) => void;
    recording: boolean;
    oncontinue?: () => void;
  } = $props();

  let available = $state(0);
  let width = $state(0);
  const attacker = $derived(exchange.attacking ? you : opponent);
  const defender = $derived(exchange.attacking ? opponent : you === 'You' ? 'you' : you);
  const total = $derived(exchange.lanes.reduce((sum, lane) => sum + (lane.defender ? 0 : lane.hit), 0));
  const deaths = $derived(exchange.lanes.flatMap(lane => [lane.attacker, ...lane.blockers]).filter(c => c.death));
</script>

<section class="exchange" data-testid="combat-lanes" aria-label="Combat lanes" use:region={{ across: !recording }}>
  <div class="summary">
    <p class="type-label text-ink-2">{exchange.result ? 'Combat damage' : attacker}</p>
    <p class="type-title">{#if exchange.result}
      {total ? `${defender === 'you' ? 'You take' : defender + ' takes'} ${total}` : deaths.length ? `${deaths.length} died` : 'Damage dealt'}
    {:else}
      {exchange.lanes.length} {exchange.lanes.length === 1 ? 'attacker' : 'attackers'}
    {/if}</p>
    {#if blocking}<p class="type-caption text-ink-2">Drag a blocker here or choose it, then a lane.</p>{/if}
    {#if width > available}<p class="type-caption text-ink-2">Scroll across lanes</p>{/if}
    {#if oncontinue}
      <button type="button" class="btn btn-primary" data-testid="combat-continue" onclick={oncontinue}>Continue</button>
    {/if}
  </div>
  <div class="lanes" bind:clientWidth={available}>
    <div class="track" bind:clientWidth={width}>
      {#each exchange.lanes as lane (lane.attacker.id)}
        {@const id = lane.attacker.id}
        {@const target = lane.defender || defender}
        <div class="lane" data-testid="combat-lane" data-attacker={id} class:drop={drop.has(id)}>
          {@render card(lane.attacker)}
          <div class="mid type-label text-ink-2">
            {#if exchange.result}
              {@const down = lane.blockers.reduce((sum, b) => sum + b.damage, lane.hit)}
              {#if down || lane.attacker.damage}
                <span aria-label={`${down} dealt, ${lane.attacker.damage} taken`}>{down} ↓{#if lane.attacker.damage}{' · '}{lane.attacker.damage} ↑{/if}</span>
              {:else}—{/if}
            {:else if lane.blockers.length}
              {lane.blockers.length > 1 ? `${lane.blockers.length} blockers` : 'Blocked'}
            {:else}
              {lane.defender || 'Unblocked'}
            {/if}
          </div>
          <div class="below">
            {#each lane.blockers as blocker (blocker.id)}
              {@render card(blocker)}
            {/each}
            {#if lane.hit}
              <div class="slot hit type-display" data-testid="combat-hit">−{lane.hit}<span class="type-label">{lane.defenderDeath ? target + ' died' : 'to ' + target}</span></div>
            {:else if !lane.blockers.length}
              {#if blocking}
                <button type="button" class="slot type-caption" disabled={!legal.has(id)}
                  aria-label={`Block ${lane.attacker.name}`} onclick={event => onplace(id, event.currentTarget)}>
                  {legal.has(id) ? 'Block here' : legal.size ? 'Cannot block' : 'Drop a blocker'}
                </button>
              {:else}
                <div class="slot type-caption">{lane.defenderDeath ? target + ' died' : `To ${target}`}</div>
              {/if}
            {/if}
          </div>
        </div>
      {/each}
    </div>
  </div>
</section>

<style>
  .exchange {
    grid-row: 2; min-width: 0; display: grid; grid-template-columns: var(--plate) minmax(0, 1fr);
    background: var(--bg-surface); border-bottom: 1px solid var(--border);
  }
  .summary {
    display: flex; flex-direction: column; justify-content: center; align-items: start; gap: 4px;
    padding: 8px; overflow-wrap: anywhere; border-right: 1px solid var(--border);
  }
  .summary button { margin-top: 4px; padding: 4px 8px; gap: 4px; }
  .lanes { overflow-x: auto; }
  .track { display: flex; width: max-content; padding: 8px 4px; }
  .lane {
    display: grid; grid-template-rows: 72px 24px 72px; justify-items: center; align-items: center;
    flex: none; padding: 0 12px;
  }
  .lane + .lane { border-left: 1px solid var(--border); }
  .lane.drop { background: var(--accent-soft); }
  .mid { max-width: 144px; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .below { display: flex; gap: 12px; }
  .slot {
    width: 96px; height: 72px; display: flex; flex-direction: column; align-items: center; justify-content: center;
    color: var(--text-tertiary); border: 1px dashed var(--border-strong); border-radius: var(--radius-card);
    text-align: center; overflow-wrap: anywhere;
  }
  button.slot:enabled { cursor: pointer; background: var(--accent-soft); border-color: var(--accent); color: var(--text); }
  .slot.hit { border: 1px solid var(--damage); color: var(--damage); }
</style>
