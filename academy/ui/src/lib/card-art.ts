import { version } from '$app/environment';
import { readable, type Readable } from 'svelte/store';
import type { CardState, PermanentState, SideboardCard } from '$lib/types';

export type ArtCredit = { artist: string; source: string; copyright: string };
export type CardRequest = 'card' | 'object' | 'key';
export type CardObject = CardState | PermanentState | SideboardCard | { definition_key?: string | null; face_down?: boolean };
export type CardRef = { of: CardRequest; target: string };
export type ArtCreditRow = { id: string; name: string; credit: ArtCredit };

const requests = new Map<string, Promise<boolean>>();
const shown = new Map<string, CardRef & { name: string }>();
const creditParams = { card: 'cards', object: 'names', key: 'keys' } as const;

export const CARD_BACK_URL = '/api/card-art/back.jpg';

/** Resolve a visible object, or a name retained without its object. */
export function cardRef(
  name: string | null,
  object?: CardObject | null,
  kind: 'art' | 'face' = 'art',
): CardRef | null {
  if (!name) return null;
  // A card outside the game is a printed card; no token shares its name there.
  if (object && 'candidate_id' in object) return { of: 'card', target: name };
  const permanent = object && 'tapped' in object ? object : null;
  if (permanent?.face_down) return null;
  const copyName = permanent?.copy_of?.name;
  const key = object?.face_down ? undefined : object?.definition_key;
  if (key && (kind === 'face' || !copyName || name === copyName)) return { of: 'key', target: key };
  return {
    of: object && 'zone' in object && object.zone === 'HAND' && !object.face_down ? 'card' : 'object',
    target: kind === 'face' ? copyName ?? name : name,
  };
}

export function artUrl({ target, of }: CardRef, kind: 'art' | 'full' = 'art'): string {
  const slug = of === 'key' ? encodeURIComponent(target) :
    target.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');
  // A catalog upgrade can map the same key or name to another printing.
  return `/api/card-art/${kind}/${slug}.jpg?of=${of}&v=${encodeURIComponent(version)}`;
}

export function loadArt(url: string, ref?: CardRef, name = ref?.target): Promise<boolean> {
  const existing = requests.get(url);
  if (existing) return existing;
  const request = new Promise<boolean>(resolve => {
    const image = new Image();
    image.onload = () => {
      if (ref && name) {
        const id = `${ref.of}:${ref.target}`;
        if (!shown.has(id)) {
          shown.set(id, { ...ref, name });
          window.dispatchEvent(new Event('academy-art-loaded'));
        }
      }
      resolve(true);
    };
    image.onerror = () => resolve(false);
    image.src = url;
  });
  requests.set(url, request);
  // The server owns the retry delay. A later view can try this URL again.
  void request.then(ok => { if (!ok) requests.delete(url); });
  return request;
}

/** A board image stays procedural until its current reference loads. */
export function cardArt(ref: CardRef | null, name: string | null): Readable<string | null> {
  return readable<string | null>(null, set => {
    if (!ref || !name || typeof Image === 'undefined') return;
    const url = artUrl(ref);
    void loadArt(url, ref, name).then(ok => { if (ok) set(url); });
  });
}

export async function artCredits(): Promise<ArtCreditRow[]> {
  const refs = [...shown.values()];
  if (!refs.length) return [];
  const params = new URLSearchParams();
  for (const { of, target } of refs) params.append(creditParams[of], target);
  const response = await fetch(`/api/card-art/credits?${params}`);
  if (!response.ok) return [];
  const credits = new Map(Object.entries(await response.json() as Record<string, ArtCredit>));
  const rows = new Map<string, ArtCreditRow>();
  for (const { target, name } of refs) {
    const credit = credits.get(target);
    if (!credit) continue;
    const id = JSON.stringify([name, credit.source]);
    rows.set(id, { id, name, credit });
  }
  return [...rows.values()].sort((left, right) =>
    left.name.localeCompare(right.name) || left.credit.source.localeCompare(right.credit.source));
}
