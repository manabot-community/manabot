<script lang="ts">
  import { onMount, type Snippet } from 'svelte';

  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import ThemeSwitch from '$lib/components/ThemeSwitch.svelte';
  import { followTheme } from '$lib/theme.svelte';

  import '../app.css';

  let { children }: { children?: Snippet } = $props();
  let mode = $state<'full' | 'ask'>('full');

  onMount(() => {
    followTheme();
    void (async () => {
      try {
        const res = await fetch('/api/mode');
        if (res.ok) {
          const data = (await res.json()) as { mode?: string };
          if (data.mode === 'ask') {
            mode = 'ask';
            if (page.url.pathname === '/') {
              void goto('/ask', { replaceState: true });
            }
          }
        }
      } catch {
        /* Default to full local mode if unavailable. */
      }
    })();
  });

  const NAV = $derived(
    mode === 'ask'
      ? [{ href: '/ask', label: 'Ask' }]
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
      <div data-testid="brand-name" class="type-brand shrink-0 text-display">Manabot Academy</div>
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
        <span class="text-ink-2 hover:text-ink"><ThemeSwitch /></span>
      </nav>
    </div>
  </header>

  <div class="flex-1">
    {@render children?.()}
  </div>
</div>
