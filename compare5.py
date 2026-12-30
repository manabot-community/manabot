import sys,json,re
def read(n):
    rows=list(map(json.loads,open(n+'.jsonl')))
    print(n,len(rows),re.search(r'(\d+)  instructions retired',open(n+'.time').read())[1])
    out=[]
    for row in rows:
        if 'work' in row:
            w=row['work']
            if row['state']=='stopgap-treasures':
                print(row['size'],row['checkpoint'],round(row['ms'],2),w['calls'],w['states'],w['cache_misses'])
            out.append((row['state'],row['size'],row['checkpoint'],w['witness_digest'],w['output']))
        else:
            out.append({k:v for k,v in row.items() if not k.endswith('_s')})
    return out
for pair in sys.argv[1:]:
    a,b=map(read,pair.split(','))
    assert a==b,[(i,str(x)[:200],str(y)[:200]) for i,(x,y) in enumerate(zip(a,b)) if x!=y][:2]
    print('equal')
