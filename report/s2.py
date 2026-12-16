exec(open('stats.py').read().split('# native-v4 endpoint')[0])
nv=df[(df.kind=='native-v4')&(df.arm!='native-v4')]
x=nv.groupby(['arm','u','pop','deal']).score.mean().reset_index()
piv=x.pivot_table(index=['pop','deal'],columns=['arm','u'],values='score').reset_index()
piv.columns=['pop','deal']+[f'{a}@{int(u)}' for a,u in piv.columns[2:]]
for a,b in [('warm-uniform@600','warm-uniform@0'),('warm-lp-explore@150','warm-uniform@150'),('warm-lp-explore@0','warm-uniform@0'),('warm-uniform@150','warm-uniform@0')]:
    piv['d']=piv[a]-piv[b]; print(a,'-',b,g(strat_boot(piv,'d')))
