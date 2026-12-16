import pandas as pd, numpy as np
df=pd.read_pickle('plays.pkl')
rng=np.random.default_rng(0)
ARMS=['warm-uniform','warm-lp-loss','warm-lp-probe','warm-lp-explore']
def boot(x,B=10000):
    x=np.asarray(x); idx=rng.integers(0,len(x),(B,len(x))); m=x[idx].mean(1)
    return x.mean(), np.percentile(m,2.5), np.percentile(m,97.5)
def strat_boot(d, col, B=10000):
    # d: rows per deal with 'pop' and value col; stratified by set, equal set weights
    pops=sorted(d['pop'].unique()); ms=np.zeros(B); est=0
    for p in pops:
        x=d[d['pop']==p][col].values; idx=rng.integers(0,len(x),(B,len(x)))
        ms+=x[idx].mean(1)/len(pops); est+=x.mean()/len(pops)
    return est,np.percentile(ms,2.5),np.percentile(ms,97.5)
f=lambda t:f"{100*t[0]:.2f}% [{100*t[1]:.2f}, {100*t[2]:.2f}]"
g=lambda t:f"{100*t[0]:+.2f} pp [{100*t[1]:+.2f}, {100*t[2]:+.2f}]"
# native-v4 endpoint: u600 ladder + endpoint
nv=df[(df.kind.isin(['native-v4','native-v4-endpoint']))&(df.arm!='native-v4')]
nv=df[df.kind.isin(['native-v4','native-v4-endpoint'])]
# model seat rows
mrow=nv[nv.arm!='native-v4']
e=mrow[mrow.u==600].groupby(['arm','pop','deal']).score.mean().reset_index()
print('vs native-v4 u600 (64 deals/set, deal bootstrap, set-stratified)')
piv=e.pivot_table(index=['pop','deal'],columns='arm',values='score').reset_index()
print('deals',len(piv), piv[ARMS].isna().sum().to_dict())
for a in ARMS:
    print(a, f(strat_boot(piv.rename(columns={a:'v'}),'v')))
    if a!='warm-uniform':
        piv['d']=piv[a]-piv['warm-uniform']; print('  minus uniform', g(strat_boot(piv,'d')))
piv['lpmean']=piv[['warm-lp-loss','warm-lp-probe','warm-lp-explore']].mean(1); piv['d']=piv.lpmean-piv['warm-uniform']
print('mean LP arms minus uniform', g(strat_boot(piv,'d')))
# per-set
print('\nper set vs native-v4 u600')
print((piv.groupby('pop')[ARMS].mean()*100).round(1).to_string())
# u0 ladder
for a,u in [('warm-uniform',0),('warm-lp-explore',0)]:
    x=mrow[(mrow.arm==a)&(mrow.u==u)].groupby(['pop','deal']).score.mean().reset_index()
    print(a,u,f(strat_boot(x,'score')))
# ladder
lad=mrow[mrow.kind=='native-v4'].groupby(['arm','u']).score.mean().unstack()
print((lad*100).round(1).to_string())
# vs-u0
v=df[(df.kind=='vs-u0')&(df.u==600)].groupby(['arm','pop','deal']).score.mean().reset_index()
print('\nvs u0')
pv=v.pivot_table(index=['pop','deal'],columns='arm',values='score').reset_index()
for a in ARMS:
    print(a, f(strat_boot(pv.rename(columns={a:'v'}),'v')))
    if a!='warm-uniform':
        pv['d']=pv[a]-pv['warm-uniform']; print('  minus uniform', g(strat_boot(pv,'d')))
# h2h
h=df[df.kind=='h2h-u600']
print('\nH2H')
for (run),grp in h.groupby('run'):
    pass
h=h.copy(); 
pairs=h.groupby('match').arm.agg(lambda s: tuple(sorted(set(s))))
h['pair']=h.match.map(pairs)
out={}
for pair,grp in h.groupby('pair'):
    for a in pair:
        x=grp[grp.arm==a].groupby(['pop','deal']).score.mean().reset_index()
        out[(a,pair)]=strat_boot(x,'score')
for (a,pair),t in out.items():
    b=[p for p in pair if p!=a][0]
    if ARMS.index(a)<ARMS.index(b): print(f'{a} vs {b}: {f(t)}')
# per-set h2h uniform vs each
print('\nper-set H2H: uniform score vs each')
rows={}
for pair,grp in h.groupby('pair'):
    if 'warm-uniform' in pair:
        b=[p for p in pair if p!='warm-uniform'][0]
        rows[b]=grp[grp.arm=='warm-uniform'].groupby('pop').score.mean()*100
print(pd.DataFrame(rows).round(1).to_string())
