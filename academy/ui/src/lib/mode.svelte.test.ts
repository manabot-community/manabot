import { afterEach, describe, expect, it, vi } from 'vitest';
import { loadAcademyMode, modeStore } from './mode.svelte';

describe('loadAcademyMode', () => {
  afterEach(() => {
    modeStore.mode = 'full';
    modeStore.loaded = false;
    vi.restoreAllMocks();
  });

  it.each(['full', 'ask', 'hosted'] as const)('reads %s mode from /api/mode', async expected => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({
      ok: true,
      json: async () => ({ mode: expected }),
    }));
    const resolved = await loadAcademyMode();
    expect(resolved).toBe(expected);
    expect(modeStore.mode).toBe(expected);
    expect(modeStore.loaded).toBe(true);
  });

  it('defaults to full mode when /api/mode fails', async () => {
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new Error('offline')));
    const resolved = await loadAcademyMode();
    expect(resolved).toBe('full');
    expect(modeStore.mode).toBe('full');
  });
});
