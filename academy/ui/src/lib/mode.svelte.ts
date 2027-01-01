/** Server deployment mode (`/api/mode`), fetched once on page load. */

export type AcademyMode = 'full' | 'ask' | 'hosted';

class ModeStore {
  mode = $state<AcademyMode>('full');
  loaded = $state(false);
}

export const modeStore = new ModeStore();

let inflight: Promise<AcademyMode> | null = null;

export function loadAcademyMode(): Promise<AcademyMode> {
  if (modeStore.loaded) return Promise.resolve(modeStore.mode);
  if (inflight) return inflight;
  inflight = fetch('/api/mode')
    .then(async res => {
      if (!res.ok) return 'full' as const;
      const data = (await res.json()) as { mode?: string };
      if (data.mode === 'ask' || data.mode === 'hosted') return data.mode;
      return 'full' as const;
    })
    .catch(() => 'full' as const)
    .then(resolved => {
      modeStore.mode = resolved;
      modeStore.loaded = true;
      inflight = null;
      return resolved;
    });
  return inflight;
}
