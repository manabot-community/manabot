import sys,json,collections,statistics
data=collections.defaultdict(lambda:collections.defaultdict(list))
for f in sys.argv[1:]:
 for line in open(f):
  r=json.loads(line)
  if 'state' not in r or (r['layer']=='actions' and r['checkpoint']=='resolution'):continue
  data[(r['state'][4:],r['checkpoint'],r['layer'])][r['size']].append(round(1000*r['ms'],2))
for name,sizes in data.items():
 print(' '.join(name), '|', ' | '.join(str(statistics.median(sizes[n])) if n in sizes else '—' for n in [4,8,16,32,64]))
