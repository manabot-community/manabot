import { describe, expect, it } from 'vitest';
import { buildHostedSetupUrl, hasHostedSetupParams, parseHostedSetup } from './setup-url';

const origin = 'https://play.manabot.gg';
const pools = new Map(['TLA', 'TDM', 'FIN', 'FDN'].map(code => [code, {}]));
const parse = (search: string) => parseHostedSetup(search, pools);

describe('hosted matchup links', () => {
  it('normalizes a mirror match and leaves unrelated query parameters behind', () => {
    const setup = parse('?set=tdm&colors=ruR&opponent=mirror&utm_source=chat');
    expect(setup).toEqual({
      mode: 'neural', set: 'TDM', colors: ['U', 'R'], opponent: 'mirror', order: 'random', tab: 'limited',
    });
    expect(buildHostedSetupUrl(origin, setup)).toBe(origin + '/?set=TDM&colors=UR&opponent=mirror');
  });

  it('omits the default pool, unrestricted colors, same pool, random order and Limited tab', () => {
    const setup = parse('?set=tla&colors=any&opponent=same_pool&order=random&tab=limited');
    expect(setup.opponent).toBe('same_pool');
    expect(buildHostedSetupUrl(origin, setup)).toBe(origin + '/');
    expect(buildHostedSetupUrl(origin, { ...setup, defaultSet: 'FIN' })).toBe(origin + '/?set=TLA');
  });

  it.each(['import', 'saved', 'builder', 'sealed'])('round trips a fixed opponent and the %s tab', tab => {
    const setup = parse(`?set=fdn&opponent=fin&order=draw&tab=${tab}`);
    const url = buildHostedSetupUrl(origin, setup);
    expect(url).toBe(`${origin}/?set=FDN&opponent=FIN&order=draw&tab=${tab}`);
    expect(parse(new URL(url).search)).toEqual(setup);
  });

  it('ignores unknown pools and malformed values independently', () => {
    expect(parse('?set=BAD&opponent=saved&colors=URX&order=first&tab=other')).toEqual(parse(''));
    expect(parse('?set=tdm&opponent=BAD&colors=%&order=play')).toMatchObject({
      set: 'TDM', colors: [], opponent: undefined, order: 'play',
    });
  });

  it('shares Search without a client budget and defaults to Neural', () => {
    const setup = parse('?bot=search&worlds=500');
    expect(setup.mode).toBe('neural_search');
    expect(buildHostedSetupUrl(origin, setup)).toBe(origin + '/?bot=search');
    expect(parse('?bot=anything')).toEqual(parse(''));
  });

  it('shares the pips in WUBRG order regardless of click order', () => {
    expect(buildHostedSetupUrl(origin, { ...parse(''), colors: ['G', 'R', 'W', 'B', 'U'] }))
      .toBe(origin + '/?colors=WUBRG');
  });

  it('recognizes standalone setup parameters without treating tracking links as matchups', () => {
    for (const query of ['set=TDM', 'colors=UR', 'opponent=mirror', 'order=play', 'tab=saved', 'bot=search']) {
      expect(hasHostedSetupParams(new URLSearchParams(query))).toBe(true);
    }
    expect(hasHostedSetupParams(new URLSearchParams('utm_source=chat'))).toBe(false);
  });
});
