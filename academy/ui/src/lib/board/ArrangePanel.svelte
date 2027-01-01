<script lang="ts">
  import type { ArrangeDecisionGroup, DecisionCard, DecisionGroupRefusal } from '$lib/decision-group';
  import BoardCard from './BoardCard.svelte';
  import {
    arrangeWords, emptyArrangeDraft, orderMove, orderPlace,
    scryMove, scryPlace, surveilPlace, type ArrangeDraft,
  } from './arrange';

  interface Props {
    group: ArrangeDecisionGroup;
    draft: ArrangeDraft;
    live: boolean;
    pending: boolean;
    ready: boolean;
    refused: DecisionGroupRefusal | null;
    onchange: (next: ArrangeDraft) => void;
    onconfirm: () => void;
    onpreviewcard: (entityId: number | null, element: HTMLElement | null) => void;
  }

  let { group, draft, live, pending, ready, refused, onchange, onconfirm, onpreviewcard }: Props = $props();

  const words = $derived(arrangeWords(draft, group));
  const disabled = $derived(!live || pending);
  const byId = $derived(new Map(group.items.map(card => [card.item.entity, card])));

  type Lane = { key: 'top' | 'bottom' | 'graveyard' | 'order'; title: string; ids: number[] };
  const lanes = $derived.by((): Lane[] => {
    switch (draft.kind) {
      case 'order_library':
        return [{ key: 'order', title: words.bucketTitle!, ids: draft.order }];
      case 'scry':
        return [
          { key: 'top', title: 'Top of library · drawn first at left', ids: draft.top },
          { key: 'bottom', title: 'Bottom of library · deepest at right', ids: draft.bottom },
        ];
      case 'surveil':
        return [
          { key: 'top', title: 'Keep on top', ids: draft.top },
          { key: 'graveyard', title: 'Graveyard', ids: draft.graveyard },
        ];
    }
  });
  const unplaced = $derived.by(() => {
    const placed = new Set(lanes.flatMap(lane => lane.ids));
    return group.items.filter(card => !placed.has(card.item.entity));
  });
  const committed = $derived.by(() => {
    const names = (cards: DecisionCard[]) => cards.map(card => card.label).join(', ');
    if (group.kind === 'scry') return [
      group.committed_top.length && `Top: ${names(group.committed_top)}`,
      group.committed_bottom.length && `Bottom: ${names(group.committed_bottom)}`,
    ].filter(Boolean).join(' · ');
    if (group.kind === 'surveil') return group.committed_graveyard.length ? `Graveyard: ${names(group.committed_graveyard)}` : '';
    return group.committed.map(card => card.label).join(' → ');
  });

  function place(id: number, destination: Lane['key'] | 'unplaced') {
    if (disabled) return;
    if (draft.kind === 'order_library') onchange(orderPlace(draft, id, destination === 'order'));
    if (draft.kind === 'scry' && destination !== 'order' && destination !== 'graveyard') onchange(scryPlace(draft, id, destination));
    if (draft.kind === 'surveil' && destination !== 'order' && destination !== 'bottom') onchange(surveilPlace(draft, id, destination));
  }

  function move(id: number, lane: Lane, delta: -1 | 1) {
    if (draft.kind === 'order_library') onchange(orderMove(draft, id, delta));
    if (draft.kind === 'scry' && (lane.key === 'top' || lane.key === 'bottom')) onchange(scryMove(draft, lane.key, id, delta));
  }

  function action(label: string, destination: Lane['key']) {
    switch (destination) {
      case 'order': return `Add ${label} to order`;
      case 'top': return draft.kind === 'surveil' ? `Keep ${label} on top` : `Put ${label} on top`;
      case 'bottom': return `Put ${label} on bottom`;
      case 'graveyard': return `Put ${label} in graveyard`;
    }
  }
</script>

{#snippet face(card: DecisionCard, destination?: Lane['key'])}
  <BoardCard name={card.label} width={100} shape="stage" offered={card} travel={false}
    live={!disabled} draft={destination ? 'can' : null}
    note={destination ? action(card.label, destination) : null}
    onactivate={() => destination && place(card.item.entity, destination)}
    onpreview={element => onpreviewcard(element ? card.item.entity : null, element)} />
{/snippet}

<div class="arrange-panel" data-testid="arrange-panel" data-group-kind={group.kind}>
  {#if committed}
    <p class="type-caption text-ink-2" data-testid="arrange-committed">Already placed · {committed}</p>
  {/if}
  {#if unplaced.length}
    <div class="cards" data-testid="arrange-unplaced">
      {#each unplaced as card (card.item.entity)}
        <div class="item" class:refused={refused?.item?.entity === card.item.entity} data-testid="arrange-card" data-card-id={card.item.entity}>
          {@render face(card, draft.kind === 'order_library' ? 'order' : undefined)}
          {#if draft.kind !== 'order_library'}
            <div class="controls">
              {#each lanes as lane}
                <button type="button" class="btn btn-secondary type-caption" {disabled}
                  aria-label={action(card.label, lane.key)} onclick={() => place(card.item.entity, lane.key)}>
                  {lane.key === 'top' ? 'Top' : lane.key === 'bottom' ? 'Bottom' : 'Graveyard'}
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}

  <div class="lanes" class:single={lanes.length === 1}>
    {#each lanes as lane, side (lane.key)}
      {@const other = lanes[1 - side]}
      <section class="lane" aria-label={lane.title} data-testid={`arrange-bucket-${lane.key}`}>
        <h3 class="type-label text-ink-2">{lane.title}</h3>
        {#if lane.ids.length}
          <div class="cards">
            {#each lane.ids as id, index (id)}
              {@const card = byId.get(id)!}
              <div class="item" class:refused={refused?.item?.entity === id} data-testid="arrange-card" data-card-id={id}>
                {@render face(card, other?.key)}
                <div class="controls">
                  {#if draft.kind !== 'surveil' && lane.ids.length > 1}
                    {#each [-1, 1] as delta}
                      <button type="button" class="btn btn-secondary" disabled={disabled || index + delta < 0 || index + delta >= lane.ids.length}
                        aria-label={`Move ${card.label} ${delta < 0 ? 'left' : 'right'}`}
                        onclick={() => move(id, lane, delta < 0 ? -1 : 1)}>{delta < 0 ? '←' : '→'}</button>
                    {/each}
                  {/if}
                  <button type="button" class="btn btn-ghost" {disabled} aria-label={`Unplace ${card.label}`} onclick={() => place(id, 'unplaced')}>×</button>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </section>
    {/each}
  </div>
  {#if refused}
    <p class="type-caption refused" role="alert" data-testid="arrange-refused">{refused.reason}</p>
  {/if}
  <footer>
    <button type="button" class="btn btn-primary" data-testid="arrange-confirm" data-draft-ready={ready}
      disabled={disabled || !ready || refused !== null} onclick={onconfirm}>
      {words.confirmLabel}{#if ready && !disabled}<kbd>Space</kbd>{/if}
    </button>
    {#if unplaced.length < group.items.length}
      <button type="button" class="btn btn-secondary" data-testid="arrange-reset" {disabled} onclick={() => onchange(emptyArrangeDraft(group))}>Reset</button>
    {/if}
  </footer>
</div>

<style>
  .arrange-panel, .lanes { display: grid; gap: 12px; }
  .arrange-panel { min-width: 0; grid-template-columns: minmax(0, 1fr); }
  .lanes { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .lanes.single { grid-template-columns: 1fr; }
  .lane { padding: 8px 12px 12px; border: 1px dashed var(--border-strong); border-radius: var(--radius-sm); }
  .cards, .controls, footer { display: flex; flex-wrap: wrap; justify-content: center; gap: 8px; }
  .cards { padding-top: 8px; gap: 12px; }
  .item { display: grid; justify-items: center; gap: 8px; }
  .controls { gap: 4px; }
  .controls .btn { min-height: 28px; padding: 4px 8px; font-size: 12px; line-height: 16px; }
  .refused { color: var(--error-text); background: var(--error-wash); }
  footer .btn { min-height: 38px; }
  footer .btn:disabled { background: var(--bg-muted); color: var(--text-secondary); opacity: 1; }
</style>
