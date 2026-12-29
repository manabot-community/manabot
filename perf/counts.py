import re,glob,collections,json
for f in glob.glob('*.sample'):
 c=collections.Counter()
 for l in open(f):
  if 'Total number' in l:break
  m=re.match(r'^[ +!:|]*(\d+) (\S+)  \(in bench_',l)
  if m:c[m[2].split('::h') [0].split('::')[-1]]+=int(m[1])
 print(f, [(k,v) for k,v in c.most_common() if any(x in k for x in ('price','bound','spell','graveyard','payment','evidence','turn_up','interchange','selector','measure','actions','predicate','cost','choice','project_full'))][:30])
for b in ['steps','search']:
 def read(f):
  return [{k:v for k,v in json.loads(l).items() if not k.endswith('_s')} for l in open(f) if l.startswith('{')]
 a=read('base-'+b)
 print(b, a==read('head-'+b),a==read(b+'.run'),[r.get('digest') for r in a])
