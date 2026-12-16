import duckdb, json, re
import pandas as pd
DB='/Users/jack/.etude/statsdb/warm_start_lp.4a431704fd9222f6.duckdb'
def load():
    c=duckdb.connect(DB,read_only=True)
    df=c.execute('''
    with sch as (select match, any_value(tags[1]) tag, any_value(tournament) tournament from schedule group by match)
    select p.run, p.match, p.seat, p.game, p.score, p.valid, p.on_play, p.deck, p.opponent_deck,
      s.name player, s.checkpoint, m.config, sch.tag
    from plays p join seats s on s.run=p.run and s.match=p.match and s.seat=p.seat
    join matches m on m.run=p.run and m.match=p.match
    join sch on sch.match=p.match
    ''').df()
    cfg=df.config.map(json.loads)
    df['pop']=cfg.map(lambda d:d['population'])
    df['deal']=cfg.map(lambda d:(d['population'],d['first'],d['second'],d['seed']))
    def who(r):
        if r.player=='heuristic' or r.checkpoint is None: return ('native-v4',None)
        m=re.match(r'warm_start_lp/(.+)@40902/out/policies/(\d+)-ema',r.checkpoint)
        return (m.group(1),int(m.group(2)))
    w=df.apply(who,axis=1)
    df['arm']=w.map(lambda x:x[0]); df['u']=w.map(lambda x:x[1])
    df['kind']=df.tag.str.split('-',n=1).str[1]
    return df
