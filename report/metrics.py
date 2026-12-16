import pickle
from etude.train.read import read_all
runs=read_all('r2://manabot/jobs','warm_start_lp',prefixes=('lp/','time/','loss/','policy/','train/','entropy','value'))
out={}
for r in runs:
    if not r.job: continue
    ms=r.metrics()
    d={}
    for m in ms:
        try:
            p=r.points(m,'updates'); d[m]=(list(p.x) if hasattr(p,'x') else None, p)
        except Exception as e: pass
    out[r.job]=(ms,d)
    print(r.job,len(ms))
pickle.dump({k:v[0] for k,v in out.items()},open('.lf/scratch/report/metric_names.pkl','wb'))
