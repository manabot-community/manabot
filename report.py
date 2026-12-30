import json,collections,sys
groups=collections.defaultdict(list)
for line in open(sys.argv[1]):
 d=json.loads(line)
 if 'state' not in d:continue
 key=d['state'][4:],d['checkpoint'],d['layer']
 groups[key].append(round(d['ms']*1000,2) if 'ms' in d else (d['allocations'],d['allocated_bytes']))
for k,v in groups.items():
 if 'ms' not in line and isinstance(v[0],tuple) or k[2].startswith('step:') or k[2]=='hypothesize' or k[2]=='actions' or v[-1]>v[0]*2:print(*k,*v)
