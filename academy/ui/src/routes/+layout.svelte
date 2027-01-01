<script lang="ts">
  import { onMount, type Snippet } from 'svelte';

  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import ThemeSwitch from '$lib/components/ThemeSwitch.svelte';
  import { loadAcademyMode, modeStore } from '$lib/mode.svelte';
  import { followTheme } from '$lib/theme.svelte';

  import '../app.css';

  let { children }: { children?: Snippet } = $props();
  const mode = $derived(modeStore.mode);

  onMount(() => {
    followTheme();
    void loadAcademyMode().then(resolved => {
      if (resolved === 'ask' && page.url.pathname === '/') {
        void goto('/ask', { replaceState: true });
      } else if (
        resolved === 'hosted'
        && (page.url.pathname === '/ask' || page.url.pathname === '/games')
      ) {
        void goto('/', { replaceState: true });
      }
    });
  });

  const NAV = $derived(
    mode === 'ask'
      ? [{ href: '/ask', label: 'Ask' }]
      : mode === 'hosted'
        ? [{ href: '/', label: 'Play' }]
        : [
            { href: '/', label: 'Play' },
            { href: '/ask', label: 'Ask' },
            { href: '/games', label: 'History' },
          ],
  );
  const isActive = (href: string): boolean => (href === '/' ? page.url.pathname === '/' : page.url.pathname.startsWith(href));
</script>

<svelte:head>
  <title>Manabot Academy</title>
</svelte:head>

<div class="flex min-h-screen flex-col text-ink">
  <!-- One bar on every page: paper, with the color pie as a thin W-U-B-R-G rule beneath it. -->
  <header class="chrome-bar">
    <div class="mx-auto flex w-full max-w-[1600px] items-center justify-between gap-2 px-3 py-2 sm:px-4">
      <a href="/" data-testid="brand-name" class="type-brand shrink-0 text-display">{mode === 'hosted' ? 'Manabot' : 'Manabot Academy'}</a>
      <nav class="flex flex-wrap items-center justify-end gap-1 sm:gap-2">
        {#each NAV as item (item.href)}
          <a
            href={item.href}
            aria-current={isActive(item.href) ? 'page' : undefined}
            class={`rounded border px-2 py-1 text-sm transition sm:px-3 sm:text-base ${
              isActive(item.href)
                ? 'border-line bg-field font-semibold text-ink'
                : 'border-transparent text-ink-2 hover:bg-field hover:text-ink'
            }`}
          >
            {item.label}
          </a>
        {/each}
        {#if mode === 'hosted'}
          <a
            href="https://manabot.gg/"
            class="rounded border border-transparent px-2 py-1 text-sm text-ink-2 transition hover:bg-field hover:text-ink sm:px-3 sm:text-base"
          >
            manabot.gg
          </a>
          <a
            href="https://lab.manabot.gg/"
            class="rounded border border-transparent px-2 py-1 text-sm text-ink-2 transition hover:bg-field hover:text-ink sm:px-3 sm:text-base"
          >
            Lab
          </a>
        {/if}
        <span class="text-ink-2 hover:text-ink"><ThemeSwitch /></span>
      </nav>
    </div>
  </header>

  <div class="flex-1">
    {@render children?.()}
  </div>
</div>
