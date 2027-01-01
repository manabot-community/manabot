<script lang="ts">
  /** The Fan Content Policy notice, always visible, and who made the card art on screen. */
  import { artCredits, type ArtCreditRow } from '$lib/card-art';

  let credits = $state<ArtCreditRow[]>([]);
  let open = $state(false);
  $effect(() => {
    if (!open) return;
    let active = true;
    let loading = false;
    let changed = false;
    const update = async (): Promise<void> => {
      if (loading) {
        changed = true;
        return;
      }
      loading = true;
      do {
        changed = false;
        const read = await artCredits().catch(() => []);
        if (active) credits = read;
      } while (active && changed);
      loading = false;
    };
    void update();
    window.addEventListener('academy-art-loaded', update);
    return () => { active = false; window.removeEventListener('academy-art-loaded', update); };
  });
</script>

<details bind:open class="type-caption text-ink-2" data-testid="art-credits">
  <summary class="cursor-pointer">Card art credits</summary>
  <p class="mt-2">Images provided by <a class="underline" href="https://scryfall.com" rel="external noopener">Scryfall</a>.</p>
  {#if credits.length}
    <ul class="mt-2 grid gap-x-6 gap-y-1 sm:grid-cols-2">
      {#each credits as { id, name, credit } (id)}
        <li><a class="underline" href={credit.source} rel="external noopener">{name}</a> — {credit.artist}</li>
      {/each}
    </ul>
  {/if}
</details>

<p class="notice type-caption text-ink-3" data-testid="fan-content-notice">
  Academy is unofficial Fan Content permitted under the
  <a class="underline" href="https://company.wizards.com/en/legal/fancontentpolicy" rel="external noopener">Fan Content Policy</a>.
  Not approved or endorsed by Wizards. Portions of the materials used are property of Wizards of the Coast. ©Wizards of the Coast LLC.
</p>

<style>
  /* A full line of its own in the wrapping rows it sits in (Hub extras, game menu). */
  .notice { flex-basis: 100%; }
</style>
