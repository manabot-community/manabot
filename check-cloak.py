from pathlib import Path
import json
def rows(path):
    return [json.loads(s) for s in Path(path).read_text().splitlines() if s.startswith('{')]
for old,new in [('batch.large','cloak.large'),('states.jsonl','cloak.states')]:
    a,b=rows(old),rows(new)
    assert a[-1]==b[-1] and 'digest' in a[-1]
    print(new,b[-1])
    for x,y in zip(a[:-1],b[:-1],strict=True):
        for k in ('layer','checkpoint','state','size'):
            assert x[k]==y[k]
        if y['state']=='mkm-expose' and y['layer']=='step:choice':
            print(y['checkpoint'],y['size'],x['ms']*1000,y['ms']*1000,x['work']['boards'],y['work']['boards'])
        assert x['work']['output']==y['work']['output']
for kind in ['steps','search']:
    a,b=['.'.join((prefix,kind)) for prefix in ('base','cloak')]
    def stable(path):
        return [{k:v for k,v in r.items() if not k.endswith('_s')} for r in rows(path)]
    assert stable(a)==stable(b) and stable(a)
    def retired(path):
        return int(next(s.split()[0] for s in Path(path).read_text().splitlines() if 'instructions retired' in s))
    print(kind,retired(a),retired(b),100*(retired(b)/retired(a)-1),[r.get('digest') for r in rows(b)])
