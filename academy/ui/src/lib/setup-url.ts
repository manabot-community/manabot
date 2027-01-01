export const WUBRG = ['W', 'U', 'B', 'R', 'G'] as const;

export const HOSTED_MODES = { neural: 'Neural', neural_search: 'Neural + Search' } as const;
export type HostedMode = keyof typeof HOSTED_MODES;

export interface HostedSetup {
  mode: HostedMode;
  set?: string;
  colors: string[];
  opponent?: string;
  order: 'play' | 'random' | 'draw';
  tab: 'limited' | 'builder' | 'sealed' | 'import' | 'saved';
}

export function hasHostedSetupParams(params: URLSearchParams): boolean {
  return ['set', 'colors', 'opponent', 'order', 'tab', 'bot'].some(key => params.has(key));
}

function canonicalColors(colors: string): string[] {
  if (!/^[WUBRG]+$/i.test(colors)) return [];
  const upper = colors.toUpperCase();
  return WUBRG.filter(color => upper.includes(color));
}

export function parseHostedSetup(search: string, poolsByCode: ReadonlyMap<string, unknown>): HostedSetup {
  const params = new URLSearchParams(search);
  function setCode(value: string | null): string | undefined {
    const code = value?.toUpperCase();
    return code && poolsByCode.has(code) ? code : undefined;
  }

  const opponent = params.get('opponent');
  const order = params.get('order');
  const tab = params.get('tab');
  return {
    mode: params.get('bot') === 'search' ? 'neural_search' : 'neural',
    set: setCode(params.get('set')),
    colors: canonicalColors(params.get('colors') ?? ''),
    opponent: opponent === 'same_pool' || opponent === 'mirror' ? opponent : setCode(opponent),
    order: order === 'play' || order === 'draw' ? order : 'random',
    tab: tab === 'builder' || tab === 'sealed' || tab === 'import' || tab === 'saved' ? tab : 'limited',
  };
}

export function buildHostedSetupUrl(origin: string, state: HostedSetup & { defaultSet?: string }): string {
  const url = new URL('/', origin);
  const set = state.set?.toUpperCase();
  const colors = canonicalColors(state.colors.join('')).join('');
  if (set && set !== (state.defaultSet ?? 'TLA').toUpperCase()) url.searchParams.set('set', set);
  if (colors) url.searchParams.set('colors', colors);
  if (state.opponent && state.opponent !== 'same_pool') {
    url.searchParams.set('opponent', state.opponent === 'mirror' ? 'mirror' : state.opponent.toUpperCase());
  }
  if (state.order !== 'random') url.searchParams.set('order', state.order);
  if (state.tab !== 'limited') url.searchParams.set('tab', state.tab);
  if (state.mode === 'neural_search') url.searchParams.set('bot', 'search');
  return url.href;
}
