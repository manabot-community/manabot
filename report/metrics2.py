import pickle, numpy as np
from etude.train.read import read_all
want=['lp/weight_entropy_ratio','lp/effective_cells','lp/max_weight','lp/min_weight','lp/archetype_weight/fast','lp/archetype_weight/slow','lp/archetype_weight/all','lp/probe_mean_winrate','lp/std_score','lp/max_score','lp/mean_score','entropy','value_loss','policy_loss','collection_kl','tau','reference_kl','value_scale/explained_variance']+[f'lp/set_weight/{p}' for p in 'FDN VOW FRA TLA FIN TMT MSH HOB SPM'.split()]
runs=read_all('r2://manabot/jobs','warm_start_lp',metrics=frozenset(want))
out={}
for r in runs:
    if not r.job: continue
    d={}
    for m in want:
        try:
            p=r.points(m,'updates'); d[m]=(np.asarray(p.x),np.asarray(p.y))
        except Exception as e: pass
    out[(r.job,r.address)]=d
    print(r.job,r.address,len(d))
    try: print([t for t in r.columns][:3])
    except Exception as e: print(e)
pickle.dump(out,open('.lf/scratch/report/series.pkl','wb'))
